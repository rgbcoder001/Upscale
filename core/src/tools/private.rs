//! The private tools folder: every tool lives under `<tools>` and is
//! downloaded there, checked against its published SHA-256. Nothing is installed system-wide
//! and the user's own Python is never touched.
//!
//! ```text
//! <tools>\python\          python-build-standalone 3.12 + VapourSynth and plugins (pip)
//! <tools>\python-mlrt\     the same with VapourSynth R79, only for vs-mlrt
//! <tools>\vs-mlrt\         vs-mlrt (cuda or vk)
//! <tools>\ffmpeg\          BtbN FFmpeg (ffmpeg, ffprobe, libsvtav1)
//! <tools>\mkvtoolnix\      MKVToolNix portable
//! <tools>\handbrake\       HandBrakeCLI
//! <tools>\dovi_tool\, <tools>\hdr10plus_tool\   for upscales with Dolby Vision or HDR10+
//! <tools>\7zip\7zr.exe     for the vs-mlrt 7z archive
//! ```

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::Value;

use super::install::Installer;
use super::pins::{self, Bundled, Pinned, Wheel};
use super::vapoursynth::{DEBAND_PACKAGES, VsEnv};
use super::{exe, find_file};
use crate::{Error, Result};

/// One install at a time (planning and a batch start can both ask for tools).
pub static INSTALL_LOCK: Mutex<()> = Mutex::new(());

/// What is installed in a tools folder (nothing is downloaded).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Located {
    pub python: Option<PathBuf>,
    pub vspipe: Option<PathBuf>,
    pub ffmpeg: Option<PathBuf>,
    pub ffprobe: Option<PathBuf>,
    pub mkvmerge: Option<PathBuf>,
    pub handbrake: Option<PathBuf>,
    pub seven_zip: Option<PathBuf>,
}

fn existing(p: PathBuf) -> Option<PathBuf> {
    p.is_file().then_some(p)
}

pub fn python_exe(tools: &Path, env: VsEnv) -> PathBuf {
    let root = tools.join(env.folder());
    if cfg!(windows) {
        root.join(exe("python"))
    } else {
        root.join("bin").join("python3")
    }
}

/// The real vspipe inside the VapourSynth package. pip's `Scriptsspipe.exe` is a launcher
/// with the Python path baked in, so it stops working when the tools folder moves.
pub fn vspipe_exe(tools: &Path, env: VsEnv) -> PathBuf {
    let root = tools.join(env.folder());
    let lib = if cfg!(windows) {
        root.join("Lib")
    } else {
        root.join("lib").join("python3.12")
    };
    lib.join("site-packages")
        .join("vapoursynth")
        .join(exe("vspipe"))
}

pub fn locate(tools: &Path) -> Located {
    let ffmpeg = find_file(&tools.join("ffmpeg"), &exe("ffmpeg"));
    Located {
        python: existing(python_exe(tools, VsEnv::Main)),
        vspipe: existing(vspipe_exe(tools, VsEnv::Main)),
        ffprobe: ffmpeg
            .as_deref()
            .and_then(Path::parent)
            .and_then(|d| existing(d.join(exe("ffprobe")))),
        ffmpeg,
        mkvmerge: find_file(&tools.join("mkvtoolnix"), &exe("mkvmerge")),
        handbrake: find_file(&tools.join("handbrake"), &exe("HandBrakeCLI")),
        seven_zip: existing(tools.join("7zip").join("7zr.exe")),
    }
}

fn stamp(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("SOURCE.txt"))
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

fn write_stamp(dir: &Path, value: &str) -> Result<()> {
    std::fs::write(dir.join("SOURCE.txt"), format!("{value}\n"))?;
    Ok(())
}

/// Installs the pinned build `pin` into `<tools>\<name>`, unless it's already there, and
/// returns the path of `exe_name` inside it. `inner` is the archive's own top folder, when it
/// has one that the tool folder replaces. Nothing is fetched when the stamp matches: tools only
/// change when Upscale's pins do ([`pins`]).
fn ensure_pinned(
    inst: &Installer,
    pin: &Pinned,
    name: &str,
    exe_name: &str,
    inner: Option<&str>,
    label: &str,
) -> Result<PathBuf> {
    let root = inst.tools_dir.join(name);
    let current = find_file(&root, exe_name);
    if let Some(exe) = &current
        && stamp(&root) == pin.stamp()
    {
        if inst.update {
            inst.log
                .info(&format!("  {label} ({}) is current", pin.name));
        }
        return Ok(exe.clone());
    }
    let installed = (|| -> Result<PathBuf> {
        let file = inst.fetch(&pin.download())?;
        let staging = inst.tools_dir.join(format!("{name}.new"));
        let _ = std::fs::remove_dir_all(&staging);
        if pin.name.ends_with(".AppImage") {
            extract_appimage(inst, &file, &staging, exe_name)?;
        } else if pin.name.ends_with(".flatpak") {
            extract_bundled(inst, &file, &pins::HANDBRAKE_CLI, &staging, exe_name)?;
        } else {
            inst.extract_zip(&file, &staging)?;
        }
        let unpacked = inner.map_or(staging.clone(), |d| staging.join(d));
        inst.replace_dir(&unpacked, &root)?;
        let _ = std::fs::remove_dir_all(&staging);
        write_stamp(&root, &pin.stamp())?;
        let _ = std::fs::remove_file(&file);
        find_file(&root, exe_name)
            .ok_or_else(|| Error::Tool(format!("{exe_name} not found in {}", pin.name)))
    })();
    match (installed, current) {
        (Ok(exe), _) => {
            inst.log.info(&format!("  {label} installed: {}", pin.name));
            Ok(exe)
        }
        // A tool that worked stays in use when its replacement can't be installed
        (Err(e), Some(old)) => {
            inst.log.warn(&format!(
                "Couldn't install {label} {} ({e}); using the version already installed.",
                pin.name
            ));
            Ok(old)
        }
        (Err(e), None) => Err(e),
    }
}

/// Unpacks an AppImage into `to` (running it as it is needs FUSE 2, which many distributions
/// no longer install) and writes a launcher `to/<exe_name>` that runs the program inside with
/// the libraries it was packed with.
fn extract_appimage(inst: &Installer, image: &Path, to: &Path, exe_name: &str) -> Result<()> {
    std::fs::create_dir_all(to)?;
    set_executable(image)?;
    // The runtime always unpacks into ./squashfs-root, hence `env -C`
    let args: Vec<OsString> = vec![
        "-C".into(),
        to.into(),
        image.into(),
        "--appimage-extract".into(),
    ];
    let out = inst.runner.output(Path::new("/usr/bin/env"), &args)?;
    if !out.success() || !to.join("squashfs-root/usr/bin").join(exe_name).is_file() {
        return Err(Error::Tool(format!(
            "Extracting {} failed: {}",
            image.display(),
            out.stderr.trim()
        )));
    }
    let launcher = to.join(exe_name);
    std::fs::write(&launcher, appimage_launcher(exe_name))?;
    set_executable(&launcher)
}

/// Finds its own folder at run time, so the tools folder can be moved.
fn appimage_launcher(exe_name: &str) -> String {
    format!(
        "#!/bin/sh\nroot=\"$(dirname \"$(readlink -f \"$0\")\")/squashfs-root/usr\"\n\
         LD_LIBRARY_PATH=\"$root/lib\" exec \"$root/bin/{exe_name}\" \"$@\"\n"
    )
}

/// Takes one program out of a Flatpak bundle, as `to/<exe_name>`, without Flatpak.
fn extract_bundled(
    inst: &Installer,
    bundle: &Path,
    program: &Bundled,
    to: &Path,
    exe_name: &str,
) -> Result<()> {
    std::fs::create_dir_all(to)?;
    let packed = to.join("block.xz");
    copy_part(bundle, program.block, u64::MAX, &packed)?;
    // What follows the block is left alone (--single-stream)
    let args: Vec<OsString> = vec!["-d".into(), "--single-stream".into(), (&packed).into()];
    let out = inst.runner.output(Path::new("xz"), &args)?;
    if !out.success() {
        return Err(Error::Tool(format!(
            "Extracting {} failed: {}",
            bundle.display(),
            out.stderr.trim()
        )));
    }
    // xz keeps it when something follows the block
    let _ = std::fs::remove_file(&packed);
    let (block, exe) = (to.join("block"), to.join(exe_name));
    copy_part(&block, program.start, program.size, &exe)?;
    std::fs::remove_file(&block)?;
    if super::fetch::sha256_file(&exe)? != program.sha256 {
        return Err(Error::Tool(format!(
            "{exe_name} in {} isn't the expected file",
            bundle.display()
        )));
    }
    set_executable(&exe)
}

/// Copies up to `size` bytes of `from`, starting at `start`, into the new file `to`.
fn copy_part(from: &Path, start: u64, size: u64, to: &Path) -> Result<()> {
    use std::io::{Read, Seek, SeekFrom};
    let mut from = std::fs::File::open(from)?;
    from.seek(SeekFrom::Start(start))?;
    std::io::copy(&mut from.take(size), &mut std::fs::File::create(to)?)?;
    Ok(())
}

fn set_executable(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// `7zr.exe`, the standalone 7-Zip console extractor.
pub fn init_7zr(inst: &Installer) -> Result<PathBuf> {
    let pin = &pins::SEVEN_ZIP;
    let dir = inst.tools_dir.join("7zip");
    let exe = dir.join("7zr.exe");
    if exe.is_file() && stamp(&dir) == pin.stamp() {
        return Ok(exe);
    }
    let file = inst.fetch(&pin.download())?;
    std::fs::create_dir_all(&dir)?;
    std::fs::copy(file, &exe)?;
    write_stamp(&dir, &pin.stamp())?;
    Ok(exe)
}

/// Python 3.12 from python-build-standalone, in the folder of `env`.
pub fn init_python(inst: &Installer, env: VsEnv) -> Result<PathBuf> {
    // The archive holds a top-level python\ folder
    let exe_name = if cfg!(windows) {
        exe("python")
    } else {
        "python3".into()
    };
    let python = ensure_pinned(
        inst,
        &pins::PYTHON,
        env.folder(),
        &exe_name,
        Some("python"),
        "Python",
    )?;
    // `find_file` searches below the folder; the interpreter is the one at its top
    let top = python_exe(&inst.tools_dir, env);
    Ok(if top.is_file() { top } else { python })
}

/// The newest release of a PyPI package (the optional deband plugin, which isn't pinned).
fn numeric(v: &str) -> Option<Vec<u64>> {
    v.split('.').map(|p| p.parse().ok()).collect()
}

/// The newest wheel for this OS (`linux`: manylinux, else Windows) of `json` (PyPI's `/pypi/<name>/json`): (version, sha256).
/// Pre-releases (versions with letters) are skipped.
pub fn pick_wheel(json: &Value, linux: bool) -> Option<(String, String)> {
    let releases = json.get("releases")?.as_object()?;
    let wheel = |files: &Value| {
        files.as_array()?.iter().find_map(|f| {
            let name = f.get("filename")?.as_str()?;
            let native = if linux {
                name.contains("manylinux") && name.ends_with("x86_64.whl")
            } else {
                name.ends_with("win_amd64.whl")
            };
            let ok = native || name.ends_with("-none-any.whl");
            ok.then(|| f.pointer("/digests/sha256")?.as_str().map(str::to_string))?
        })
    };
    releases
        .iter()
        .filter(|(v, _)| numeric(v).is_some())
        .filter_map(|(v, files)| Some((numeric(v).unwrap_or_default(), v.clone(), wheel(files)?)))
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, v, sha)| (v, sha))
}

/// A pip requirements file with a hash per package (`--require-hashes`).
pub fn requirements(pins: &[(String, String, String)]) -> String {
    pins.iter()
        .map(|(name, version, sha)| format!("{name}=={version} --hash=sha256:{sha}\n"))
        .collect()
}

/// The installed wheels as pip reports them (`name==version`, lower case), to tell whether the
/// pinned set is already there.
fn installed_wheels(inst: &Installer, python: &Path) -> Vec<String> {
    let args = ["-m", "pip", "freeze", "--disable-pip-version-check"].map(OsString::from);
    inst.runner
        .output(python, &args)
        .map(|o| {
            o.stdout
                .lines()
                .map(|l| l.trim().to_ascii_lowercase().replace('_', "-"))
                .collect()
        })
        .unwrap_or_default()
}

/// Whether every pinned wheel is installed at its pinned version.
pub fn wheels_current(installed: &[String], wheels: &[Wheel]) -> bool {
    wheels.iter().all(|w| {
        let want = format!("{}=={}", w.name, w.version).to_ascii_lowercase();
        installed.contains(&want)
    })
}

/// pip-installs hash-checked wheels into the private Python: (name, version, sha256).
fn pip_install_pinned(
    inst: &Installer,
    python: &Path,
    pins: &[(String, String, String)],
) -> Result<()> {
    let file = inst.downloads_dir().join("requirements.txt");
    std::fs::create_dir_all(inst.downloads_dir())?;
    std::fs::write(&file, requirements(pins))?;
    let shown: Vec<String> = pins.iter().map(|(n, v, _)| format!("{n}=={v}")).collect();
    inst.log.info(&format!("  pip install {}", shown.join(" ")));
    let mut args: Vec<OsString> = [
        "-m",
        "pip",
        "install",
        "--disable-pip-version-check",
        "--no-deps",
        "--only-binary",
        ":all:",
        "--require-hashes",
        "--upgrade",
        "-r",
    ]
    .map(OsString::from)
    .into();
    args.push(file.into());
    let out = inst.runner.output(python, &args)?;
    if !out.success() {
        let tail: Vec<&str> = out.stderr.lines().rev().take(3).collect();
        return Err(Error::Tool(format!(
            "pip failed: {}",
            tail.into_iter().rev().collect::<Vec<_>>().join(" | ")
        )));
    }
    Ok(())
}

/// Tells vspipe which Python to use. On Linux `vapoursynth config` can't work that out for
/// python-build-standalone (its `python3` has libpython built in, and vspipe needs the shared
/// one next to it), so the same code gets the path from here. It adds one entry for this tools
/// folder to `~/.config/vapoursynth/vapoursynth.toml` and keeps the others.
const LINUX_VS_CONFIG: &str = "\
import pathlib, sys
import vapoursynth._utils as u
lib = pathlib.Path(sys.prefix, 'lib', 'libpython%d.%d.so.1.0' % sys.version_info[:2])
u._find_python_symbol_path = lambda: lib
u.vapoursynth_config()
";

/// VapourSynth installed through pip needs a one-time "vapoursynth config" (run through the
/// interpreter, not the Scripts launcher, which breaks when the tools folder moves).
fn configure_vapoursynth(inst: &Installer, python: &Path) {
    let args = if cfg!(target_os = "linux") {
        vec!["-c", LINUX_VS_CONFIG]
    } else {
        vec!["-m", "vapoursynth", "config"]
    };
    let args: Vec<OsString> = args.into_iter().map(OsString::from).collect();
    let _ = inst.runner.output(python, &args);
}

/// VapourSynth and its plugins at their pinned versions ([`VsEnv::wheels`]).
pub fn install_vapoursynth(inst: &Installer, python: &Path, env: VsEnv) -> Result<()> {
    if wheels_current(&installed_wheels(inst, python), env.wheels()) {
        // They may still not be set up here, e.g. after the tools folder was moved
        configure_vapoursynth(inst, python);
        return Ok(());
    }
    let wheels: Vec<(String, String, String)> = env
        .wheels()
        .iter()
        .map(|w| (w.name.into(), w.version.into(), w.sha256.into()))
        .collect();
    pip_install_pinned(inst, python, &wheels)?;
    configure_vapoursynth(inst, python);
    Ok(())
}

/// The optional f3kdb deband plugin, newest release; true when one installed.
pub fn install_deband(inst: &Installer, python: &Path) -> bool {
    DEBAND_PACKAGES.iter().any(|pkg| {
        let newest = inst
            .http_json(&format!("https://pypi.org/pypi/{pkg}/json"))
            .ok()
            .and_then(|json| pick_wheel(&json, cfg!(target_os = "linux")));
        newest.is_some_and(|(version, sha)| {
            pip_install_pinned(inst, python, &[(pkg.to_string(), version, sha)]).is_ok()
        })
    })
}

/// FFmpeg (BtbN build, with libsvtav1) in `<tools>\ffmpeg`.
pub fn init_ffmpeg(inst: &Installer) -> Result<PathBuf> {
    ensure_pinned(
        inst,
        &pins::FFMPEG,
        "ffmpeg",
        &exe("ffmpeg"),
        None,
        "FFmpeg (BtbN)",
    )
}

/// MKVToolNix portable in `<tools>\mkvtoolnix`.
pub fn init_mkvtoolnix(inst: &Installer) -> Result<PathBuf> {
    ensure_pinned(
        inst,
        &pins::MKVTOOLNIX,
        "mkvtoolnix",
        &exe("mkvmerge"),
        None,
        "MKVToolNix",
    )
}

/// dovi_tool and hdr10plus_tool, installed when a film with their kind of HDR is upscaled.
pub fn init_dovi(inst: &Installer) -> Result<PathBuf> {
    let name = "dovi_tool";
    ensure_pinned(inst, &pins::DOVI, name, &exe(name), None, name)
}

pub fn init_hdr10plus(inst: &Installer) -> Result<PathBuf> {
    let name = "hdr10plus_tool";
    ensure_pinned(inst, &pins::HDR10PLUS, name, &exe(name), None, name)
}

/// HandBrakeCLI in `<tools>\handbrake`, if this release's build is installed there.
pub fn current_handbrake(tools: &Path) -> Option<PathBuf> {
    let root = tools.join("handbrake");
    find_file(&root, &exe("HandBrakeCLI")).filter(|_| stamp(&root) == pins::HANDBRAKE.stamp())
}

/// HandBrakeCLI in `<tools>\handbrake`: HandBrake's own build.
pub fn init_handbrake(inst: &Installer) -> Result<PathBuf> {
    ensure_pinned(
        inst,
        &pins::HANDBRAKE,
        "handbrake",
        &exe("HandBrakeCLI"),
        None,
        "HandBrakeCLI",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn locates_only_inside_the_tools_folder() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            locate(dir.path()),
            Located::default(),
            "PATH is not consulted"
        );
        let t = dir.path();
        // The executables' names on this OS (`ffmpeg.exe` on Windows, `ffmpeg` elsewhere)
        for f in [
            python_exe(Path::new(""), VsEnv::Main)
                .to_string_lossy()
                .into_owned(),
            vspipe_exe(Path::new(""), VsEnv::Main)
                .to_string_lossy()
                .into_owned(),
            format!("ffmpeg/ffmpeg-n9.0/bin/{}", exe("ffmpeg")),
            format!("ffmpeg/ffmpeg-n9.0/bin/{}", exe("ffprobe")),
            format!("mkvtoolnix/mkvtoolnix/{}", exe("mkvmerge")),
            format!("handbrake/{}", exe("HandBrakeCLI")),
            "7zip/7zr.exe".into(),
        ] {
            let p = t.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "").unwrap();
        }
        let l = locate(t);
        assert!(
            l.ffprobe
                .unwrap()
                .ends_with(format!("bin/{}", exe("ffprobe")))
        );
        assert!(
            l.mkvmerge
                .unwrap()
                .ends_with(format!("mkvtoolnix/{}", exe("mkvmerge")))
        );
        assert!(
            l.python.is_some()
                && l.vspipe.is_some()
                && l.handbrake.is_some()
                && l.seven_zip.is_some()
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_program_is_cut_out_of_a_bundle() {
        use crate::process::{Runner, SystemRunner};
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        std::fs::write(at("part"), b"head:hello:tail").unwrap();
        let xz = |f: PathBuf| SystemRunner.output(Path::new("xz"), &[f.into()]);
        assert!(xz(at("part")).unwrap().success());
        let mut bundle = b"flatpak header".to_vec();
        let block = bundle.len() as u64;
        bundle.extend(std::fs::read(at("part.xz")).unwrap());
        bundle.extend(b"the next block");
        std::fs::write(at("app.flatpak"), bundle).unwrap();

        let log = crate::log::MemoryLog::default();
        let inst = Installer {
            runner: &SystemRunner,
            log: &log,
            tools_dir: dir.path().into(),
            system: false,
            update: false,
            progress: None,
        };
        let mut program = Bundled {
            block,
            start: 5,
            size: 5,
            sha256: "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824",
        };
        let take = |p: &Bundled| extract_bundled(&inst, &at("app.flatpak"), p, &at("out"), "tool");
        take(&program).unwrap();
        assert_eq!(std::fs::read(at("out/tool")).unwrap(), b"hello");
        let left: Vec<_> = std::fs::read_dir(at("out")).unwrap().collect();
        assert_eq!(left.len(), 1, "only the program is kept");
        program.start = 6;
        assert!(take(&program).is_err(), "the wrong bytes are refused");
    }

    #[test]
    fn appimage_tools_run_with_their_own_libraries() {
        assert_eq!(
            appimage_launcher("mkvmerge"),
            "#!/bin/sh\nroot=\"$(dirname \"$(readlink -f \"$0\")\")/squashfs-root/usr\"\n\
             LD_LIBRARY_PATH=\"$root/lib\" exec \"$root/bin/mkvmerge\" \"$@\"\n"
        );
    }

    #[test]
    fn wheels_and_requirements() {
        let file =
            |name: &str, sha: &str| json!({ "filename": name, "digests": { "sha256": sha } });
        let deband = json!({ "releases": {
            "2.0": [file("f3kdb-2.0.tar.gz", "src"), file("f3kdb-2.0-py3-none-win_amd64.whl", "w20")],
            "10.0": [file("f3kdb-10.0-py3-none-win_amd64.whl", "w10")],
            "11rc1": [file("f3kdb-11rc1-py3-none-win_amd64.whl", "x")] } });
        assert_eq!(
            pick_wheel(&deband, false),
            Some(("10.0".into(), "w10".into())),
            "the newest numbered release, compared as numbers; pre-releases are skipped"
        );
        let sdist = json!({ "releases": { "1": [file("f3kdb-1.tar.gz", "src")] } });
        assert_eq!(pick_wheel(&sdist, false), None, "a wheel, not the source");
        assert_eq!(pick_wheel(&deband, true), None, "Windows wheels only");
        let linux = json!({ "releases": { "9": [
            file("neo_f3kdb-9-py3-none-win_amd64.whl", "win"),
            file("neo_f3kdb-9-py3-none-manylinux_2_28_aarch64.whl", "arm"),
            file("neo_f3kdb-9-py3-none-manylinux_2_28_x86_64.whl", "x64")] } });
        assert_eq!(pick_wheel(&linux, true), Some(("9".into(), "x64".into())));
        assert_eq!(
            requirements(&[
                ("vapoursynth".into(), "79".into(), "w79".into()),
                ("vapoursynth-bestsource".into(), "21".into(), "a21".into())
            ]),
            "vapoursynth==79 --hash=sha256:w79\nvapoursynth-bestsource==21 --hash=sha256:a21\n"
        );
        // pip freeze writes underscores and capitals as the packages do
        let installed: Vec<String> = [
            "VapourSynth==79",
            "vapoursynth_bestsource==21.0",
            "vapoursynth-vivtc==2.0",
            "vapoursynth-descale==12",
            "vapoursynth-mvtools==29",
            "vapoursynth-akarin==1.5.0",
            "pip==25.3",
        ]
        .iter()
        .map(|l| l.to_ascii_lowercase().replace('_', "-"))
        .collect();
        assert!(wheels_current(&installed, pins::VS_WHEELS_MLRT));
        assert!(
            !wheels_current(&installed[1..], pins::VS_WHEELS_MLRT),
            "VapourSynth itself is missing"
        );
        let older: Vec<String> = installed
            .iter()
            .map(|l| l.replace("akarin==1.5.0", "akarin==1.4.0"))
            .collect();
        assert!(
            !wheels_current(&older, pins::VS_WHEELS_MLRT),
            "a plugin at another version"
        );
    }
}
