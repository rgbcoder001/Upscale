//! Headless driver for `upscale-core`.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand};
use serde_json::{Map, Value};
use upscale_core::batch::{self, Batch};
use upscale_core::disk::free_space;
use upscale_core::gpu::{list_gpus, pick_gpu};
use upscale_core::log::{FileLog, Log};
use upscale_core::pipeline::{Control, JobResult, RunEnv};
use upscale_core::process::Runner;
use upscale_core::process::SystemRunner;
use upscale_core::queue::AppSettings;
use upscale_core::report::render_plan;
use upscale_core::settings::{find_settings_files, settings_dir};
use upscale_core::settings::{parse_option, resolve};
use upscale_core::tools::install::Installer;
use upscale_core::tools::set::{Needs, ToolSet, ToolStatus};
use upscale_core::tools::{self, default_tools_dir, find_scripts_dir};
use upscale_core::{Event, ProfileId};

#[derive(Parser)]
#[command(name = "upscale-cli", version = upscale_core::VERSION, about = "Upscale anime and CG to 4K AV1")]
struct Cli {
    /// Use tools from PATH and install them with winget/pip system-wide (the script's way),
    /// instead of the private tools folder. Always on for macOS (Homebrew tools; there are no
    /// private downloads for it).
    #[arg(long, global = true)]
    system_tools: bool,
    #[command(subcommand)]
    command: Command,
}

static SYSTEM_TOOLS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Download progress on stderr, on one line.
fn print_progress(file: &str, done: u64, total: u64) {
    let mb = |b: u64| b / (1 << 20);
    if total > 0 && done >= total {
        eprintln!("\r    {file}: {} MB done   ", mb(total));
    } else if total > 0 {
        eprint!("\r    {file}: {} / {} MB   ", mb(done), mb(total));
    } else {
        eprint!("\r    {file}: {} MB   ", mb(done));
    }
}

fn installer<'a>(
    runner: &'a SystemRunner,
    log: &'a FileLog,
    tools_dir: PathBuf,
    update: bool,
) -> Installer<'a> {
    Installer {
        runner,
        log,
        tools_dir,
        update,
        system: SYSTEM_TOOLS.load(std::sync::atomic::Ordering::Relaxed),
        progress: Some(&print_progress),
    }
}

fn tools_dir_or_default(dir: Option<PathBuf>) -> Result<PathBuf> {
    let dir = std::path::absolute(dir.unwrap_or_else(default_tools_dir))?;
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

#[derive(Args)]
struct JobArgs {
    /// A video file, or a folder of them.
    path: PathBuf,
    /// Content profile: anime-topaz, anime, anime-av1, cg or live (default: from upscale-settings.json, else anime-topaz).
    #[arg(long)]
    profile: Option<ProfileId>,
    /// Output folder for finished files, logs and comparison images (default: the app's
    /// Settings → Output folder, so the app and the CLI share one place).
    #[arg(long)]
    out: Option<PathBuf>,
    /// Any script setting as Key=Value, e.g. --set Crf=12 --set Ivtc=off. Repeatable.
    #[arg(long = "set", value_name = "KEY=VALUE")]
    set: Vec<String>,
    /// Private tools folder. Default: <app data>/tools.
    #[arg(long)]
    tools_dir: Option<PathBuf>,
}

impl JobArgs {
    fn options(&self) -> Result<Map<String, Value>> {
        let mut map = Map::new();
        for kv in &self.set {
            let (k, v) = parse_option(kv).map_err(anyhow::Error::msg)?;
            map.insert(k, v);
        }
        if let Some(p) = self.profile {
            map.insert("Content".into(), Value::String(p.to_string()));
        }
        Ok(map)
    }

    fn out_dir(&self) -> Result<PathBuf> {
        let out = match &self.out {
            Some(o) => o.clone(),
            None => AppSettings::load().output_dir,
        };
        Ok(std::path::absolute(out)?)
    }
}

#[derive(Subcommand)]
enum Command {
    /// Find, install and self-test the external tools.
    Tools {
        /// Install missing tools and update all of them (the script's -UpdateTools).
        #[arg(long)]
        update: bool,
        /// Private tools folder (vs-mlrt, BtbN FFmpeg). Default: <app data>/tools.
        #[arg(long)]
        tools_dir: Option<PathBuf>,
        /// Skip the vs-mlrt and Topaz self-tests.
        #[arg(long)]
        no_selftest: bool,
        /// With --update: leave out vs-mlrt (several GB; only the Anime profile needs it).
        #[arg(long)]
        no_mlrt: bool,
        /// With --update: install or update MakeMKV (for ripping). It isn't notarized by Apple;
        /// it's checked against MakeMKV's PGP-signed hashes. Without this, MakeMKV is only
        /// installed when approved in the app (Settings → Ripping).
        #[arg(long)]
        install_makemkv: bool,
        /// Settings that affect tools, e.g. --set TopazPath=D:\r5ub --set Backend=ncnn.
        #[arg(long = "set", value_name = "KEY=VALUE")]
        set: Vec<String>,
    },
    /// Print the processing plan for a file or folder (like the script's -Plan).
    Plan {
        #[command(flatten)]
        job: JobArgs,
        /// Print the plan as JSON instead of text.
        #[arg(long)]
        json: bool,
    },
    /// Encode the same section unchunked and chunked, and compare size, VMAF and SSIM.
    Ab {
        /// A video file.
        path: PathBuf,
        /// Minutes from the middle of the file (0 = the whole file).
        #[arg(long, default_value_t = 12.0)]
        minutes: f64,
        /// Where the two encodes and the report go (default: the app's Output folder).
        #[arg(long)]
        out: Option<PathBuf>,
        /// Any script setting as Key=Value. Repeatable.
        #[arg(long = "set", value_name = "KEY=VALUE")]
        set: Vec<String>,
        /// Private tools folder. Default: <app data>/tools.
        #[arg(long)]
        tools_dir: Option<PathBuf>,
    },
    /// Time Proteus, AV1 and both at once on this computer (about two minutes).
    Speed {
        /// A 1080p video to test with (default: a generated picture).
        path: Option<PathBuf>,
        /// Print the result as JSON.
        #[arg(long)]
        json: bool,
        /// Private tools folder. Default: <app data>/tools.
        #[arg(long)]
        tools_dir: Option<PathBuf>,
    },
    /// Short clips of your own videos, to measure Proteus settings and the picture check on.
    Testset {
        #[command(subcommand)]
        action: TestsetAction,
    },
    /// Process a file or folder, printing progress as JSON lines.
    Run {
        #[command(flatten)]
        job: JobArgs,
        /// Encode a 30 s clip (720 frames) from the middle, video only.
        #[arg(long)]
        test_clip: bool,
        /// Folder for chunks and temporary audio (default: the app's Temp folder setting, else
        /// a work folder on this computer's own disk, as in the app).
        #[arg(long)]
        temp: Option<PathBuf>,
        /// Keep the intermediate video stream after muxing.
        #[arg(long)]
        keep_ivf: bool,
    },
}

#[derive(Subcommand)]
enum TestsetAction {
    /// Cut a clip from each file (copied as it is, without sound) into the test set.
    Add {
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// Where in the file, in percent.
        #[arg(long, default_value_t = 50.0)]
        at: f64,
        /// Seconds.
        #[arg(long, default_value_t = 4.0)]
        seconds: f64,
        #[command(flatten)]
        set: TestsetArgs,
    },
    /// Upscale every clip and print what the picture check measured. Clips of 720p and up are
    /// also halved and upscaled back, which scores each setting against the real picture.
    Run {
        /// Proteus settings to score, as tvai_up text. Repeatable. Upscale's own always runs.
        #[arg(long = "filter", value_name = "TVAI_UP")]
        filters: Vec<String>,
        #[command(flatten)]
        set: TestsetArgs,
    },
}

#[derive(Args)]
struct TestsetArgs {
    /// The clips' folder. Default: <app data>/testset.
    #[arg(long)]
    dir: Option<PathBuf>,
    /// Private tools folder. Default: <app data>/tools.
    #[arg(long)]
    tools_dir: Option<PathBuf>,
}

impl TestsetArgs {
    fn dir(&self) -> Result<PathBuf> {
        let dir = self
            .dir
            .clone()
            .unwrap_or_else(|| tools::app_data_dir().join("testset"));
        Ok(std::path::absolute(dir)?)
    }
}

/// Chunks and temporary audio without `--temp`: the app's Temp folder, else its local work
/// folder, so they never land on a shared output folder. A run interrupted while the default
/// was `<out>/.work` still has its chunks there and resumes from them.
fn default_temp_dir(out_dir: &Path) -> PathBuf {
    let legacy = out_dir.join(".work");
    if legacy.read_dir().is_ok_and(|mut d| d.next().is_some()) {
        return legacy;
    }
    AppSettings::load()
        .temp_dir
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or_else(tools::default_work_dir)
}

fn timestamp() -> String {
    chrono::Local::now().format("%Y%m%d-%H%M%S").to_string()
}

fn plan(job: &JobArgs, json: bool) -> Result<()> {
    if !job.path.exists() {
        bail!("'{}' does not exist", job.path.display());
    }
    let out_dir = job.out_dir()?;
    let log_dir = out_dir.join("logs");
    std::fs::create_dir_all(&log_dir).with_context(|| format!("creating {}", log_dir.display()))?;
    upscale_core::log::trim_run_logs(&log_dir, upscale_core::log::KEEP_RUN_LOGS);
    let stamp = timestamp();
    let log = FileLog::create(&log_dir.join(format!("plan-{stamp}.log")))?;

    let gpu = pick_gpu(&list_gpus(&SystemRunner));
    log.info(&gpu.log_line());
    let runner = SystemRunner;
    let probe = tools::set::ensure_probe(&installer(
        &runner,
        &log,
        tools_dir_or_default(job.tools_dir.clone())?,
        false,
    ))?;
    let b: Batch = batch::prepare(
        &job.path,
        &job.options()?,
        &out_dir,
        &runner,
        &gpu,
        &probe,
        &log,
    )?;
    if b.plans.is_empty() {
        println!("No video files found in '{}'.", b.input.display());
        return Ok(());
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&b)?);
        return Ok(());
    }
    let lines = render_plan(&b, free_space(&out_dir));
    let file = log_dir.join(format!("plan-{stamp}.txt"));
    std::fs::write(&file, lines.join("\r\n") + "\r\n")?;
    for l in &lines {
        println!("{l}");
    }
    log.info(&format!("Plan written to {}", file.display()));
    Ok(())
}

fn print_table(rows: &[ToolStatus]) {
    let width = rows.iter().map(|r| r.name.len()).max().unwrap_or(0);
    for r in rows {
        let mark = if r.ok { "ok " } else { "-- " };
        let version = r.version.as_deref().unwrap_or("");
        let mut detail = r
            .path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        if !r.note.is_empty() {
            if !detail.is_empty() {
                detail.push_str("  ");
            }
            detail.push_str(&format!("({})", r.note));
        }
        println!("{mark}{:<width$}  {version:<12} {detail}", r.name);
    }
}

fn tools(
    update: bool,
    tools_dir: Option<PathBuf>,
    no_selftest: bool,
    no_mlrt: bool,
    install_makemkv: bool,
    set: &[String],
) -> Result<()> {
    let runner = SystemRunner;
    let log = FileLog::stderr_only();
    let tools_dir = std::path::absolute(tools_dir.unwrap_or_else(default_tools_dir))?;
    let mut options = Map::new();
    for kv in set {
        let (k, v) = parse_option(kv).map_err(anyhow::Error::msg)?;
        options.insert(k, v);
    }
    let settings = resolve(&options, &[])?.settings;
    let gpu = pick_gpu(&list_gpus(&runner));
    log.info(&gpu.log_line());
    let backend = settings.backend.unwrap_or_else(|| gpu.default_backend());
    let vpy = find_scripts_dir().map(|d| d.join("upscale.vpy"));
    let topaz_dir = settings.topaz_dir();

    if update {
        std::fs::create_dir_all(&tools_dir)?;
        let inst = installer(&runner, &log, tools_dir.clone(), true);
        let set = tools::set::ensure(
            &inst,
            Needs {
                gpu: &gpu,
                mlrt: tools::mlrt::AVAILABLE && !no_mlrt,
                deband: settings.deband,
                handbrake: true,
            },
        )?;
        let approved = install_makemkv || AppSettings::load().makemkv_approved;
        match tools::makemkv::ensure(&inst, approved) {
            Err(e) if !approved => log.info(&format!("  {e} (or pass --install-makemkv)")),
            Err(e) => log.warn(&format!("MakeMKV (for ripping discs): {e}")),
            Ok(_) => {}
        }
        if !no_selftest && let Some(mlrt) = set.mlrt.as_deref() {
            let vpy = vpy
                .as_deref()
                .context("upscale.vpy not found (set UPSCALE_SCRIPTS_DIR)")?;
            tools::mlrt::selftest(
                &runner,
                &set.vspipe,
                vpy,
                backend,
                mlrt,
                &set.mlrt_root,
                &log,
            )?;
        }
        if let Some(dir) = topaz_dir
            .as_deref()
            .filter(|d| tools::topaz::is_installed(d))
        {
            let tested = tools::topaz::init_topaz(&runner, dir, &log).and_then(|t| {
                if no_selftest {
                    Ok(())
                } else {
                    tools::topaz::selftest(&runner, &t, &settings.topaz_filter, &log)
                }
            });
            if let Err(e) = tested {
                log.warn(&format!("Topaz (used for CG films): {e}"));
            }
        } else {
            log.info(&format!(
                "  Topaz Video AI not found in {} (only needed for CG films)",
                topaz_dir
                    .as_deref()
                    .map(|d| d.display().to_string())
                    .unwrap_or_default()
            ));
        }
        log.info("All tools are installed and up to date.");
    }

    let system = SYSTEM_TOOLS.load(std::sync::atomic::Ordering::Relaxed);
    let (rows, _) = tools::set::inspect(&runner, &tools_dir, &gpu, topaz_dir.as_deref(), system);
    println!("Tools folder: {}", tools_dir.display());
    print_table(&rows);
    if update || no_selftest {
        return Ok(());
    }

    // Self-tests of whatever is installed; a failure is reported and makes the exit code non-zero
    let mut failed = false;
    let find = |name: &str| {
        rows.iter()
            .find(|r| r.name == name && r.ok)
            .and_then(|r| r.path.clone())
    };
    match (find("VapourSynth"), find("vs-mlrt"), vpy.as_deref()) {
        (Some(vspipe), Some(mlrt), Some(vpy)) => {
            if let Err(e) = tools::mlrt::selftest(
                &runner,
                &vspipe,
                vpy,
                backend,
                &mlrt,
                &tools_dir.join("vs-mlrt"),
                &log,
            ) {
                log.warn(&e.to_string());
                failed = true;
            }
        }
        _ => log.info("  vs-mlrt self-test skipped (VapourSynth, vs-mlrt or upscale.vpy missing)"),
    }
    if let Some(dir) = topaz_dir
        .as_deref()
        .filter(|d| tools::topaz::is_installed(d))
    {
        let tested = tools::topaz::init_topaz(&runner, dir, &log)
            .and_then(|t| tools::topaz::selftest(&runner, &t, &settings.topaz_filter, &log));
        if let Err(e) = tested {
            log.warn(&format!("Topaz (used for CG films): {e}"));
            failed = true;
        }
    }
    if failed {
        bail!("a self-test failed");
    }
    Ok(())
}

/// Reads `pause`, `resume`, `stop` (after the current file), `continue` and `cancel` lines.
fn control_from_stdin(control: Arc<Control>) {
    std::thread::spawn(move || {
        for line in std::io::stdin().lines() {
            let Ok(line) = line else { break };
            match line.trim().to_ascii_lowercase().as_str() {
                "pause" => control.pause(),
                "resume" => control.resume(),
                "stop" => control.stop_after_current(true),
                "continue" => control.stop_after_current(false),
                "cancel" => control.cancel(),
                "" => {}
                other => {
                    eprintln!("unknown command '{other}' (pause, resume, stop, continue, cancel)")
                }
            }
        }
    });
}

fn run(job: &JobArgs, test_clip: bool, keep_ivf: bool, temp: Option<PathBuf>) -> Result<()> {
    if !job.path.exists() {
        bail!("'{}' does not exist", job.path.display());
    }
    let mut options = job.options()?;
    if test_clip {
        options.entry("Frames").or_insert(720.into());
        options.entry("Start").or_insert((-1).into());
    }
    let out_dir = job.out_dir()?;
    let temp = temp.map(std::path::absolute).transpose()?;
    let Some((_, results)) = execute(
        &job.path,
        &options,
        &out_dir,
        job.tools_dir.clone(),
        temp,
        keep_ivf,
        true,
    )?
    else {
        return Ok(());
    };
    if results
        .iter()
        .any(|r| r.result.starts_with("FAILED") || r.result == "cancelled")
    {
        bail!("not every file finished");
    }
    Ok(())
}

/// Tools, self-tests, plan and run for one input. `None` when there is nothing to do.
fn execute(
    path: &Path,
    options: &Map<String, Value>,
    out_dir: &Path,
    tools_dir: Option<PathBuf>,
    temp_dir: Option<PathBuf>,
    keep_ivf: bool,
    print_events: bool,
) -> Result<Option<(Batch, Vec<JobResult>)>> {
    let log_dir = out_dir.join("logs");
    std::fs::create_dir_all(&log_dir).with_context(|| format!("creating {}", log_dir.display()))?;
    upscale_core::log::trim_run_logs(&log_dir, upscale_core::log::KEEP_RUN_LOGS);
    let log = FileLog::create(&log_dir.join(format!("batch-{}.log", timestamp())))?;
    let runner = SystemRunner;

    // GPU, tools and self-tests first: a broken tool stops the batch before any file
    let gpu = pick_gpu(&list_gpus(&runner));
    log.info(&gpu.log_line());
    let input = std::path::absolute(path)?;
    let installer = installer(&runner, &log, tools_dir_or_default(tools_dir)?, false);
    // AutoPick first: the show's upscaler decides which tools are needed
    let options = &if resolve(options, &find_settings_files(&settings_dir(&input)))?
        .settings
        .needs_pick()
    {
        let probe = tools::set::ensure_probe(&installer)?;
        let videos = upscale_core::files::list_videos(&input)?;
        batch::with_pick(&input, &videos, options, &runner, &probe, &log)?
    } else {
        options.clone()
    };
    let settings = resolve(options, &find_settings_files(&settings_dir(&input)))?.settings;
    let mut toolset = tools::set::ensure(
        &installer,
        Needs {
            gpu: &gpu,
            // Only the vs-mlrt route needs it (about 4 GB; no macOS build)
            mlrt: settings.uses_vs_mlrt(),
            deband: settings.deband,
            handbrake: false,
        },
    )?;
    let vpy = find_scripts_dir()
        .context("upscale.vpy not found (set UPSCALE_SCRIPTS_DIR)")?
        .join("upscale.vpy");
    let backend = settings.backend.unwrap_or_else(|| gpu.default_backend());
    if settings.use_topaz() {
        let dir = settings.topaz_dir().context("no Topaz folder")?;
        let t = tools::topaz::init_topaz(&runner, &dir, &log)?;
        tools::topaz::selftest(&runner, &t, &settings.topaz_filter, &log)?;
        toolset.topaz = Some(t);
    } else if settings.uses_vs_mlrt() {
        let mlrt = toolset.mlrt.clone().context("vs-mlrt not installed")?;
        tools::mlrt::selftest(
            &runner,
            &toolset.vspipe,
            &vpy,
            backend,
            &mlrt,
            &toolset.mlrt_root,
            &log,
        )?;
    }

    let mut b = batch::prepare(
        path,
        options,
        out_dir,
        &runner,
        &gpu,
        &toolset.probe_tools(),
        &log,
    )?;
    if b.plans.is_empty() {
        println!("No video files found in '{}'.", b.input.display());
        return Ok(None);
    }

    let rt = tokio::runtime::Runtime::new()?;
    let control = Control::new();
    control_from_stdin(control.clone());
    // No sleep while the batch runs
    let _awake = upscale_core::platform::KeepAwake::start();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Event>();
    let results = rt.block_on(async {
        let printer = tokio::spawn(async move {
            while let Some(e) = rx.recv().await {
                if print_events {
                    println!("{}", e.to_json_line());
                }
            }
        });
        let ctrl_c = control.clone();
        tokio::spawn(async move {
            if tokio::signal::ctrl_c().await.is_ok() {
                eprintln!("Cancelling ...");
                ctrl_c.cancel();
            }
        });
        let app = AppSettings::load();
        let temp_dir = temp_dir.unwrap_or_else(|| default_temp_dir(out_dir));
        let store = upscale_core::tools::app_data_dir().join("crf.json");
        let status = |s: &str| log.info(s);
        upscale_core::target::settle(
            &mut b, &toolset, &vpy, &temp_dir, &store, &control, &log, &status,
        )
        .await;
        let mut env = RunEnv {
            batch: &b,
            tools: toolset,
            vpy,
            runner: &runner,
            installer: &installer,
            log: &log,
            events: tx,
            control,
            keep_ivf,
            temp_dir,
            restart: false,
            // The app's settings (Settings → Encoding), so both encode alike on this computer
            parallel_chunks: app.parallel_chunks,
            proteus_at_once: app.proteus_at_once,
        };
        let results = env.run_batch().await;
        drop(env);
        let _ = printer.await;
        results
    });
    Ok(Some((b, results)))
}

/// The one finished `.mkv` in an output folder.
fn finished_mkv(dir: &Path) -> Result<PathBuf> {
    std::fs::read_dir(dir)?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .find(|p| {
            p.extension().is_some_and(|e| e == "mkv")
                && !p.to_string_lossy().ends_with(".partial.mkv")
        })
        .with_context(|| format!("no finished file in {}", dir.display()))
}

/// A score from an ffmpeg comparison filter's log (`VMAF score: 99.1`, `SSIM ... All:0.99`).
fn ffmpeg_score(ffmpeg: &Path, a: &Path, b: &Path, filter: &str, pattern: &str) -> Option<String> {
    let args: Vec<std::ffi::OsString> = vec![
        "-hide_banner".into(),
        "-i".into(),
        a.into(),
        "-i".into(),
        b.into(),
        "-lavfi".into(),
        filter.into(),
        "-f".into(),
        "null".into(),
        "-".into(),
    ];
    let out = SystemRunner.output(ffmpeg, &args).ok()?;
    let re = regex::Regex::new(pattern).ok()?;
    re.captures_iter(&out.stderr)
        .last()
        .map(|c| c[1].to_string())
}

/// The tools for a trial, and why Topaz isn't among them.
fn trial_tools(tools_dir: Option<PathBuf>) -> Result<(ToolSet, Option<anyhow::Error>)> {
    let runner = SystemRunner;
    let log = FileLog::stderr_only();
    let gpu = pick_gpu(&list_gpus(&runner));
    let mut set = tools::set::ensure(
        &installer(&runner, &log, tools_dir_or_default(tools_dir)?, false),
        Needs {
            gpu: &gpu,
            mlrt: false,
            deband: false,
            handbrake: false,
        },
    )?;
    let settings = upscale_core::settings::Settings::default();
    let topaz = settings
        .topaz_dir()
        .context("no Topaz folder")
        .and_then(|d| Ok(tools::topaz::init_topaz(&runner, &d, &log)?))
        .and_then(|t| {
            tools::topaz::selftest(&runner, &t, &settings.topaz_filter, &log)?;
            Ok(t)
        });
    Ok(match topaz {
        Ok(t) => {
            set.topaz = Some(t);
            (set, None)
        }
        Err(e) => (set, Some(e)),
    })
}

fn testset_add(files: &[PathBuf], at: f64, seconds: f64, dir: &Path, ffmpeg: &Path) -> Result<()> {
    let runner = SystemRunner;
    let ffprobe = ffmpeg.with_file_name(tools::exe("ffprobe"));
    std::fs::create_dir_all(dir)?;
    for file in files {
        let src = upscale_core::probe::probe_source(&runner, &ffprobe, file)?;
        let start = (src.duration * at.clamp(0.0, 100.0) / 100.0)
            .min(src.duration - seconds)
            .max(0.0);
        let stem = file.file_stem().unwrap_or_default().to_string_lossy();
        let clip = dir.join(format!("{stem} @{start:.0}s.mkv"));
        // Copied, so the clip starts at the keyframe before
        let mut args: Vec<std::ffi::OsString> = ["-v", "error", "-y", "-ss"].map(Into::into).into();
        args.extend([format!("{start:.3}").into(), "-i".into(), file.into()]);
        args.extend(["-t".into(), format!("{seconds:.3}").into()]);
        args.extend(["-map", "0:v:0", "-c", "copy"].map(Into::into));
        args.push(clip.clone().into());
        let out = runner.output(ffmpeg, &args)?;
        if !out.success() {
            bail!("{}: {}", file.display(), out.stderr.trim());
        }
        println!("Added {}", clip.display());
    }
    Ok(())
}

/// The picture check's worst numbers in a run's logs: (samples, difference, pattern).
fn picture_numbers(logs: &Path) -> Option<(usize, f64, f64)> {
    let re = regex::Regex::new(r"difference ([\d.]+) of 255, pattern (\S+)").ok()?;
    let mut worst = (0, 0.0_f64, 1.0_f64);
    for e in std::fs::read_dir(logs).ok()?.flatten() {
        let text = std::fs::read(e.path()).unwrap_or_default();
        for c in re.captures_iter(&String::from_utf8_lossy(&text)) {
            worst.0 += 1;
            worst.1 = worst.1.max(c[1].parse().unwrap_or(0.0));
            worst.2 = worst.2.min(c[2].parse().unwrap_or(1.0));
        }
    }
    (worst.0 > 0).then_some(worst)
}

fn testset_run(filters: &[String], dir: &Path, tools_dir: Option<PathBuf>) -> Result<()> {
    let clips = upscale_core::files::list_videos(dir)
        .ok()
        .filter(|c| !c.is_empty())
        .with_context(|| {
            format!(
                "no clips in {} (add some with: upscale-cli testset add FILE)",
                dir.display()
            )
        })?;
    let (set, missing) = trial_tools(tools_dir.clone())?;
    if let Some(e) = missing {
        return Err(e);
    }
    let own = upscale_core::settings::DEFAULT_TOPAZ_FILTER.to_string();
    let filters: Vec<&String> = [&own].into_iter().chain(filters).collect();
    let rt = tokio::runtime::Runtime::new()?;
    let control = Control::new();
    let mut lines = Vec::new();
    let mut totals = vec![(0.0, 0.0); filters.len()];
    let mut scored = 0;
    for clip in &clips {
        let src = upscale_core::probe::probe_source(&SystemRunner, &set.ffprobe, &clip.path)?;
        lines.push(format!("{} ({}x{})", clip.stem(), src.width, src.height));
        // On this computer's own disk; only this folder is ever removed
        let out = tools::default_work_dir().join("testset-run");
        let _ = std::fs::remove_dir_all(&out);
        let work = Some(out.join("work"));
        execute(
            &clip.path,
            &Map::new(),
            &out,
            tools_dir.clone(),
            work,
            false,
            false,
        )?;
        lines.push(match picture_numbers(&out.join("logs")) {
            Some((n, diff, pattern)) => format!(
                "  picture check: difference up to {diff:.1}, pattern down to {pattern:.3} ({n} frames)"
            ),
            None => "  picture check: nothing measured (see the messages above)".into(),
        });
        let _ = std::fs::remove_dir_all(&out);
        let progressive = src
            .field_order
            .as_deref()
            .is_none_or(|f| f == "progressive");
        if src.height < 720 || !progressive {
            lines.push("  not scored: needs a progressive clip of 720p or more".into());
            continue;
        }
        scored += 1;
        for (i, f) in filters.iter().enumerate() {
            let s = rt.block_on(upscale_core::trials::rebuild_score(
                &set,
                &clip.path,
                (src.width, src.height),
                f,
                &control,
            ))?;
            totals[i].0 += s.vmaf;
            totals[i].1 += s.xpsnr;
            lines.push(format!(
                "  setting {i}: VMAF {:.2}, XPSNR {:.2} dB",
                s.vmaf, s.xpsnr
            ));
        }
    }
    for l in &lines {
        println!("{l}");
    }
    if scored > 0 {
        println!("Average of {scored} clip(s); higher is closer to the real picture:");
        for (i, (f, t)) in filters.iter().zip(&totals).enumerate() {
            let n = scored as f64;
            println!(
                "  setting {i}: VMAF {:.2}, XPSNR {:.2} dB  {f}",
                t.0 / n,
                t.1 / n
            );
        }
    }
    Ok(())
}

/// Times this computer and prints what it found.
fn speed(path: Option<&Path>, json: bool, tools_dir: Option<PathBuf>) -> Result<()> {
    let runner = SystemRunner;
    let log = FileLog::stderr_only();
    let settings = upscale_core::settings::Settings::default();
    let (set, missing) = trial_tools(tools_dir)?;
    if let Some(e) = missing {
        log.warn(&format!("Only AV1 is timed: {e}"));
    }
    let source = match path {
        Some(p) => {
            let src = upscale_core::probe::probe_source(&runner, &set.ffprobe, p)?;
            Some((p, src.duration / 2.0))
        }
        None => None,
    };
    let status = |s: &str| log.info(s);
    let rt = tokio::runtime::Runtime::new()?;
    let r = rt.block_on(upscale_core::trials::speed_test(
        &set,
        &settings,
        source,
        &Control::new(),
        &status,
    ))?;
    if json {
        println!("{}", serde_json::to_string_pretty(&r)?);
        return Ok(());
    }
    println!("1080p to 4K, frames per second:");
    if let Some(fps) = r.proteus {
        println!("  Proteus alone       {fps:.1}");
    }
    if let Some(fps) = r.proteus_two {
        println!("  Two Proteus at once {fps:.1}");
    }
    for s in &r.av1 {
        println!("  AV1 preset {} alone  {:.1}", s.preset, s.fps);
    }
    for s in &r.both {
        println!("  Both, preset {}      {:.1}", s.preset, s.fps);
    }
    if let Some(p) = r.suggested {
        println!("Suggested preset: {p}, Proteus at once: {}", r.at_once);
    }
    Ok(())
}

/// The same section encoded unchunked and chunked, compared on size, VMAF and SSIM.
fn ab(
    path: &Path,
    minutes: f64,
    out: Option<PathBuf>,
    set: &[String],
    tools_dir: Option<PathBuf>,
) -> Result<()> {
    let mut options = Map::new();
    for kv in set {
        let (k, v) = parse_option(kv).map_err(anyhow::Error::msg)?;
        options.insert(k, v);
    }
    let probe_log = FileLog::stderr_only();
    let runner = SystemRunner;
    let probe_tools = tools::set::ensure_probe(&installer(
        &runner,
        &probe_log,
        tools_dir_or_default(tools_dir.clone())?,
        false,
    ))?;
    let src = upscale_core::probe::probe_source(&SystemRunner, &probe_tools.ffprobe, path)?;
    if minutes > 0.0 {
        let frames = (minutes * 60.0 * src.frame_rate).round() as u64;
        options.insert("Frames".into(), frames.into());
        options.insert("Start".into(), (-1).into());
    }
    let base = match out {
        Some(o) => std::path::absolute(o)?,
        None => std::path::absolute(AppSettings::load().output_dir)?,
    };
    let root = base.join(format!("ab-{}", timestamp()));
    let mut outputs = Vec::new();
    for (label, chunked) in [("unchunked", false), ("chunked", true)] {
        eprintln!("=== A/B: {label} ===");
        let mut o = options.clone();
        o.insert("ResumableEncoding".into(), chunked.into());
        let dir = root.join(label);
        execute(path, &o, &dir, tools_dir.clone(), None, false, false)?
            .context("nothing to encode")?;
        outputs.push(finished_mkv(&dir)?);
    }
    let size = |p: &Path| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    let (a, b) = (&outputs[0], &outputs[1]);
    // The BtbN build carries libvmaf; fall back to the system FFmpeg
    let tools_dir = std::path::absolute(tools_dir.unwrap_or_else(default_tools_dir))?;
    let ffmpegs: Vec<PathBuf> = upscale_core::tools::find_file(
        &tools_dir.join("ffmpeg"),
        &upscale_core::tools::exe("ffmpeg"),
    )
    .into_iter()
    .chain([probe_tools.ffmpeg.clone()])
    .collect();
    eprintln!("=== A/B: comparing ===");
    let vmaf = ffmpegs.iter().find_map(|f| {
        ffmpeg_score(
            f,
            b,
            a,
            "[0:v][1:v]libvmaf=n_subsample=4:n_threads=16",
            r"VMAF score: ([\d.]+)",
        )
    });
    let ssim = ffmpegs
        .iter()
        .find_map(|f| ffmpeg_score(f, b, a, "[0:v][1:v]ssim", r"All:([\d.]+)"));
    let (sa, sb) = (size(a), size(b));
    let lines = [
        format!(
            "A/B for {} ({})",
            path.display(),
            if minutes > 0.0 {
                format!("{minutes} min from the middle")
            } else {
                "whole file".into()
            }
        ),
        format!("  Unchunked: {} bytes  {}", sa, a.display()),
        format!("  Chunked:   {} bytes  {}", sb, b.display()),
        format!(
            "  Size:      chunked is {:+.2}% vs unchunked",
            (sb as f64 / sa.max(1) as f64 - 1.0) * 100.0
        ),
        format!(
            "  VMAF:      {} (chunked vs unchunked; 100 = identical)",
            vmaf.as_deref().unwrap_or("unavailable (no libvmaf)")
        ),
        format!("  SSIM:      {}", ssim.as_deref().unwrap_or("unavailable")),
    ];
    std::fs::write(root.join("ab-report.txt"), lines.join("\r\n") + "\r\n")?;
    for l in &lines {
        println!("{l}");
    }
    Ok(())
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    SYSTEM_TOOLS.store(
        cli.system_tools || !tools::PRIVATE_TOOLS,
        std::sync::atomic::Ordering::Relaxed,
    );
    let result = match &cli.command {
        Command::Tools {
            update,
            tools_dir,
            no_selftest,
            no_mlrt,
            install_makemkv,
            set,
        } => tools(
            *update,
            tools_dir.clone(),
            *no_selftest,
            *no_mlrt,
            *install_makemkv,
            set,
        ),
        Command::Plan { job, json } => plan(job, *json),
        Command::Ab {
            path,
            minutes,
            out,
            set,
            tools_dir,
        } => ab(path, *minutes, out.clone(), set, tools_dir.clone()),
        Command::Speed {
            path,
            json,
            tools_dir,
        } => speed(path.as_deref(), *json, tools_dir.clone()),
        Command::Testset { action } => match action {
            TestsetAction::Add {
                files,
                at,
                seconds,
                set,
            } => set.dir().and_then(|dir| {
                let log = FileLog::stderr_only();
                let tools = tools_dir_or_default(set.tools_dir.clone())?;
                let tools =
                    tools::set::ensure_probe(&installer(&SystemRunner, &log, tools, false))?;
                testset_add(files, *at, *seconds, &dir, &tools.ffmpeg)
            }),
            TestsetAction::Run { filters, set } => set
                .dir()
                .and_then(|dir| testset_run(filters, &dir, set.tools_dir.clone())),
        },
        Command::Run {
            job,
            test_clip,
            temp,
            keep_ivf,
        } => run(job, *test_clip, *keep_ivf, temp.clone()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}
