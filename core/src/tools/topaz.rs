//! Topaz Video AI 7.x for CG films (`Initialize-Topaz`, `Get-TopazChain`, `Test-Topaz`).
//! Uses the ffmpeg that ships with Video AI 7.x and its `tvai_up` filter. The newer "Topaz
//! Video" app (1.1+) removed this command-line ffmpeg, so stay on Video AI 7.x for this route.
//!
//! Topaz has no Linux version. There the Windows build runs under Wine, in a prefix of its own
//! that `resources/linux/setup-topaz.sh` makes; only its ffmpeg is needed after signing in.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::{app_data_dir, env_dir, exe, find_exe};
use crate::log::Log;
use crate::process::Runner;
use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Topaz {
    pub ffmpeg: PathBuf,
    /// The app's product version, or `unknown version`.
    pub version: String,
    /// `TVAI_MODEL_DIR` / `TVAI_MODEL_DATA_DIR` for every Topaz process (the app sets these for
    /// its own exports; a command-line run has to set them itself).
    pub env: Vec<(String, String)>,
    pub signed_in: bool,
    /// Linux: the Wine that runs Topaz's Windows ffmpeg.
    pub wine: Option<PathBuf>,
}

impl Topaz {
    /// The program and arguments that run Topaz's ffmpeg with `args`.
    pub fn command(&self, args: Vec<OsString>) -> (&Path, Vec<OsString>) {
        match &self.wine {
            Some(wine) => {
                let mut all = vec![self.ffmpeg.clone().into_os_string()];
                all.extend(args);
                (wine, all)
            }
            None => (&self.ffmpeg, args),
        }
    }

    /// The engine always logs, since its log is the only place that says it adds a watermark.
    pub fn env_os(&self) -> Vec<(OsString, OsString)> {
        self.env
            .iter()
            .map(|(k, v)| (k.into(), v.into()))
            .chain([("TVAI_ALWAYS_LOG".into(), "1".into())])
            .collect()
    }
}

/// The macOS app bundle; its command-line ffmpeg is in `Contents/MacOS`.
const MAC_APP: &str = "/Applications/Topaz Video AI.app";

/// Topaz's folder below a Wine prefix's `drive_c`.
const IN_DRIVE_C: &str = "Program Files/Topaz Labs LLC/Topaz Video AI";

/// The `drive_c` folder that `dir` is in: the prefix's C: drive.
fn drive_c(dir: &Path) -> Option<&Path> {
    dir.ancestors()
        .find(|a| a.file_name().is_some_and(|n| n == "drive_c"))
}

/// A path as Windows programs in the prefix see it: `C:\…` below `drive_c`, else `Z:\…` (Wine
/// maps Z: to the root folder).
fn windows_path(path: &Path, drive_c: &Path) -> String {
    let (drive, rest) = match path.strip_prefix(drive_c) {
        Ok(rest) => ("C:\\", rest),
        Err(_) => ("Z:\\", path.strip_prefix("/").unwrap_or(path)),
    };
    format!("{drive}{}", rest.to_string_lossy().replace('/', "\\"))
}

/// The Wine for the prefix `drive_c` belongs to: `UPSCALE_WINE`, the one `setup-topaz.sh` puts
/// next to the prefix, the `/opt/wine-topaz` package, or the system's.
fn find_wine(drive_c: &Path) -> Option<PathBuf> {
    if let Some(wine) = std::env::var_os("UPSCALE_WINE").map(PathBuf::from) {
        return wine.is_file().then_some(wine);
    }
    let beside = drive_c
        .parent()
        .and_then(Path::parent)
        .map(|d| d.join("wine/bin/wine"));
    beside
        .into_iter()
        .chain([PathBuf::from("/opt/wine-topaz/bin/wine")])
        .find(|w| w.is_file())
        .or_else(|| find_exe("wine", &[]))
}

/// `setup-topaz.sh`: next to the `scripts` folder in an installed app, in `resources/linux` in a
/// checkout.
pub fn setup_script() -> Option<PathBuf> {
    let dir = super::find_scripts_dir()?;
    let above = dir.parent()?;
    ["setup-topaz.sh", "linux/setup-topaz.sh"]
        .into_iter()
        .map(|p| above.join(p))
        .find(|p| p.is_file())
}

/// The last percentage in a piece of curl's progress bar (`####   45.3%`).
fn progress_percent(text: &str) -> Option<u32> {
    let bar = text.rsplit(['\r', '\n']).find(|p| p.ends_with('%'))?;
    let n = bar.trim_end_matches('%').rsplit([' ', '#']).next()?;
    n.parse::<f64>().ok().map(|p| p as u32)
}

/// Runs `setup-topaz.sh`: the whole setup, or only Topaz's window to sign in. `status` hears its
/// steps. Ends when the user has closed Topaz.
pub async fn run_setup(
    script: &Path,
    sign_in_only: bool,
    control: &crate::pipeline::Control,
    status: &(dyn Fn(&str) + Sync),
) -> Result<()> {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
    let mut args = vec![script.as_os_str().to_owned()];
    if sign_in_only {
        args.push("--sign-in".into());
    }
    let group = crate::platform::ProcessGroup::new()?;
    let mut child = crate::platform::command(Path::new("bash"), &args)
        .env("UPSCALE_TOPAZ_ROOT", app_data_dir().join("topaz"))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    group.add(&child)?;
    let step = std::sync::Mutex::new(String::new());
    let mut lines = BufReader::new(child.stdout.take().expect("piped")).lines();
    let said = async {
        while let Ok(Some(line)) = lines.next_line().await {
            status(&line);
            *step.lock().expect("step") = line;
        }
    };
    let mut err = child.stderr.take().expect("piped");
    let mut why = String::new();
    let errors = async {
        let mut buf = [0u8; 1024];
        while let Ok(n @ 1..) = err.read(&mut buf).await {
            let text = String::from_utf8_lossy(&buf[..n]).into_owned();
            if let Some(p) = progress_percent(&text) {
                status(&format!("{} {p}%", step.lock().expect("step")));
            }
            why.push_str(&text);
        }
    };
    // Wine's background processes can keep both open after the script has ended
    let ended = tokio::select! {
        s = async {
            tokio::select! {
                s = child.wait() => s,
                () = async { tokio::join!(said, errors); std::future::pending().await } => unreachable!(),
            }
        } => s?,
        () = control.wait_cancelled() => {
            group.kill();
            let _ = child.wait().await;
            return Err(Error::Tool("Stopped.".into()));
        }
    };
    if ended.success() {
        return Ok(());
    }
    Err(Error::Tool(setup_error(&why)))
}

/// Why the setup script stopped: its own message, or curl's when a download failed.
fn setup_error(stderr: &str) -> String {
    let last = |prefix: &str| {
        stderr
            .rsplit(['\r', '\n'])
            .find_map(|l| l.strip_prefix(prefix))
    };
    match (last("setup-topaz: "), last("curl: ")) {
        (Some(why), _) => why.to_string(),
        (None, Some(why)) => format!("The download failed: {why}"),
        (None, None) => "The setup stopped without saying why.".to_string(),
    }
}

/// Where Video AI puts the folder holding its ffmpeg (`TopazPath` overrides it).
pub fn default_dir() -> Option<PathBuf> {
    if cfg!(target_os = "linux") {
        return Some(app_data_dir().join("topaz/prefix/drive_c").join(IN_DRIVE_C));
    }
    if cfg!(target_os = "macos") {
        Some(Path::new(MAC_APP).join("Contents").join("MacOS"))
    } else {
        env_dir("ProgramFiles", &["Topaz Labs LLC", "Topaz Video AI"])
    }
}

/// Topaz's ffmpeg in `dir`.
pub fn ffmpeg_path(dir: &Path) -> PathBuf {
    if cfg!(target_os = "linux") {
        dir.join("ffmpeg.exe")
    } else {
        dir.join(exe("ffmpeg"))
    }
}

/// True when `dir` holds Topaz's ffmpeg.
pub fn is_installed(dir: &Path) -> bool {
    ffmpeg_path(dir).is_file()
}

/// The models folder when `TVAI_MODEL_DIR` isn't set: `%ProgramData%\…\models` on Windows,
/// `Contents/Resources/models` next to `Contents/MacOS` in the macOS bundle.
fn default_models_dir(dir: &Path) -> Option<PathBuf> {
    if cfg!(target_os = "linux") {
        return drive_c(dir).map(|c| c.join("ProgramData/Topaz Labs LLC/Topaz Video AI/models"));
    }
    if cfg!(target_os = "macos") {
        dir.parent().map(|c| c.join("Resources").join("models"))
    } else {
        env_dir(
            "ProgramData",
            &["Topaz Labs LLC", "Topaz Video AI", "models"],
        )
    }
}

/// Where Topaz writes downloaded models and its caches when `TVAI_MODEL_DATA_DIR` isn't set: the
/// models folder on Windows. On macOS that folder is inside the signed app bundle, and the
/// command-line ffmpeg aborts creating `coreMLCache` there ("Operation not permitted"), so it's
/// the app's own data folder (`appDataLocalFolder`) instead.
fn default_data_dir(models: PathBuf) -> PathBuf {
    if cfg!(target_os = "macos") {
        env_dir(
            "HOME",
            &[
                "Library",
                "Application Support",
                "Topaz Labs LLC",
                "Topaz Video AI",
                "models",
            ],
        )
        .unwrap_or(models)
    } else {
        models
    }
}

/// Finds Topaz in `dir`; warns when the sign-in file is missing.
pub fn init_topaz(runner: &dyn Runner, dir: &Path, log: &dyn Log) -> Result<Topaz> {
    let ffmpeg = ffmpeg_path(dir);
    if !ffmpeg.is_file() {
        return Err(Error::Tool(format!(
            "Topaz Video AI's {} was not found in '{}'. The Topaz profiles upscale with Topaz Video AI 7.x. \
             {}, or set \"TopazPath\" in upscale-settings.json.",
            ffmpeg.file_name().unwrap_or_default().to_string_lossy(),
            dir.display(),
            if cfg!(target_os = "linux") {
                "Set it up in Settings → Topaz Video AI"
            } else {
                "Install it there, set Upscaler to vs to use the built-in upscaler"
            }
        )));
    }
    let default_models = default_models_dir(dir).unwrap_or_default();
    let var = |name: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| !p.as_os_str().is_empty())
    };
    let model_dir = var("TVAI_MODEL_DIR").unwrap_or_else(|| default_models.clone());
    let data_dir = var("TVAI_MODEL_DATA_DIR").unwrap_or_else(|| {
        let d = default_data_dir(default_models);
        // Topaz downloads models into it; a failure shows up in the self-test
        let _ = std::fs::create_dir_all(&d);
        d
    });
    let c_drive = drive_c(dir).filter(|_| cfg!(target_os = "linux"));
    if cfg!(target_os = "linux") && c_drive.is_none() {
        return Err(Error::Tool(format!(
            "'{}' is not in a Wine prefix (there's no drive_c folder above it), so Topaz can't run from there.",
            dir.display()
        )));
    }
    let wine = match c_drive {
        Some(c) => Some(find_wine(c).ok_or_else(|| {
            Error::Tool("Wine was not found, and Topaz Video AI needs it on Linux. Set it up in Settings → Topaz Video AI.".into())
        })?),
        None => None,
    };
    let signed_in = model_dir.join("auth.tpz").is_file();
    if !signed_in {
        log.warn(&format!(
            "Topaz sign-in file not found in {}. If the self-test fails, open Topaz Video AI once and sign in.",
            model_dir.display()
        ));
    }
    let as_topaz_sees = |p: &Path| match c_drive {
        Some(c) => windows_path(p, c),
        None => p.to_string_lossy().into_owned(),
    };
    let mut env = vec![
        ("TVAI_MODEL_DIR".into(), as_topaz_sees(&model_dir)),
        ("TVAI_MODEL_DATA_DIR".into(), as_topaz_sees(&data_dir)),
    ];
    if let Some(prefix) = c_drive.and_then(Path::parent) {
        env.extend([
            ("WINEPREFIX".into(), prefix.to_string_lossy().into_owned()),
            // Only Topaz's own messages in the logs, and no menu entries or .NET prompts
            ("WINEDEBUG".into(), "-all".into()),
            (
                "WINEDLLOVERRIDES".into(),
                "winemenubuilder.exe=d;mscoree=d;mshtml=d".into(),
            ),
            // The Vulkan renderer names the real graphics card, which Topaz looks up
            ("WINE_D3D_CONFIG".into(), "renderer=vulkan".into()),
        ]);
    }
    Ok(Topaz {
        version: app_version(runner, dir).unwrap_or_else(|| "unknown version".into()),
        ffmpeg,
        env,
        signed_in,
        wine,
    })
}

/// Video AI's version: the Windows app's ProductVersion, or the macOS bundle's
/// `CFBundleShortVersionString` (`Contents/Info.plist`, next to `Contents/MacOS`).
fn app_version(runner: &dyn Runner, dir: &Path) -> Option<String> {
    if cfg!(target_os = "macos") {
        let plist = dir.parent()?.join("Info.plist");
        if !plist.is_file() {
            return None;
        }
        let mut args: Vec<OsString> = ["-extract", "CFBundleShortVersionString", "raw", "-o", "-"]
            .map(OsString::from)
            .into();
        args.push(plist.into());
        let out = runner.output(Path::new("/usr/bin/plutil"), &args).ok()?;
        let version = out.stdout.trim().to_string();
        return (out.success() && !version.is_empty()).then_some(version);
    }
    if cfg!(target_os = "linux") {
        return version_resource(&std::fs::read(dir.join("Topaz Video AI.exe")).ok()?);
    }
    product_version(runner, &dir.join("Topaz Video AI.exe"))
}

/// ProductVersion from a Windows executable's version resource: the UTF-16 key, padding, then
/// the UTF-16 value.
fn version_resource(exe: &[u8]) -> Option<String> {
    let key: Vec<u8> = "ProductVersion\0"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    let at = exe.windows(key.len()).rposition(|w| w == key)? + key.len();
    let value: String = exe[at..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| u16::from_le_bytes(*b))
        .skip_while(|c| *c == 0)
        .take_while(|c| *c != 0)
        .take(32)
        .filter_map(|c| char::from_u32(c.into()))
        .collect();
    value
        .starts_with(|c: char| c.is_ascii_digit())
        .then_some(value)
}

/// A Windows executable's ProductVersion. The path goes in through an environment variable,
/// so it is never part of a command string.
fn product_version(runner: &dyn Runner, exe: &Path) -> Option<String> {
    if !cfg!(windows) || !exe.is_file() {
        return None;
    }
    let ps = super::find_exe("powershell", &[])?;
    let args: Vec<OsString> = [
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        "(Get-Item -LiteralPath $env:UPSCALE_EXE).VersionInfo.ProductVersion",
    ]
    .map(OsString::from)
    .into();
    let out = runner
        .output_env(&ps, &args, &[("UPSCALE_EXE".into(), exe.into())])
        .ok()?;
    Some(out.stdout.trim().to_string()).filter(|v| !v.is_empty())
}

/// y4m carries no colour info: tag the frames BT.709 (upscale.vpy prep converts to it), run
/// the model at the output size, then resize exactly to it as the app does (also corrects
/// anamorphic sources, since W x H is the display size). `filter` is the `tvai_up` settings;
/// the script left out the `tvai_up=` name, which ffmpeg rejects.
pub fn topaz_chain(filter: &str, w: u32, h: u32) -> String {
    let settings = filter.strip_prefix("tvai_up=").unwrap_or(filter);
    format!(
        "setparams=range=tv:color_primaries=bt709:color_trc=bt709:colorspace=bt709,\
         tvai_up={settings}:w={w}:h={h},scale=w={w}:h={h}:flags=lanczos,setsar=1,format=yuv420p10le"
    )
}

/// The first `model=` part of the filter, e.g. `model=prob-4`.
pub fn filter_model(filter: &str) -> &str {
    let settings = filter.strip_prefix("tvai_up=").unwrap_or(filter);
    settings.split(':').next().unwrap_or("")
}

pub fn selftest_args(filter: &str) -> Vec<OsString> {
    let vf = format!("format=yuv420p10le,{}", topaz_chain(filter, 1280, 720));
    [
        "-hide_banner",
        "-nostdin",
        "-v",
        "error",
        "-sws_flags",
        "spline+accurate_rnd+full_chroma_int",
        "-f",
        "lavfi",
        "-i",
        "testsrc2=s=640x360:r=24:d=0.5",
        "-vf",
        &vf,
        "-f",
        "yuv4mpegpipe",
        "-strict",
        "-1",
        "-",
    ]
    .map(OsString::from)
    .into()
}

/// Checks a self-test's exit code and that stdout is a clean y4m stream (Topaz's own messages
/// must go to stderr, or they would corrupt the frames sent to SVT-AV1).
pub fn check_selftest(
    status: Option<i32>,
    stdout_head: &str,
    stderr: &str,
    filter: &str,
) -> Result<()> {
    if status != Some(0) {
        let tail: Vec<&str> = stderr
            .lines()
            .map(str::trim)
            // Not the reason: the engine's own progress log, and Mesa probing under Wine
            .filter(|l| !l.is_empty() && !l.contains(" INFO: ") && !l.contains("MESA-"))
            .filter(|l| !l.starts_with("pci id for fd"))
            .collect();
        let reason = tail[tail.len().saturating_sub(3)..].join(" | ");
        return Err(Error::Tool(format!(
            "Topaz Video AI failed its self-test ({filter}): {reason}. Open Topaz Video AI, check you're signed in, \
             and export a few seconds with this model once so it downloads."
        )));
    }
    let head: String = stdout_head.chars().take(9).collect();
    if head != "YUV4MPEG2" {
        return Err(Error::Tool(format!(
            "Topaz Video AI's ffmpeg wrote something other than video to its output (starts with '{head}'), \
             so it can't be piped to the encoder. Please send the batch log."
        )));
    }
    Ok(())
}

pub const NOT_SIGNED_IN: &str = if cfg!(target_os = "linux") {
    "Topaz Video AI isn't signed in, so it would put a watermark on every video. \
     Open it from Settings → Topaz Video AI, sign in with your Topaz account, then try again."
} else {
    "Topaz Video AI isn't signed in, so it would put a watermark on every video. \
     Open Topaz Video AI, sign in with your Topaz account, then try again."
};

/// Whether the engine's log (`TVAI_ALWAYS_LOG`) says it watermarks the output.
pub fn adds_watermark(log: &str) -> bool {
    log.lines()
        .any(|l| l.contains("Adding watermark") || l.contains("Applying watermark"))
}

/// Whether a line is only there because of `TVAI_ALWAYS_LOG`: the engine's own running
/// commentary, a couple of hundred lines per start.
pub fn is_chatter(line: &str) -> bool {
    line.contains(" INFO: ")
}

/// Upscales a short test pattern with the configured model, so a missing sign-in, model or
/// GPU problem stops the batch up front with Topaz's own error.
pub fn selftest(runner: &dyn Runner, topaz: &Topaz, filter: &str, log: &dyn Log) -> Result<()> {
    // Without a valid sign-in Topaz still succeeds, but stamps its watermark on every frame.
    // That's stopped here, before a batch is wasted on it. The sign-in file is only looked for
    // under Wine: elsewhere the Topaz app may keep it in another place.
    if topaz.wine.is_some() && !topaz.signed_in {
        return Err(Error::Tool(NOT_SIGNED_IN.into()));
    }
    let (program, args) = topaz.command(selftest_args(filter));
    let out = runner.output_env(program, &args, &topaz.env_os())?;
    check_selftest(out.status, &out.stdout, &out.stderr, filter)?;
    if adds_watermark(&out.stderr) {
        return Err(Error::Tool(NOT_SIGNED_IN.into()));
    }
    log.info(&format!(
        "  Topaz self-test passed (Video AI {}, {})",
        topaz.version,
        filter_model(filter)
    ));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::DEFAULT_TOPAZ_FILTER;

    #[test]
    fn chain_matches_the_script() {
        assert_eq!(
            topaz_chain("model=prob-4:scale=0", 3840, 2160),
            "setparams=range=tv:color_primaries=bt709:color_trc=bt709:colorspace=bt709,tvai_up=model=prob-4:scale=0:w=3840:h=2160,\
             scale=w=3840:h=2160:flags=lanczos,setsar=1,format=yuv420p10le"
        );
        assert_eq!(
            topaz_chain("tvai_up=model=x", 2, 2),
            topaz_chain("model=x", 2, 2),
            "a pasted tvai_up= is accepted"
        );
        assert_eq!(filter_model(DEFAULT_TOPAZ_FILTER), "model=prob-4");
        assert_eq!(filter_model("tvai_up=model=prob-4:x=1"), "model=prob-4");
    }

    #[test]
    fn model_data_stays_out_of_the_mac_app_bundle() {
        let models = PathBuf::from("models");
        let data = default_data_dir(models.clone());
        if cfg!(target_os = "macos") {
            assert!(
                data.ends_with("Library/Application Support/Topaz Labs LLC/Topaz Video AI/models")
            );
        } else {
            assert_eq!(
                data, models,
                "Windows (and Wine) keeps models and data together"
            );
        }
    }

    #[test]
    fn wine_paths() {
        let dir = Path::new("/home/me/topaz/prefix/drive_c").join(IN_DRIVE_C);
        let c = drive_c(&dir).unwrap();
        assert_eq!(c, Path::new("/home/me/topaz/prefix/drive_c"));
        assert_eq!(
            windows_path(&c.join("ProgramData/Topaz Labs LLC"), c),
            r"C:\ProgramData\Topaz Labs LLC"
        );
        assert_eq!(windows_path(Path::new("/mnt/models"), c), r"Z:\mnt\models");
        assert_eq!(drive_c(Path::new("/opt/topaz")), None);
    }

    #[test]
    fn wine_runs_the_windows_ffmpeg() {
        let mut t = Topaz {
            ffmpeg: "/p/drive_c/ffmpeg.exe".into(),
            version: String::new(),
            env: Vec::new(),
            signed_in: true,
            wine: Some("/w/wine".into()),
        };
        let (program, args) = t.command(vec!["-version".into()]);
        assert_eq!(program, Path::new("/w/wine"));
        assert_eq!(args, ["/p/drive_c/ffmpeg.exe", "-version"]);
        t.wine = None;
        let (program, args) = t.command(vec!["-version".into()]);
        assert_eq!(program, Path::new("/p/drive_c/ffmpeg.exe"));
        assert_eq!(args, ["-version"]);
    }

    #[test]
    fn reads_curls_progress() {
        assert_eq!(progress_percent("\r####        45.3%"), Some(45));
        assert_eq!(progress_percent("## 1.0%\r######### 99.9%"), Some(99));
        assert_eq!(progress_percent("setup-topaz: wineboot failed\n"), None);
    }

    #[test]
    fn says_why_the_setup_stopped() {
        let curl = "\r### 60.2%\ncurl: (6) Could not resolve host\n";
        assert_eq!(
            setup_error(curl),
            "The download failed: (6) Could not resolve host"
        );
        assert_eq!(
            setup_error("noise\nsetup-topaz: zstd is not installed\n"),
            "zstd is not installed"
        );
        assert!(setup_error("").contains("without saying why"));
    }

    #[test]
    fn a_watermark_is_noticed() {
        let log = "2026-12-30 16:37:30 316  INFO:  Adding watermark\n";
        assert!(adds_watermark(log));
        assert!(!adds_watermark(
            "2026-12-30 16:37:44 316  INFO: Destroy calling watermark 316\n"
        ));
    }

    #[test]
    fn version_from_the_exe() {
        let utf16 = |s: &str| -> Vec<u8> { s.encode_utf16().flat_map(u16::to_le_bytes).collect() };
        let mut exe = b"MZ....".to_vec();
        exe.extend(utf16("ProductVersion\0\0"));
        exe.extend(utf16("7.1.5\0next"));
        assert_eq!(version_resource(&exe).as_deref(), Some("7.1.5"));
        assert_eq!(version_resource(b"MZ"), None);
    }

    #[test]
    fn selftest_checks() {
        assert!(check_selftest(Some(0), "YUV4MPEG2 W1280", "", "f").is_ok());
        let e = check_selftest(Some(0), "[tvai] lo", "", "f")
            .unwrap_err()
            .to_string();
        assert!(e.contains("starts with '[tvai] lo'"));
        let e = check_selftest(Some(1), "", "a\n\nb\nc\nd\n", "model=x")
            .unwrap_err()
            .to_string();
        assert!(e.starts_with("Topaz Video AI failed its self-test (model=x): b | c | d."));
    }
}
