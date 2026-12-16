//! Planning a batch: settings, tools, GPU and model, then a plan for every file (script lines
//! 1206–1291). Shared by `upscale-cli plan`, `run` and the app.

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Map, Value};

use crate::analyze::{MediaAnalyzer, resolve_analysis};
use crate::files::{VideoFile, list_videos};
use crate::gpu::GpuChoice;
use crate::log::Log;
use crate::pick;
use crate::plan::{FilePlan, Route, plan_file};
use crate::probe::{probe_audio, probe_source, probe_tracks};
use crate::process::Runner;
use crate::settings::{self, Analysis, Backend, Model, Resolved};
use crate::tools::vapoursynth::{DEBAND_PLUGINS, test_vapoursynth};
use crate::tools::{ProbeTools, find_scripts_dir};
use crate::tracks::plan_tracks_with;
use crate::{Error, Result};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Batch {
    pub input: PathBuf,
    pub out_dir: PathBuf,
    pub resolved: Resolved,
    pub model: Model,
    pub onnx: Option<PathBuf>,
    /// `Real-CUGAN`, the ONNX file name, or `Topaz prob-4`.
    pub model_label: String,
    pub backend: Backend,
    pub gpu: GpuChoice,
    /// The f3kdb deband plugin is installed (checked only when Deband is on).
    pub deband_available: bool,
    pub plans: Vec<FilePlan>,
}

/// Model, ONNX file and label. `search_dir` is where a lone `.onnx` file is picked up.
fn resolve_model(
    r: &Resolved,
    search_dir: &Path,
    log: &dyn Log,
) -> Result<(Model, Option<PathBuf>, String)> {
    let s = &r.settings;
    if !s.upscales() {
        return Ok((Model::Cugan, None, "no upscale".into()));
    }
    if s.use_topaz() {
        let first = s.topaz_filter.split(':').next().unwrap_or("");
        let model = first.strip_prefix("model=").unwrap_or(first);
        return Ok((
            s.model.unwrap_or(Model::Cugan),
            s.onnx.clone(),
            format!("Topaz {model}"),
        ));
    }
    let mut onnx = s.onnx.clone();
    let model = match s.model {
        Some(m) => m,
        None if onnx.is_some() => Model::Onnx,
        None => {
            let mut found: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(search_dir)
                .map(|rd| {
                    rd.filter_map(|e| e.ok())
                        .map(|e| e.path())
                        .filter(|p| {
                            p.is_file()
                                && p.extension()
                                    .is_some_and(|e| e.eq_ignore_ascii_case("onnx"))
                        })
                        .filter_map(|p| Some((p.metadata().ok()?.modified().ok()?, p)))
                        .collect()
                })
                .unwrap_or_default();
            found.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
            match found.first() {
                Some((_, newest)) => {
                    if found.len() > 1 {
                        log.warn(&format!(
                            "Several .onnx models in {}; using newest: {}",
                            search_dir.display(),
                            newest.file_name().unwrap_or_default().to_string_lossy()
                        ));
                    }
                    onnx = Some(newest.clone());
                    Model::Onnx
                }
                None => Model::Cugan,
            }
        }
    };
    if model == Model::Onnx {
        let path = onnx.as_deref().filter(|p| p.is_file()).ok_or_else(|| {
            Error::Settings(format!(
                "ONNX model not found: {}",
                onnx.as_deref().unwrap_or(Path::new("")).display()
            ))
        })?;
        let path = std::path::absolute(path)?;
        let label = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        return Ok((model, Some(path), with_blend(label, s.blend)));
    }
    let label = match model {
        Model::Esrgan => "Real-ESRGAN AnimeVideo v3",
        _ => "Real-CUGAN",
    };
    Ok((model, onnx, with_blend(label.into(), s.blend)))
}

/// `Real-ESRGAN AnimeVideo v3 + 30% waifu2x` when Blend is on.
fn with_blend(label: String, blend: f64) -> String {
    if blend > 0.0 {
        format!("{label} + {}% waifu2x", (blend * 100.0).round())
    } else {
        label
    }
}

/// Files probed at the same time (three short tool runs each).
const PROBE_AT_ONCE: usize = 4;

/// What planning reads from one file. The track probes are only looked at (and their errors
/// only matter) for files that aren't skipped.
struct Probed {
    src: Result<crate::probe::SourceInfo>,
    tracks: Result<Vec<crate::probe::MkvTrack>>,
    audio: Result<Vec<crate::probe::AudioStream>>,
}

/// ffprobe and mkvmerge on one file, side by side.
fn probe_file(runner: &dyn Runner, tools: &ProbeTools, path: &Path) -> Probed {
    let lost = || Error::Tool("reading the file was interrupted".into());
    std::thread::scope(|scope| {
        let tracks = scope.spawn(|| probe_tracks(runner, &tools.mkvmerge, path));
        let audio = scope.spawn(|| probe_audio(runner, &tools.ffprobe, path));
        let src = probe_source(runner, &tools.ffprobe, path);
        Probed {
            src,
            tracks: tracks.join().unwrap_or_else(|_| Err(lost())),
            audio: audio.join().unwrap_or_else(|_| Err(lost())),
        }
    })
}

/// [`probe_file`] for every file, a few files at a time, in the files' order. A season on a
/// network share spends most of its "Analysing" time waiting on these.
fn probe_files(runner: &dyn Runner, tools: &ProbeTools, videos: &[VideoFile]) -> Vec<Probed> {
    let mut probed = Vec::with_capacity(videos.len());
    for group in videos.chunks(PROBE_AT_ONCE) {
        std::thread::scope(|scope| {
            let running: Vec<_> = group
                .iter()
                .map(|f| scope.spawn(|| probe_file(runner, tools, &f.path)))
                .collect();
            for (handle, file) in running.into_iter().zip(group) {
                // A probe thread that died is run again here, where its error can be reported
                probed.push(
                    handle
                        .join()
                        .unwrap_or_else(|_| probe_file(runner, tools, &file.path)),
                );
            }
        });
    }
    probed
}

/// Reads settings and every file of `input` (a file or a folder), and plans each one.
/// `clean_sd` is as for [`with_pick`].
#[allow(clippy::too_many_arguments)]
pub fn prepare(
    input: &Path,
    options: &Map<String, Value>,
    clean_sd: settings::CleanSdUpscaler,
    out_dir: &Path,
    runner: &dyn Runner,
    gpu: &GpuChoice,
    tools: &ProbeTools,
    log: &dyn Log,
) -> Result<Batch> {
    let input = std::path::absolute(input)?;
    let videos = list_videos(&input)?;
    prepare_files(
        &input, videos, options, clean_sd, out_dir, runner, gpu, tools, log,
    )
}

/// Job options merged with the `upscale-settings.json` files for `input` and its parents, with
/// this machine's memory limits ([`settings::limit_memory`]).
pub fn resolve_settings(input: &Path, options: &Map<String, Value>) -> Result<Resolved> {
    let dir = settings::settings_dir(&std::path::absolute(input)?);
    let mut r = settings::resolve(options, &settings::find_settings_files(&dir))?;
    settings::limit_memory(
        &mut r,
        cfg!(target_os = "macos"),
        crate::platform::total_memory(),
    );
    Ok(r)
}

/// Whether each episode can be planned on its own, so the queue can start the first one while
/// the rest are still being analysed. Only automatic analysis on the vs-mlrt route has a season
/// consensus (native resolution, denoise); the Topaz route and encodes without an upscale
/// skip that analysis altogether.
pub fn plans_independently(r: &Resolved) -> bool {
    let s = &r.settings;
    s.use_topaz() || !s.upscales() || s.analysis != Analysis::Auto
}

/// `AutoPick`: when the settings want an upscaler picked for this show and `options` don't hold
/// one yet, looks at a couple of `videos` ([`pick::sample_indices`]) and returns `options` with
/// `Picked` and `PickNote` added. Otherwise `options` as they are. `clean_sd` is the app's
/// choice for clean SD shows (Settings), used unless the options or a settings file set
/// `CleanSdUpscaler`.
#[allow(clippy::too_many_arguments)]
pub fn with_pick(
    input: &Path,
    videos: &[VideoFile],
    options: &Map<String, Value>,
    clean_sd: settings::CleanSdUpscaler,
    runner: &dyn Runner,
    tools: &ProbeTools,
    log: &dyn Log,
) -> Result<Map<String, Value>> {
    let r = resolve_settings(input, options)?;
    if !r.settings.needs_pick() {
        return Ok(options.clone());
    }
    let files: Vec<&Path> = pick::sample_indices(videos.len())
        .into_iter()
        .map(|i| videos[i].path.as_path())
        .collect();
    let samples: Vec<_> = files
        .iter()
        .filter_map(|f| probe_source(runner, &tools.ffprobe, f).ok())
        .collect();
    // vs-mlrt (Real-ESRGAN) has Windows builds only
    let clean = if r.is_explicit("CleanSdUpscaler") {
        r.settings.clean_sd_upscaler
    } else {
        clean_sd
    };
    let (mut picked, mut why) = pick::pick(&samples, clean, cfg!(windows));
    // A clean-looking SD show can still be a tape master: a look at its colour picture
    if picked != settings::Pick::Iris && pick::is_sd(&samples) {
        let tape: Vec<pick::Tape> = files
            .iter()
            .filter_map(|f| tape_measure(runner, tools, f, log))
            .collect();
        if let Some(reason) = pick::tape_reason(&tape) {
            (picked, why) = (settings::Pick::Iris, reason);
        }
    }
    log.info(&format!(
        "AutoPick: {} from {} file(s): {why}",
        picked.as_str(),
        samples.len()
    ));
    let mut o = options.clone();
    o.insert("Picked".into(), picked.as_str().into());
    o.insert("PickNote".into(), why.into());
    Ok(o)
}

/// `analyze.py --tape` on one file: `None` (with a warning) when it can't run.
fn tape_measure(
    runner: &dyn Runner,
    tools: &ProbeTools,
    file: &Path,
    log: &dyn Log,
) -> Option<pick::Tape> {
    let script = find_scripts_dir().map(|d| d.join("analyze.py"))?;
    let python = tools.python.as_ref()?;
    let args: Vec<std::ffi::OsString> =
        vec![script.into(), "--src".into(), file.into(), "--tape".into()];
    let out = runner.output(python, &args).ok();
    let tape = out.as_ref().and_then(|o| {
        let line = o.stdout.lines().rfind(|l| !l.trim().is_empty())?;
        let v: Value = serde_json::from_str(line).ok()?;
        let t = v.get("tape")?;
        Some(pick::Tape {
            chroma: t.get("chroma")?.as_f64()?,
            tape: t.get("tape")?.as_bool()?,
        })
    });
    if tape.is_none() {
        log.warn(&format!(
            "AutoPick: couldn't check {} for a tape master; judged by its bitrate",
            file.display()
        ));
    }
    tape
}

/// Plans `videos` together (season consensus spans them). `input` is the folder or file the
/// settings files are looked up from. `tools` come from `tools::set::ensure_probe`.
/// `clean_sd` is as for [`with_pick`].
#[allow(clippy::too_many_arguments)]
pub fn prepare_files(
    input: &Path,
    videos: Vec<VideoFile>,
    options: &Map<String, Value>,
    clean_sd: settings::CleanSdUpscaler,
    out_dir: &Path,
    runner: &dyn Runner,
    gpu: &GpuChoice,
    tools: &ProbeTools,
    log: &dyn Log,
) -> Result<Batch> {
    let input = std::path::absolute(input)?;
    let dir = settings::settings_dir(&input);
    let options = &with_pick(&input, &videos, options, clean_sd, runner, tools, log)?;
    let resolved = resolve_settings(&input, options)?;
    for w in &resolved.warnings {
        log.warn(w);
    }
    for n in &resolved.notes {
        log.info(n);
    }

    let backend = resolved
        .settings
        .backend
        .unwrap_or_else(|| gpu.default_backend());
    let (model, onnx, model_label) = resolve_model(&resolved, &dir, log)?;

    let s = &resolved.settings;
    if !resolved.applied.is_empty() {
        let files: Vec<String> = resolved
            .files
            .iter()
            .map(|f| f.display().to_string())
            .collect();
        let shown: Vec<String> = resolved
            .applied
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        log.info(&format!(
            "Folder settings ({}): {}",
            files.join(", "),
            shown.join(", ")
        ));
    }
    log.info(&format!(
        "Content: {} | default audio: {} | default subtitles: {}",
        s.content, s.default_audio_language, s.default_subtitle_language
    ));
    if s.tracks_only {
        log.info("Tracks only: audio and subtitles are redone, the video is copied as it is");
    } else if !s.upscales() {
        let tune = if s.tune.is_empty() {
            String::new()
        } else {
            format!(", HandBrake tune {}", s.tune)
        };
        log.info(&format!(
            "Upscaler: none (encode only) | CRF {}, preset {}{tune}",
            s.crf, s.preset
        ));
    } else if s.use_topaz() {
        log.info(&format!(
            "Upscaler: Topaz Video AI | {} | CRF {}, preset {}",
            s.topaz_filter, s.crf, s.preset
        ));
    } else {
        log.info(&format!(
            "Model: {model_label} | backend: {} | CRF {}, preset {}",
            backend.as_str(),
            s.crf,
            s.preset
        ));
    }
    if !s.tracks_only {
        log.info(&format!("SVT params: {}", s.svt_params));
    }
    log.info(&format!(
        "Found {} file(s); output -> {}",
        videos.len(),
        out_dir.display()
    ));
    log.info("Reading files ...");

    let python = tools.python.clone();
    // The plan shows ", deband" only when the plugin is there
    let deband_available = s.deband
        && DEBAND_PLUGINS
            .iter()
            .any(|p| test_vapoursynth(runner, tools.vspipe.as_deref(), &[p]));
    let analyzer = MediaAnalyzer {
        runner,
        ffmpeg: tools.ffmpeg.clone(),
        python,
        analyze_py: find_scripts_dir().map(|d| d.join("analyze.py")),
        cache_dir: out_dir.join("logs").join("analysis"),
    };
    let probed = probe_files(runner, tools, &videos);
    let mut plans = Vec::with_capacity(videos.len());
    for (file, probe) in videos.into_iter().zip(probed) {
        let mut p = plan_file(&resolved, model, file, probe.src?, &analyzer);
        if p.route != Route::Skip {
            let mut tp = plan_tracks_with(
                &probe.tracks?,
                &probe.audio?,
                &s.keep_languages,
                s.rebuild_dd_plus,
            );
            if s.drop_lossless {
                tp.drop_lossless();
            }
            if s.keep_audio_titles {
                tp.keep_audio_titles();
            }
            p.tracks = Some(tp);
        }
        plans.push(p);
    }
    resolve_analysis(&mut plans, s.analysis, &analyzer, log);

    Ok(Batch {
        input,
        out_dir: out_dir.to_path_buf(),
        model,
        onnx,
        model_label,
        backend,
        gpu: gpu.clone(),
        deband_available,
        plans,
        resolved,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn resolved(opts: Value) -> Resolved {
        settings::resolve(opts.as_object().unwrap(), &[]).unwrap()
    }

    #[test]
    fn only_vs_mlrt_auto_analysis_needs_the_whole_season() {
        assert!(plans_independently(&resolved(json!({}))), "Anime (Topaz)");
        assert!(plans_independently(&resolved(json!({ "Content": "cg" }))));
        assert!(!plans_independently(&resolved(
            json!({ "Content": "anime" })
        )));
        assert!(plans_independently(&resolved(
            json!({ "Content": "anime", "Analysis": "episode" })
        )));
        assert!(plans_independently(&resolved(
            json!({ "Content": "anime", "Upscaler": "topaz" })
        )));
        assert!(plans_independently(&resolved(
            json!({ "Content": "anime-av1" })
        )));
        assert!(plans_independently(&resolved(json!({ "Content": "live" }))));
    }
}
