//! Settings and their precedence (script lines 29–147): job options > nearest
//! `upscale-settings.json` > farther settings files > content (CG) defaults > built-in.
//! Anything set explicitly is never overridden by analysis (see [`Resolved::is_explicit`]).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Map, Value};

use crate::{Error, ProfileId, Result};

pub const SETTINGS_FILE: &str = "upscale-settings.json";

pub const DEFAULT_TOPAZ_FILTER: &str = "model=prob-4:scale=0:preblur=0.25:noise=0.75:details=0.75:halo=0.15:blur=0.5:compression=0.5:estimate=8:blend=0.75:device=0:vram=1:instances=1";
/// Topaz Iris (`TopazModel` = `iris`) with its settings estimated from the picture: cleaner than
/// Proteus on noisy, tape-sourced and low-bitrate SD, and keeps line colour.
pub const IRIS_TOPAZ_FILTER: &str = "model=iris-3:scale=0:preblur=0:noise=0:details=0:halo=0:blur=0:compression=0:estimate=8:device=0:vram=1:instances=1";
/// Sources this tall or shorter go to [`SMALL_SOURCE_HEIGHT`] unless `Height` is set: from SD
/// and 720p, 4K looks the same as 1080p on a 4K TV and is over twice the size.
pub const SMALL_SOURCE_MAX: u32 = 720;
pub const SMALL_SOURCE_HEIGHT: u32 = 1080;
/// The waifu2x share `AutoPick` uses with Real-ESRGAN (the Add sheet's "Real-ESRGAN + waifu2x").
pub const SD_BLEND: f64 = 0.3;
pub const DEFAULT_SVT_PARAMS: &str = "enable-qm=1:qm-min=0:chroma-qm-min=4:enable-variance-boost=1:variance-boost-strength=3:adaptive-film-grain=1:film-grain=2";
/// The live-action settings, used with CRF 14 and the SSIM tune.
pub const LIVE_SVT_PARAMS: &str = "enable-qm=1:qm-min=2:chroma-qm-min=8:qp-scale-compress-strength=1:variance-boost-strength=2:adaptive-film-grain=1:film-grain=4";
/// HandBrakeCLI's SVT-AV1 tunes (`--encoder-tune-list svt_av1_10bit`, HandBrake 1.11.2).
const TUNES: &[&str] = &["", "vq", "psnr", "ssim", "iq", "ms-ssim", "fastdecode"];

/// Keys allowed in `upscale-settings.json` (`$allowedSettings`).
pub const FILE_KEYS: &[&str] = &[
    "Content",
    "Upscaler",
    "TopazFilter",
    "TopazModel",
    "TopazPath",
    "Model",
    "Onnx",
    "Noise",
    "Matrix",
    "Analysis",
    "Crop",
    "Screenshots",
    "Ivtc",
    "NativeHeight",
    "NativeKernel",
    "NativeB",
    "NativeC",
    "NativeTaps",
    "Temporal",
    "TemporalStrength",
    "Deband",
    "Crf",
    "Preset",
    "SvtParams",
    "Tune",
    "KeepLanguages",
    "DefaultAudioLanguage",
    "DefaultSubtitleLanguage",
    "ResumableEncoding",
    "DeleteSource",
    "ReplaceSource",
    "Vmaf",
    "TracksOnly",
    "DropLossless",
    "RebuildDdPlus",
    "Height",
    "Blend",
    "KeepAudioTitles",
    "AutoPick",
    "CleanSdUpscaler",
];

/// Keys only a job option can set (script parameters that a settings file can't).
/// `Picked` and `PickNote` are `AutoPick`'s result for a show, kept with its jobs so every
/// episode (and a later replan) uses the same upscaler.
pub const OPTION_ONLY_KEYS: &[&str] = &[
    "Start",
    "Frames",
    "Backend",
    "OutputDir",
    "SourceIsRip",
    "Picked",
    "PickNote",
];

macro_rules! choice {
    ($(#[$m:meta])* $name:ident { $($variant:ident = $text:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
        #[serde(rename_all = "lowercase")]
        pub enum $name { $($variant),+ }

        impl $name {
            pub fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $text),+ }
            }
            /// Case-insensitive, like PowerShell's `ValidateSet`.
            fn parse(s: &str) -> Option<Self> {
                let s = s.trim().to_ascii_lowercase();
                match s.as_str() { $($text => Some(Self::$variant),)+ _ => None }
            }
            fn allowed() -> &'static str {
                concat!($($text, " "),+)
            }
        }
    };
}

choice!(Upscaler { Auto = "auto", Vs = "vs", Topaz = "topaz", None = "none" });
choice!(
    /// `AutoPick`'s choice for a show (see `pick.rs`).
    Pick { Esrgan = "esrgan", Proteus = "proteus", Iris = "iris", Profile = "profile" }
);
choice!(
    /// What `AutoPick` gives clean SD (a DVD or a good encode of one): Real-ESRGAN + waifu2x
    /// (the study's pick, most faithful) or Topaz Proteus (cleaner, softer). Low-quality, tape
    /// and above-SD shows are picked for as before.
    CleanSdUpscaler { Esrgan = "esrgan", Proteus = "proteus" }
);
choice!(TopazModel { Proteus = "proteus", Iris = "iris" });
choice!(Model { Cugan = "cugan", Onnx = "onnx", Esrgan = "esrgan" });
choice!(Backend { Trt = "trt", Cuda = "cuda", Dml = "dml", Ncnn = "ncnn" });
choice!(Analysis { Auto = "auto", Episode = "episode", Off = "off" });
choice!(CropMode { Auto = "auto", Off = "off" });
choice!(IvtcSetting { Auto = "auto", On = "on", Off = "off" });

const NATIVE_KERNELS: &[&str] = &["bilinear", "bicubic", "lanczos", "spline36"];
const MATRICES: &[&str] = &["", "709", "170m", "470bg"];
const NOISE_LEVELS: &[i64] = &[-1, 0, 3];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub content: ProfileId,
    pub upscaler: Upscaler,
    pub topaz_filter: String,
    /// Picks the Topaz filter preset when `TopazFilter` isn't set.
    pub topaz_model: TopazModel,
    /// Anime (Topaz) only: pick the upscaler per show from its files (see `pick.rs`). On by
    /// default; off when the upscaler, Topaz model or filter, or vs-mlrt model is set.
    pub auto_pick: bool,
    /// `AutoPick`'s result for this show, once its files have been looked at.
    pub picked: Option<Pick>,
    pub pick_note: String,
    /// `AutoPick`'s upscaler for clean SD shows.
    pub clean_sd_upscaler: CleanSdUpscaler,
    pub topaz_path: Option<PathBuf>,
    /// `None` until resolved: ONNX if a model file is given or found, else Real-CUGAN.
    pub model: Option<Model>,
    pub onnx: Option<PathBuf>,
    /// `None` until resolved from the GPU: `trt` on NVIDIA, `ncnn` otherwise.
    pub backend: Option<Backend>,
    pub noise: i32,
    /// Source matrix; empty = detect.
    pub matrix: String,
    pub height: u32,
    /// `Height` wasn't set: sources of [`SMALL_SOURCE_MAX`] and below go to
    /// [`SMALL_SOURCE_HEIGHT`] instead (see [`Settings::target_height`]).
    pub height_auto: bool,
    /// 0-1: how much of a gentle waifu2x CUNet upscale is mixed into the model's output
    /// (vs-mlrt route). Keeps grain and painted texture on grainy SD sources.
    pub blend: f64,
    pub analysis: Analysis,
    pub crop: CropMode,
    pub ivtc: IvtcSetting,
    pub native_height: u32,
    pub native_kernel: String,
    pub native_b: f64,
    pub native_c: f64,
    pub native_taps: u32,
    pub temporal: bool,
    pub temporal_strength: i32,
    pub deband: bool,
    pub crf: u32,
    pub preset: i32,
    pub svt_params: String,
    /// HandBrake's `--encoder-tune` (HandBrake route only); empty = HandBrake's default.
    pub tune: String,
    pub keep_languages: Vec<String>,
    /// `auto` = English when its track has more channels than the Japanese one, else Japanese.
    pub default_audio_language: String,
    /// `none` = no subtitle track on by default. `auto` = the full English subtitles for
    /// Japanese audio, English Signs and Songs for English audio (tracks::default_tracks).
    pub default_subtitle_language: String,
    /// Test clips: first frame, `-1` = middle of the episode.
    pub start: i64,
    /// Test clips: number of frames, `0` = whole episode.
    pub frames: u64,
    pub screenshots: u32,
    /// Chunked encoding that survives a closed app. On by default since the A/B
    /// on 2026-10-28; encodes too short for two chunks are never chunked.
    pub resumable_encoding: bool,
    /// Move the source to the Recycle Bin (Trash) once its finished file is checked. Off by
    /// default; test clips never delete.
    pub delete_source: bool,
    /// Measure VMAF after an encode-only job (the encode against its source).
    pub vmaf: bool,
    /// Tracks only: the audio and subtitles get the usual treatment (languages kept, DD+
    /// companions, names, defaults and order) and the video is copied as it is, not encoded.
    pub tracks_only: bool,
    /// Drop the DTS, FLAC and PCM audio once a DD+ track stands in for it (TrueHD stays).
    pub drop_lossless: bool,
    /// Audio track names keep the source title after `Language - Format Channels`, minus the
    /// format and channel words it repeats, so several dubs in one language stay apart.
    pub keep_audio_titles: bool,
    /// A DD+ track already in the file (one an older version made) is made again from the
    /// lossless track in its language, when there is one, and the old one is dropped. DD+
    /// with Atmos is never replaced.
    pub rebuild_dd_plus: bool,
    /// DeleteSource, and the finished file takes the source's place (its folder, `<stem>.mkv`).
    pub replace_source: bool,
    /// Where the finished file goes instead of the output folder (a ripped title's library
    /// folder). Logs and comparison images stay in the output folder.
    pub output_dir: Option<PathBuf>,
    /// The source is a raw rip in the work folder: DeleteSource removes it for good instead of
    /// moving it to the Trash, where 4-30 GB would wait to be emptied.
    pub source_is_rip: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            content: ProfileId::AnimeTopaz,
            upscaler: Upscaler::Auto,
            topaz_filter: DEFAULT_TOPAZ_FILTER.into(),
            topaz_model: TopazModel::Proteus,
            auto_pick: true,
            picked: None,
            pick_note: String::new(),
            clean_sd_upscaler: CleanSdUpscaler::Esrgan,
            topaz_path: None,
            model: None,
            onnx: None,
            backend: None,
            noise: -1,
            matrix: String::new(),
            height: 2160,
            height_auto: true,
            blend: 0.0,
            analysis: Analysis::Auto,
            crop: CropMode::Auto,
            ivtc: IvtcSetting::Auto,
            native_height: 0,
            native_kernel: "bicubic".into(),
            native_b: 0.0,
            native_c: 0.5,
            native_taps: 3,
            temporal: false,
            temporal_strength: 0,
            deband: false,
            crf: 16,
            preset: 5,
            svt_params: DEFAULT_SVT_PARAMS.into(),
            tune: String::new(),
            keep_languages: vec!["eng".into(), "jpn".into(), "und".into()],
            default_audio_language: crate::tracks::AUTO.into(),
            default_subtitle_language: crate::tracks::AUTO.into(),
            start: 0,
            frames: 0,
            screenshots: 4,
            resumable_encoding: true,
            delete_source: false,
            vmaf: false,
            tracks_only: false,
            drop_lossless: false,
            keep_audio_titles: false,
            rebuild_dd_plus: false,
            replace_source: false,
            output_dir: None,
            source_is_rip: false,
        }
    }
}

impl Settings {
    /// `AutoPick` is on and the show's files haven't been looked at yet.
    pub fn needs_pick(&self) -> bool {
        self.auto_pick && self.picked.is_none()
    }

    /// Sources below the target height are upscaled, except with Anime AV1 and live action
    /// (unless `Upscaler` names an upscaler) or when `Upscaler` is `none`.
    pub fn upscales(&self) -> bool {
        if self.tracks_only {
            return false;
        }
        match self.upscaler {
            Upscaler::None => false,
            Upscaler::Auto => !matches!(self.content, ProfileId::AnimeAv1 | ProfileId::Live),
            Upscaler::Vs | Upscaler::Topaz => true,
        }
    }

    /// The upscaled height for a source this tall: `Height`, or 1080p for SD and 720p sources
    /// when `Height` isn't set.
    pub fn target_height(&self, src_height: u32) -> u32 {
        if self.height_auto && src_height <= SMALL_SOURCE_MAX {
            self.height.min(SMALL_SOURCE_HEIGHT)
        } else {
            self.height
        }
    }

    /// Topaz upscales CG and Anime (Topaz) by default, or whenever `Upscaler` is `topaz`.
    pub fn use_topaz(&self) -> bool {
        !self.tracks_only
            && (self.upscaler == Upscaler::Topaz
                || (self.upscaler == Upscaler::Auto
                    && matches!(self.content, ProfileId::Cg | ProfileId::AnimeTopaz)))
    }

    /// Upscales with vs-mlrt: the only route that needs vs-mlrt installed and self-tested.
    pub fn uses_vs_mlrt(&self) -> bool {
        self.upscales() && !self.use_topaz()
    }

    /// Live action without an upscaler goes through HandBrake at every source size.
    pub fn handbrake_always(&self) -> bool {
        self.content == ProfileId::Live && !self.upscales()
    }

    /// The Topaz folder holding its ffmpeg: the setting, else the platform default
    /// (`%ProgramFiles%\Topaz Labs LLC\Topaz Video AI` on Windows).
    pub fn topaz_dir(&self) -> Option<PathBuf> {
        self.topaz_path
            .clone()
            .or_else(crate::tools::topaz::default_dir)
    }

    /// Applies one setting. `base` resolves a relative `Onnx` path. Errors are messages
    /// about the value, like PowerShell's parameter validation.
    fn set(
        &mut self,
        key: &str,
        v: &Value,
        base: Option<&Path>,
    ) -> std::result::Result<(), String> {
        fn choice<T>(
            v: &Value,
            parse: fn(&str) -> Option<T>,
            allowed: &str,
        ) -> std::result::Result<T, String> {
            let s = as_string(v)?;
            parse(&s).ok_or_else(|| format!("'{s}' is not one of: {}", allowed.trim()))
        }
        match key {
            "Content" => {
                let s = as_string(v)?;
                self.content = s.parse().map_err(|_| {
                    format!("'{s}' is not one of: anime-topaz anime anime-av1 cg live")
                })?;
            }
            "Upscaler" => self.upscaler = choice(v, Upscaler::parse, Upscaler::allowed())?,
            "TopazFilter" => self.topaz_filter = as_string(v)?,
            "TopazModel" => self.topaz_model = choice(v, TopazModel::parse, TopazModel::allowed())?,
            "AutoPick" => self.auto_pick = as_bool(v)?,
            "Picked" => self.picked = Some(choice(v, Pick::parse, Pick::allowed())?),
            "PickNote" => self.pick_note = as_string(v)?,
            "CleanSdUpscaler" => {
                self.clean_sd_upscaler =
                    choice(v, CleanSdUpscaler::parse, CleanSdUpscaler::allowed())?
            }
            "TopazPath" => self.topaz_path = Some(PathBuf::from(as_string(v)?)),
            "Model" => self.model = Some(choice(v, Model::parse, Model::allowed())?),
            "Onnx" => {
                let p = PathBuf::from(as_string(v)?);
                self.onnx = Some(match base {
                    Some(dir) if p.is_relative() && !p.as_os_str().is_empty() => dir.join(p),
                    _ => p,
                });
            }
            "Backend" => self.backend = Some(choice(v, Backend::parse, Backend::allowed())?),
            "Noise" => {
                let n = as_int(v)?;
                if !NOISE_LEVELS.contains(&n) {
                    return Err(format!("{n} is not one of: -1 0 3"));
                }
                self.noise = n as i32;
            }
            "Matrix" => {
                let s = as_string(v)?.trim().to_lowercase();
                if !MATRICES.contains(&s.as_str()) {
                    return Err(format!("'{s}' is not one of: (empty) 709 170m 470bg"));
                }
                self.matrix = s;
            }
            "Height" => {
                self.height = as_uint(v)?;
                self.height_auto = false;
            }
            "Blend" => {
                let b = as_f64(v)?;
                if !(0.0..=1.0).contains(&b) {
                    return Err(format!("{b} is not between 0 and 1"));
                }
                self.blend = b;
            }
            "Analysis" => self.analysis = choice(v, Analysis::parse, Analysis::allowed())?,
            "Crop" => self.crop = choice(v, CropMode::parse, CropMode::allowed())?,
            "Ivtc" => self.ivtc = choice(v, IvtcSetting::parse, IvtcSetting::allowed())?,
            "NativeHeight" => self.native_height = as_uint(v)?,
            "NativeKernel" => {
                let s = as_string(v)?.trim().to_lowercase();
                if !NATIVE_KERNELS.contains(&s.as_str()) {
                    return Err(format!("'{s}' is not one of: {}", NATIVE_KERNELS.join(" ")));
                }
                self.native_kernel = s;
            }
            "NativeB" => self.native_b = as_f64(v)?,
            "NativeC" => self.native_c = as_f64(v)?,
            "NativeTaps" => self.native_taps = as_uint(v)?,
            "Temporal" => self.temporal = as_bool(v)?,
            "TemporalStrength" => self.temporal_strength = as_int(v)? as i32,
            "Deband" => self.deband = as_bool(v)?,
            "Crf" => self.crf = as_uint(v)?,
            "Preset" => self.preset = as_int(v)? as i32,
            "SvtParams" => self.svt_params = as_string(v)?,
            "Tune" => {
                let s = as_string(v)?.trim().to_lowercase();
                if !TUNES.contains(&s.as_str()) {
                    return Err(format!("'{s}' is not one of: {}", TUNES[1..].join(" ")));
                }
                self.tune = s;
            }
            "KeepLanguages" => self.keep_languages = as_list(v)?,
            "DefaultAudioLanguage" => self.default_audio_language = as_string(v)?,
            "DefaultSubtitleLanguage" => self.default_subtitle_language = as_string(v)?,
            "Start" => self.start = as_int(v)?,
            "Frames" => self.frames = as_uint(v)? as u64,
            "Screenshots" => self.screenshots = as_uint(v)?,
            "ResumableEncoding" => self.resumable_encoding = as_bool(v)?,
            "DeleteSource" => self.delete_source = as_bool(v)?,
            "Vmaf" => self.vmaf = as_bool(v)?,
            "TracksOnly" => self.tracks_only = as_bool(v)?,
            "DropLossless" => self.drop_lossless = as_bool(v)?,
            "KeepAudioTitles" => self.keep_audio_titles = as_bool(v)?,
            "RebuildDdPlus" => self.rebuild_dd_plus = as_bool(v)?,
            "ReplaceSource" => self.replace_source = as_bool(v)?,
            "SourceIsRip" => self.source_is_rip = as_bool(v)?,
            "OutputDir" => {
                self.output_dir =
                    Some(PathBuf::from(as_string(v)?)).filter(|p| !p.as_os_str().is_empty())
            }
            _ => return Err("unknown setting".into()),
        }
        Ok(())
    }
}

fn as_string(v: &Value) -> std::result::Result<String, String> {
    match v {
        Value::String(s) => Ok(s.clone()),
        Value::Number(n) => Ok(n.to_string()),
        Value::Bool(b) => Ok(if *b { "True" } else { "False" }.into()),
        Value::Null => Ok(String::new()),
        _ => Err(format!("expected text, got {v}")),
    }
}

fn as_int(v: &Value) -> std::result::Result<i64, String> {
    match v {
        Value::Number(n) => n
            .as_i64()
            .or_else(|| n.as_f64().map(crate::util::round_even))
            .ok_or_else(|| format!("{n} is not a whole number")),
        Value::String(s) => s
            .trim()
            .parse()
            .map_err(|_| format!("'{s}' is not a whole number")),
        _ => Err(format!("expected a number, got {v}")),
    }
}

fn as_uint(v: &Value) -> std::result::Result<u32, String> {
    let n = as_int(v)?;
    u32::try_from(n).map_err(|_| format!("{n} must be 0 or more"))
}

fn as_f64(v: &Value) -> std::result::Result<f64, String> {
    match v {
        Value::Number(n) => n.as_f64().ok_or_else(|| format!("{n} is not a number")),
        Value::String(s) => s
            .trim()
            .parse()
            .map_err(|_| format!("'{s}' is not a number")),
        _ => Err(format!("expected a number, got {v}")),
    }
}

fn as_bool(v: &Value) -> std::result::Result<bool, String> {
    match v {
        Value::Bool(b) => Ok(*b),
        Value::Number(n) => Ok(n.as_f64().is_some_and(|f| f != 0.0)),
        Value::String(s) if s.eq_ignore_ascii_case("true") => Ok(true),
        Value::String(s) if s.eq_ignore_ascii_case("false") => Ok(false),
        _ => Err(format!("expected true or false, got {v}")),
    }
}

/// A JSON list, or a comma-separated string.
fn as_list(v: &Value) -> std::result::Result<Vec<String>, String> {
    match v {
        Value::Array(items) => items.iter().map(as_string).collect(),
        Value::String(s) => Ok(s
            .split(',')
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect()),
        _ => Err(format!("expected a list, got {v}")),
    }
}

/// Settings after merging, with where they came from.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Resolved {
    pub settings: Settings,
    /// Keys set by a job option or a settings file. Analysis never overrides these.
    pub explicit: BTreeSet<String>,
    /// Settings files used, farthest first.
    pub files: Vec<PathBuf>,
    /// Values taken from settings files, as `(key, value)` in the order applied (for the log).
    pub applied: Vec<(String, String)>,
    pub warnings: Vec<String>,
    /// Changes made for this machine (memory limits), for the log.
    pub notes: Vec<String>,
}

/// Below this much memory, a Mac gets [`limit_memory`]'s limits on the Topaz route. At 4K on a
/// 16 GB Mac, Topaz's ffmpeg peaked at ~10 GB and SvtAv1EncApp at ~9 GB, so macOS swapped
/// hard; 24 GB is the smallest common Mac size where both fit with room for the system.
pub const LOW_MEMORY_BYTES: u64 = 24 << 30;

/// `key=value` set in a `:`-separated filter or parameter string, replacing any earlier value.
fn with_option(list: &str, key: &str, value: &str) -> String {
    let prefix = format!("{key}=");
    let mut parts: Vec<String> = list
        .split(':')
        .filter(|p| !p.is_empty() && !p.starts_with(&prefix))
        .map(str::to_string)
        .collect();
    parts.push(format!("{prefix}{value}"));
    parts.join(":")
}

/// On a Mac with less than [`LOW_MEMORY_BYTES`], the Topaz route caps Topaz at half its memory
/// (`vram=0.5`; the GPU shares the Mac's memory) and SVT-AV1 at parallelism level 3 (`lp=3`,
/// about half the memory of the default). Measured on a 16 GB Mac: 13% faster and 75% less
/// swapping, with no visible change (PSNR 54+ dB against the default). Windows, larger Macs
/// and the routes without Topaz are left alone, as are a `TopazFilter` set by the user and SVT
/// params that already set `lp`.
pub fn limit_memory(r: &mut Resolved, mac: bool, total_memory: Option<u64>) {
    let Some(total) = total_memory else {
        return;
    };
    if !mac || total >= LOW_MEMORY_BYTES || !r.settings.use_topaz() {
        return;
    }
    let mut changed = Vec::new();
    if !r.is_explicit("TopazFilter") {
        r.settings.topaz_filter = with_option(&r.settings.topaz_filter, "vram", "0.5");
        changed.push("Topaz vram=0.5");
    }
    if !svt_has_lp(&r.settings.svt_params) {
        r.settings.svt_params = with_option(&r.settings.svt_params, "lp", "3");
        changed.push("SVT-AV1 lp=3");
    }
    if !changed.is_empty() {
        r.notes.push(format!(
            "Memory: {} GB, so {} (less swapping; set TopazFilter or an lp in SvtParams to choose your own)",
            total >> 30,
            changed.join(", ")
        ));
    }
}

fn svt_has_lp(params: &str) -> bool {
    params.split(':').any(|p| p.trim().starts_with("lp="))
}

impl Resolved {
    pub fn is_explicit(&self, key: &str) -> bool {
        self.explicit.contains(key)
    }
}

/// The folder settings are looked up from: the folder itself, or a file's parent.
pub fn settings_dir(input: &Path) -> PathBuf {
    if input.is_dir() {
        input.to_path_buf()
    } else {
        input.parent().map(Path::to_path_buf).unwrap_or_default()
    }
}

/// `upscale-settings.json` in `dir` and every parent, farthest first.
pub fn find_settings_files(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = dir
        .ancestors()
        .map(|d| d.join(SETTINGS_FILE))
        .filter(|p| p.is_file())
        .collect();
    found.reverse();
    found
}

fn display_value(v: &Value) -> String {
    match v {
        Value::Array(items) => items
            .iter()
            .map(|i| as_string(i).unwrap_or_else(|_| i.to_string()))
            .collect::<Vec<_>>()
            .join(","),
        other => as_string(other).unwrap_or_else(|_| other.to_string()),
    }
}

/// Merges job options with the settings files (farthest first) and applies the CG defaults.
pub fn resolve(options: &Map<String, Value>, files: &[PathBuf]) -> Result<Resolved> {
    let mut s = Settings::default();
    let mut explicit = BTreeSet::new();
    let mut applied = Vec::new();
    let mut warnings = Vec::new();

    for file in files {
        let text = std::fs::read_to_string(file)?;
        let text = text.trim_start_matches('\u{feff}');
        let json: Map<String, Value> = serde_json::from_str(text)
            .map_err(|e| Error::Settings(format!("{}: {e}", file.display())))?;
        let base = file.parent();
        for (key, value) in &json {
            let Some(&canonical) = FILE_KEYS.iter().find(|k| k.eq_ignore_ascii_case(key)) else {
                warnings.push(format!(
                    "{}: unknown setting '{key}' ignored",
                    file.display()
                ));
                continue;
            };
            if options.keys().any(|k| k.eq_ignore_ascii_case(canonical)) {
                continue;
            }
            s.set(canonical, value, base)
                .map_err(|e| Error::Settings(format!("{}: {canonical}: {e}", file.display())))?;
            explicit.insert(canonical.to_string());
            // An ordered dictionary in the script: a later file updates the value in place.
            let shown = display_value(value);
            match applied
                .iter_mut()
                .find(|(k, _): &&mut (String, String)| k == canonical)
            {
                Some(entry) => entry.1 = shown,
                None => applied.push((canonical.to_string(), shown)),
            }
        }
    }

    for (key, value) in options {
        let Some(&canonical) = FILE_KEYS
            .iter()
            .chain(OPTION_ONLY_KEYS)
            .find(|k| k.eq_ignore_ascii_case(key))
        else {
            return Err(Error::Settings(format!("unknown setting '{key}'")));
        };
        s.set(canonical, value, None)
            .map_err(|e| Error::Settings(format!("{canonical}: {e}")))?;
        explicit.insert(canonical.to_string());
    }

    // AutoPick applies to Anime (Topaz) when nothing names the upscaler
    s.auto_pick = s.auto_pick
        && s.content == ProfileId::AnimeTopaz
        && !s.tracks_only
        && !["Upscaler", "TopazModel", "TopazFilter", "Model", "Onnx"]
            .iter()
            .any(|k| explicit.contains(*k));
    let mut notes = Vec::new();
    if s.auto_pick
        && let Some(pick) = s.picked
    {
        match pick {
            Pick::Esrgan => {
                s.upscaler = Upscaler::Vs;
                s.model = Some(Model::Esrgan);
                if !explicit.contains("Blend") {
                    s.blend = SD_BLEND;
                }
            }
            Pick::Proteus => s.topaz_model = TopazModel::Proteus,
            Pick::Iris => s.topaz_model = TopazModel::Iris,
            Pick::Profile => {}
        }
        let name = match pick {
            Pick::Esrgan => "Real-ESRGAN + waifu2x",
            Pick::Proteus => "Topaz Proteus",
            Pick::Iris => "Topaz Iris",
            Pick::Profile => "the profile's upscaler",
        };
        let why = if s.pick_note.is_empty() {
            String::new()
        } else {
            format!(" ({})", s.pick_note)
        };
        notes.push(format!("Upscaler picked for this show: {name}{why}"));
    }
    if s.topaz_model == TopazModel::Iris && !explicit.contains("TopazFilter") {
        s.topaz_filter = IRIS_TOPAZ_FILTER.into();
    }
    if s.content == ProfileId::Live {
        if !explicit.contains("Crf") {
            s.crf = 14;
        }
        if !explicit.contains("SvtParams") {
            s.svt_params = LIVE_SVT_PARAMS.into();
        }
        if !explicit.contains("Tune") {
            s.tune = "ssim".into();
        }
    }
    if matches!(s.content, ProfileId::Cg | ProfileId::Live) {
        if !explicit.contains("Analysis") {
            s.analysis = Analysis::Off;
        }
        if !explicit.contains("DefaultAudioLanguage") {
            s.default_audio_language = "eng".into();
        }
        if !explicit.contains("DefaultSubtitleLanguage") {
            s.default_subtitle_language = "none".into();
        }
    }

    Ok(Resolved {
        settings: s,
        explicit,
        files: files.to_vec(),
        applied,
        warnings,
        notes,
    })
}

/// Parses `Key=Value` (a JSON value, or plain text) into an option map entry.
pub fn parse_option(kv: &str) -> std::result::Result<(String, Value), String> {
    let (k, v) = kv
        .split_once('=')
        .ok_or_else(|| format!("expected Key=Value, got '{kv}'"))?;
    let value = serde_json::from_str(v.trim()).unwrap_or_else(|_| Value::String(v.to_string()));
    Ok((k.trim().to_string(), value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn opts(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    fn tree(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (rel, body) in files {
            let p = dir.path().join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, body).unwrap();
        }
        dir
    }

    #[test]
    fn clean_sd_upscaler_is_a_preference_not_an_upscaler() {
        let r = |v: Value| resolve(v.as_object().unwrap(), &[]).unwrap();
        assert_eq!(
            r(json!({})).settings.clean_sd_upscaler,
            CleanSdUpscaler::Esrgan
        );
        let res = r(json!({ "CleanSdUpscaler": "Proteus" }));
        assert_eq!(res.settings.clean_sd_upscaler, CleanSdUpscaler::Proteus);
        assert!(res.is_explicit("CleanSdUpscaler"));
        // It tells AutoPick what to pick; it doesn't switch AutoPick off like naming the
        // upscaler does
        assert!(res.settings.needs_pick());
        assert!(resolve(&opts(json!({ "CleanSdUpscaler": "iris" })), &[]).is_err());
        // From a settings file too
        let dir = tree(&[(
            "show/upscale-settings.json",
            r#"{ "CleanSdUpscaler": "proteus" }"#,
        )]);
        let files = find_settings_files(&dir.path().join("show"));
        let res = resolve(&Map::new(), &files).unwrap();
        assert_eq!(res.settings.clean_sd_upscaler, CleanSdUpscaler::Proteus);
        assert!(res.warnings.is_empty(), "{:?}", res.warnings);
    }

    #[test]
    fn auto_pick_sets_the_upscaler_for_anime_topaz() {
        let r = |v: Value| resolve(v.as_object().unwrap(), &[]).unwrap().settings;
        // On by default for Anime (Topaz); nothing changes until a show has been looked at
        let s = r(json!({}));
        assert!(s.needs_pick() && s.use_topaz());
        assert_eq!(s.topaz_filter, DEFAULT_TOPAZ_FILTER);
        let s = r(json!({ "Picked": "esrgan" }));
        assert!(s.uses_vs_mlrt() && !s.use_topaz());
        assert_eq!((s.model, s.blend), (Some(Model::Esrgan), SD_BLEND));
        let s = r(json!({ "Picked": "iris", "PickNote": "low bitrate" }));
        assert!(s.use_topaz() && !s.needs_pick());
        assert_eq!(s.topaz_filter, IRIS_TOPAZ_FILTER);
        let s = r(json!({ "Picked": "profile" }));
        assert_eq!(s.topaz_filter, DEFAULT_TOPAZ_FILTER);
        // Clean SD on Proteus: the Topaz route with Proteus's preset
        let s = r(json!({ "Picked": "proteus", "PickNote": "clean source" }));
        assert!(s.use_topaz() && !s.uses_vs_mlrt() && !s.needs_pick());
        assert_eq!((s.topaz_model, s.model), (TopazModel::Proteus, None));
        assert_eq!(s.topaz_filter, DEFAULT_TOPAZ_FILTER);
        // Off when switched off, for other profiles, or when the upscaler is named
        for opts in [
            json!({ "AutoPick": false, "Picked": "esrgan" }),
            json!({ "Content": "anime", "Picked": "iris" }),
            json!({ "Content": "cg", "Picked": "esrgan" }),
            json!({ "TopazModel": "proteus", "Picked": "esrgan" }),
            json!({ "Upscaler": "topaz", "Picked": "esrgan" }),
            json!({ "TopazFilter": "model=prob-4", "Picked": "iris" }),
            json!({ "TracksOnly": true }),
        ] {
            let s = r(opts.clone());
            assert!(!s.auto_pick, "{opts}");
            assert_ne!(s.topaz_filter, IRIS_TOPAZ_FILTER, "{opts}");
            assert_ne!(s.model, Some(Model::Esrgan), "{opts}");
        }
        let notes = resolve(
            json!({ "Picked": "iris", "PickNote": "low bitrate" })
                .as_object()
                .unwrap(),
            &[],
        )
        .unwrap()
        .notes;
        assert_eq!(
            notes,
            ["Upscaler picked for this show: Topaz Iris (low bitrate)"]
        );
    }

    #[test]
    fn topaz_model_picks_the_filter_unless_one_is_set() {
        let r = resolve(json!({ "TopazModel": "Iris" }).as_object().unwrap(), &[]).unwrap();
        assert_eq!(r.settings.topaz_filter, IRIS_TOPAZ_FILTER);
        let r = resolve(json!({}).as_object().unwrap(), &[]).unwrap();
        assert_eq!(r.settings.topaz_filter, DEFAULT_TOPAZ_FILTER);
        let r = resolve(
            json!({ "TopazModel": "iris", "TopazFilter": "model=prob-4" })
                .as_object()
                .unwrap(),
            &[],
        )
        .unwrap();
        assert_eq!(r.settings.topaz_filter, "model=prob-4");
        assert!(resolve(json!({ "TopazModel": "gaia" }).as_object().unwrap(), &[]).is_err());
    }

    #[test]
    fn defaults_match_the_script() {
        let r = resolve(&Map::new(), &[]).unwrap();
        let s = &r.settings;
        assert_eq!((s.crf, s.preset, s.height, s.noise), (16, 5, 2160, -1));
        assert_eq!(s.content, ProfileId::AnimeTopaz);
        assert_eq!(s.svt_params, DEFAULT_SVT_PARAMS);
        assert_eq!(s.keep_languages, ["eng", "jpn", "und"]);
        assert_eq!(
            (
                s.default_audio_language.as_str(),
                s.default_subtitle_language.as_str()
            ),
            ("auto", "auto")
        );
        assert!(s.use_topaz(), "Anime (Topaz) is the default profile");
        assert_eq!(s.analysis, Analysis::Auto, "crop and IVTC still run");
        assert!(s.resumable_encoding, "on by default since the A/B");
        assert!(!s.delete_source, "sources are only deleted on request");
        assert!(r.explicit.is_empty());
    }

    #[test]
    fn nearest_file_wins_and_parents_are_inherited() {
        let dir = tree(&[
            ("upscale-settings.json", r#"{ "Content": "cg", "Crf": 16 }"#),
            ("Show/upscale-settings.json", r#"{ "Crf": 18, "Bogus": 1 }"#),
            ("Show/S01/ep.mkv", ""),
        ]);
        let files = find_settings_files(&dir.path().join("Show/S01"));
        assert_eq!(files.len(), 2);
        assert!(files[0].starts_with(dir.path()) && files[1].parent().unwrap().ends_with("Show"));
        let r = resolve(&Map::new(), &files).unwrap();
        assert_eq!(r.settings.crf, 18);
        assert_eq!(r.settings.content, ProfileId::Cg);
        assert!(r.settings.use_topaz());
        assert_eq!(r.warnings.len(), 1);
        assert!(r.warnings[0].contains("unknown setting 'Bogus' ignored"));
        assert_eq!(
            r.applied,
            [
                ("Content".to_string(), "cg".to_string()),
                ("Crf".to_string(), "18".to_string())
            ]
        );
    }

    #[test]
    fn options_beat_files_and_cg_defaults_only_fill_gaps() {
        let dir = tree(&[(
            "upscale-settings.json",
            r#"{ "Content": "CG", "DefaultSubtitleLanguage": "eng" }"#,
        )]);
        let files = find_settings_files(dir.path());
        let r = resolve(&opts(json!({ "Content": "anime" })), &files).unwrap();
        assert_eq!(r.settings.content, ProfileId::Anime);
        assert_eq!(r.settings.default_audio_language, "auto");
        assert!(!r.settings.use_topaz(), "plain anime keeps vs-mlrt");

        let r = resolve(&Map::new(), &files).unwrap();
        assert_eq!(r.settings.analysis, Analysis::Off);
        assert_eq!(r.settings.default_audio_language, "eng");
        assert_eq!(
            r.settings.default_subtitle_language, "eng",
            "set in the file, so not a CG default"
        );
        assert!(r.is_explicit("DefaultSubtitleLanguage"));
        assert!(!r.is_explicit("Analysis"));
    }

    #[test]
    fn anime_av1_and_live_action_do_not_upscale() {
        let r = resolve(&opts(json!({ "Content": "anime-av1" })), &[]).unwrap();
        let s = &r.settings;
        assert!(!s.upscales() && !s.use_topaz() && !s.handbrake_always());
        assert_eq!((s.crf, s.preset), (16, 5));
        assert_eq!(s.svt_params, DEFAULT_SVT_PARAMS);
        assert_eq!(s.analysis, Analysis::Auto, "crop and IVTC still run");
        assert_eq!(
            (
                s.default_audio_language.as_str(),
                s.default_subtitle_language.as_str()
            ),
            ("auto", "auto")
        );

        let r = resolve(&opts(json!({ "Content": "live" })), &[]).unwrap();
        let s = &r.settings;
        assert!(!s.upscales() && !s.use_topaz() && s.handbrake_always());
        assert_eq!((s.crf, s.preset, s.tune.as_str()), (14, 5, "ssim"));
        assert_eq!(s.svt_params, LIVE_SVT_PARAMS);
        assert_eq!(s.analysis, Analysis::Off);
        assert_eq!(
            (
                s.default_audio_language.as_str(),
                s.default_subtitle_language.as_str()
            ),
            ("eng", "none")
        );

        // Explicit values win over the live-action defaults
        let r = resolve(
            &opts(json!({ "Content": "live", "Crf": 18, "Tune": "PSNR", "SvtParams": "a=1" })),
            &[],
        )
        .unwrap();
        let s = &r.settings;
        assert_eq!(
            (s.crf, s.tune.as_str(), s.svt_params.as_str()),
            (18, "psnr", "a=1")
        );
        assert!(resolve(&opts(json!({ "Tune": "fast" })), &[]).is_err());

        // Upscaler none turns any profile into encode-only
        let r = resolve(&opts(json!({ "Upscaler": "none" })), &[]).unwrap();
        assert!(!r.settings.upscales() && !r.settings.use_topaz());
    }

    #[test]
    fn relative_onnx_is_relative_to_its_settings_file() {
        let dir = tree(&[(
            "Show/upscale-settings.json",
            r#"{ "Onnx": "models\\x.onnx" }"#,
        )]);
        let r = resolve(&Map::new(), &find_settings_files(&dir.path().join("Show"))).unwrap();
        assert_eq!(
            r.settings.onnx.unwrap(),
            dir.path().join("Show").join("models\\x.onnx")
        );
    }

    #[test]
    fn validation_and_coercion() {
        let r = resolve(
            &opts(
                json!({ "crf": "12", "Noise": 3, "Temporal": true, "KeepLanguages": "eng, und" }),
            ),
            &[],
        )
        .unwrap();
        assert_eq!(r.settings.crf, 12);
        assert_eq!(r.settings.noise, 3);
        assert!(r.settings.temporal);
        assert_eq!(r.settings.keep_languages, ["eng", "und"]);
        assert!(resolve(&opts(json!({ "Noise": 2 })), &[]).is_err());
        assert!(resolve(&opts(json!({ "Analysis": "sometimes" })), &[]).is_err());
        assert!(resolve(&opts(json!({ "Nope": 1 })), &[]).is_err());
    }

    #[test]
    fn option_parsing() {
        assert_eq!(parse_option("Crf=12").unwrap(), ("Crf".into(), json!(12)));
        assert_eq!(
            parse_option("SvtParams=a=1:b=2").unwrap(),
            ("SvtParams".into(), json!("a=1:b=2"))
        );
        assert_eq!(
            parse_option(r#"KeepLanguages=["eng"]"#).unwrap().1,
            json!(["eng"])
        );
        assert!(parse_option("Crf").is_err());
    }

    #[test]
    fn output_dir_is_a_job_option_only() {
        let r = resolve(
            &opts(json!({ "OutputDir": "/Library/Shows/X/Season 1" })),
            &[],
        )
        .unwrap();
        assert_eq!(
            r.settings.output_dir,
            Some(PathBuf::from("/Library/Shows/X/Season 1"))
        );
        assert_eq!(
            resolve(&opts(json!({ "OutputDir": "" })), &[])
                .unwrap()
                .settings
                .output_dir,
            None
        );
        assert!(
            !FILE_KEYS.contains(&"OutputDir"),
            "a folder settings file can't move outputs"
        );
    }

    #[test]
    fn memory_limits_only_for_small_macs_on_the_topaz_route() {
        const GB: u64 = 1 << 30;
        let limited = |options: Value, mac: bool, memory: Option<u64>| {
            let mut r = resolve(&opts(options), &[]).unwrap();
            limit_memory(&mut r, mac, memory);
            r
        };
        let topaz = json!({ "Content": "anime-topaz" });

        // 16 GB Mac: both limits, and a note for the log
        let r = limited(topaz.clone(), true, Some(16 * GB));
        assert_eq!(
            r.settings.topaz_filter,
            DEFAULT_TOPAZ_FILTER.replace("vram=1:instances=1", "instances=1:vram=0.5")
        );
        assert_eq!(r.settings.svt_params, format!("{DEFAULT_SVT_PARAMS}:lp=3"));
        assert!(r.notes[0].starts_with("Memory: 16 GB, so Topaz vram=0.5, SVT-AV1 lp=3"));

        // A 36 GB Mac Studio, a Windows PC, an unknown size and a route without Topaz: untouched
        for r in [
            limited(topaz.clone(), true, Some(36 * GB)),
            limited(topaz.clone(), true, Some(24 * GB)),
            limited(topaz.clone(), false, Some(16 * GB)),
            limited(topaz.clone(), true, None),
            limited(json!({ "Content": "anime-av1" }), true, Some(16 * GB)),
        ] {
            assert_eq!(r.settings.topaz_filter, DEFAULT_TOPAZ_FILTER);
            assert_eq!(r.settings.svt_params, DEFAULT_SVT_PARAMS);
            assert!(r.notes.is_empty());
        }

        // The user's own choices win
        let r = limited(
            json!({ "Content": "cg", "TopazFilter": "model=prob-4:vram=1", "SvtParams": "film-grain=0:lp=5" }),
            true,
            Some(16 * GB),
        );
        assert_eq!(r.settings.topaz_filter, "model=prob-4:vram=1");
        assert_eq!(r.settings.svt_params, "film-grain=0:lp=5");
        assert!(r.notes.is_empty());
        // SvtParams without lp (e.g. film grain off) still gets it
        let r = limited(
            json!({ "Content": "cg", "SvtParams": "film-grain=0" }),
            true,
            Some(8 * GB),
        );
        assert_eq!(r.settings.svt_params, "film-grain=0:lp=3");
    }
}
