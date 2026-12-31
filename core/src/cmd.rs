//! Every external command line of a job, built by pure functions from the plan (script lines
//! 1377–1621 and `Save-Comparisons`). Running them is `pipeline`'s job.

use std::ffi::OsString;
use std::path::Path;

use crate::analyze::Crop;
use crate::batch::Batch;
use crate::color::VideoColor;
use crate::hdr::StandIn;
use crate::plan::FilePlan;
use crate::settings::{Model, Settings};
use crate::tools::topaz::topaz_chain;
use crate::tracks::{Defaults, Eac3, TrackPlan};
use crate::util::fmt_inv;

fn os<I, S>(items: I) -> Vec<OsString>
where
    I: IntoIterator<Item = S>,
    S: Into<OsString>,
{
    items.into_iter().map(Into::into).collect()
}

fn joined(prefix: &str, path: &Path) -> OsString {
    let mut s = OsString::from(prefix);
    s.push(path);
    s
}

/// The `-a key=value` script arguments for `upscale.vpy`.
pub fn vpy_args(
    b: &Batch,
    p: &FilePlan,
    mlrt: &Path,
    mlrt_root: &Path,
    deband_on: bool,
) -> Vec<OsString> {
    let s = &b.resolved.settings;
    let topaz = s.use_topaz();
    let c = p.crop.unwrap_or_default();
    let n = &p.native;
    // The script passes its $Model variable, which stays empty on the Topaz route
    let model = if topaz {
        s.model.map_or("", Model::as_str)
    } else {
        b.model.as_str()
    };
    let mut pairs: Vec<OsString> = vec![
        joined("src=", &p.file.path),
        // Topaz upscales prepared frames; without an upscale they go straight to the encoder
        format!(
            "mode={}",
            if topaz || !p.upscale {
                "prep"
            } else {
                "upscale"
            }
        )
        .into(),
        joined("mlrt=", mlrt),
        joined("mlrt_root=", mlrt_root),
        format!("model={model}").into(),
        format!("backend={}", b.backend.as_str()).into(),
        format!("noise={}", p.noise).into(),
        format!("matrix={}", p.matrix_in).into(),
        format!("sar={}", p.sar).into(),
        format!("ivtc={}", p.ivtc_mode).into(),
        format!("field={}", p.field_order).into(),
        format!("crop_l={}", c.l).into(),
        format!("crop_r={}", c.r).into(),
        format!("crop_t={}", c.t).into(),
        format!("crop_b={}", c.b).into(),
        format!("native_height={}", n.height).into(),
        format!("native_kernel={}", n.kernel).into(),
        format!("native_b={}", fmt_inv(n.b, 4)).into(),
        format!("native_c={}", fmt_inv(n.c, 4)).into(),
        format!("native_taps={}", n.taps).into(),
        format!("deband={}", deband_on as u8).into(),
        format!("temporal={}", s.temporal as u8).into(),
        format!("temporal_strength={}", s.temporal_strength).into(),
        format!("height={}", s.target_height(p.src.height)).into(),
        format!("start={}", p.start).into(),
        format!("frames={}", s.frames).into(),
    ];
    if p.src.avg_frame_rate > 0.0 && p.src.duration > 0.0 {
        pairs.push(format!("fps={}", p.src.avg_frame_rate).into());
        pairs.push(format!("seconds={}", p.src.duration).into());
    }
    // Only when the picture is fitted to the width: the arguments are part of the resume key,
    // so encodes that aren't affected keep resuming across versions
    if p.upscale
        && p.route == crate::plan::Route::Upscale
        && p.out_h < s.target_height(p.src.height)
    {
        pairs.push(format!("width={}", p.out_w).into());
    }
    // Only when on, so encodes without it keep their resume key
    if s.blend > 0.0 && !topaz && p.upscale {
        pairs.push(format!("blend={}", fmt_inv(s.blend, 4)).into());
    }
    if b.model == Model::Onnx && !topaz {
        pairs.push(joined("onnx=", b.onnx.as_deref().unwrap_or(Path::new(""))));
    }
    pairs
        .into_iter()
        .flat_map(|kv| [OsString::from("-a"), kv])
        .collect()
}

/// The script arguments with `start=`/`frames=` replaced (one chunk of an encode).
pub fn with_range(script_args: &[OsString], start: i64, frames: u64) -> Vec<OsString> {
    script_args
        .iter()
        .map(|a| match a.to_str() {
            Some(s) if s.starts_with("start=") => format!("start={start}").into(),
            Some(s) if s.starts_with("frames=") => format!("frames={frames}").into(),
            _ => a.clone(),
        })
        .collect()
}

/// The script arguments in `prep` mode: decode, IVTC, crop and trim, no upscale.
pub fn with_prep_mode(script_args: &[OsString]) -> Vec<OsString> {
    script_args
        .iter()
        .map(|a| match a.to_str() {
            Some(s) if s.starts_with("mode=") => OsString::from("mode=prep"),
            _ => a.clone(),
        })
        .collect()
}

/// ffmpeg scene-cut detection on a y4m stream from stdin (scaled down: cuts don't need detail).
pub fn scdet_args() -> Vec<OsString> {
    os([
        "-hide_banner",
        "-nostats",
        "-f",
        "yuv4mpegpipe",
        "-i",
        "-",
        "-vf",
        "scale=640:-2,scdet=threshold=10",
        "-an",
        "-f",
        "null",
        "-",
    ])
}

/// mkvmerge appending the chunk streams into one video file.
pub fn join_args(out: &Path, chunks: &[std::path::PathBuf]) -> Vec<OsString> {
    let mut a = os(["-o"]);
    a.push(out.into());
    for (i, c) in chunks.iter().enumerate() {
        if i > 0 {
            a.push("+".into());
        }
        a.push(c.into());
    }
    a
}

/// `vspipe --info <args> upscale.vpy -`: the expected frame count.
pub fn vspipe_info_args(script_args: &[OsString], vpy: &Path) -> Vec<OsString> {
    let mut a = os(["--info"]);
    a.extend_from_slice(script_args);
    a.extend([vpy.into(), "-".into()]);
    a
}

/// `vspipe -c y4m <args> upscale.vpy -`: frames to stdout.
pub fn vspipe_y4m_args(script_args: &[OsString], vpy: &Path) -> Vec<OsString> {
    let mut a = os(["-c", "y4m"]);
    a.extend_from_slice(script_args);
    a.extend([vpy.into(), "-".into()]);
    a
}

/// [`vspipe_y4m_args`] for one frame.
pub fn vspipe_frame_args(script_args: &[OsString], vpy: &Path, frame: u64) -> Vec<OsString> {
    let n = frame.to_string();
    let mut a = os(["--start", &n, "--end", &n]);
    a.extend(vspipe_y4m_args(script_args, vpy));
    a
}

/// ffprobe: the first video stream's frame rate, as a fraction.
pub fn rate_args(file: &Path) -> Vec<OsString> {
    let mut a = os([
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-show_entries",
        "stream=r_frame_rate",
        "-of",
        "csv=p=0",
    ]);
    a.push(file.into());
    a
}

/// Topaz's ffmpeg: y4m in, `tvai_up` at the output size, y4m out.
pub fn topaz_args(filter: &str, w: u32, h: u32) -> Vec<OsString> {
    os([
        "-hide_banner",
        "-nostdin",
        "-nostats",
        "-v",
        "warning",
        "-f",
        "yuv4mpegpipe",
        "-i",
        "-",
        "-sws_flags",
        "spline+accurate_rnd+full_chroma_int",
        "-vf",
        &topaz_chain(filter, w, h),
        "-f",
        "yuv4mpegpipe",
        "-strict",
        "-1",
        "-",
    ])
}

/// `key=value:key=value` → `(key, value)` pairs.
pub fn svt_param_pairs(params: &str) -> Vec<(String, String)> {
    params
        .split(':')
        .filter(|kv| !kv.is_empty())
        .map(|kv| {
            let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
            (k.trim().to_string(), v.trim().to_string())
        })
        .collect()
}

pub fn svt_app_args(s: &Settings, vc: &VideoColor, out: &Path) -> Vec<OsString> {
    let mut a = os([
        "-i".to_string(),
        "stdin".into(),
        "--crf".into(),
        s.crf.to_string(),
        "--preset".into(),
        s.preset.to_string(),
        "--input-depth".into(),
        "10".into(),
        "--color-primaries".into(),
        vc.prim_code.to_string(),
        "--transfer-characteristics".into(),
        vc.trc_code.to_string(),
        "--matrix-coefficients".into(),
        vc.mat_code.to_string(),
    ]);
    for (k, v) in svt_param_pairs(&s.svt_params) {
        a.push(format!("--{k}").into());
        a.push(v.into());
    }
    // HDR10 mastering display and light levels
    for extra in &vc.svt_extra {
        let (k, v) = extra.split_once('=').unwrap_or((extra, ""));
        a.push(format!("--{k}").into());
        a.push(v.into());
    }
    a.push("-b".into());
    a.push(out.into());
    a
}

/// A film's HEVC, as it is, on stdout.
pub fn hevc_args(file: &Path) -> Vec<OsString> {
    let mut a = os(["-v", "error", "-i"]);
    a.push(file.into());
    a.extend(os(["-map", "0:v:0", "-c", "copy", "-bsf:v"]));
    a.extend(os(["hevc_mp4toannexb", "-f", "hevc", "-"]));
    a
}

/// A tiny black HEVC video of `frames` frames, shown in the order they are stored.
pub fn stand_in_args(frames: u64, to: &Path) -> Vec<OsString> {
    let mut a = os(["-v", "error", "-y", "-f", "lavfi", "-i"]);
    let rate = crate::hdr::STAND_IN_FPS;
    a.push(format!("color=black:s=64x64:r={rate}").into());
    a.extend(os(["-frames:v", &frames.to_string()]));
    a.extend(os(["-pix_fmt", "yuv420p10le", "-c:v", "libx265"]));
    a.extend(os(["-preset", "ultrafast", "-x265-params"]));
    a.extend(os(["log-level=error:keyint=24:bframes=0:repeat-headers=1"]));
    a.extend(os(["-f", "hevc"]));
    a.push(to.into());
    a
}

/// `dolby`: the stand-in whose Dolby Vision the frames get.
pub fn ffmpeg_svt_args(
    s: &Settings,
    vc: &VideoColor,
    dolby: Option<StandIn>,
    out: &Path,
) -> Vec<OsString> {
    let mut a = os([
        "-hide_banner".to_string(),
        "-v".into(),
        "error".into(),
        "-stats".into(),
        "-f".into(),
        "yuv4mpegpipe".into(),
        "-i".into(),
        "-".into(),
    ]);
    // y4m carries no colour information. Without it ffmpeg takes the frames for BT.601 and
    // converts them to the output's matrix, which they are already in
    let color = format!(
        "setparams=range=tv:color_primaries={}:color_trc={}:colorspace={}",
        vc.prim_name, vc.trc_name, vc.mat_name
    );
    match dolby {
        None => a.extend(os(["-vf", &color])),
        Some(d) => {
            // Half a frame early, so rounding can't land on the next one
            let at = (d.from as f64 - 0.5).max(0.0) / crate::hdr::STAND_IN_FPS;
            a.extend(os(["-ss", &format!("{at:.4}"), "-i"]));
            a.push(d.file.into());
            // A filter's output keeps what is attached to its first input's frames: at zero
            // opacity that is the stand-in's Dolby Vision under the untouched upscaled picture.
            // Frames are paired by number
            let (w, h) = d.size;
            let (num, den) = d.rate.split_once('/').unwrap_or((d.rate, "1"));
            let graph = format!(
                "[1:v]settb=1/1000,setpts=N,scale={w}:{h}:flags=neighbor,format=yuv420p10le,{color},setsar=1[a];\
                 [0:v]settb=1/1000,setpts=N,{color},setsar=1[b];\
                 [a][b]blend=all_mode=normal:all_opacity=0:shortest=1,settb={den}/{num},setpts=N"
            );
            a.extend(os(["-filter_complex", &graph, "-r", d.rate]));
            a.extend(os(["-dolbyvision", "1"]));
        }
    }
    a.extend(os([
        "-c:v".to_string(),
        "libsvtav1".into(),
        "-crf".into(),
        s.crf.to_string(),
        "-preset".into(),
        s.preset.to_string(),
        "-pix_fmt".into(),
        "yuv420p10le".into(),
        "-color_primaries".into(),
        vc.prim_name.clone(),
        "-color_trc".into(),
        vc.trc_name.clone(),
        "-colorspace".into(),
        vc.mat_name.clone(),
    ]));
    let params: Vec<&str> = [s.svt_params.as_str()]
        .into_iter()
        .chain(vc.svt_extra.iter().map(String::as_str))
        .filter(|x| !x.is_empty())
        .collect();
    if !params.is_empty() {
        a.extend(os(["-svtav1-params", &params.join(":")]));
    }
    a.extend(os(["-y", "-f", "ivf"]));
    a.push(out.into());
    a
}

/// HandBrakeCLI for 4K sources and live action: carries HDR10, HDR10+ and Dolby Vision.
/// `clip` = (start, frames).
/// Where a HandBrake encode starts: a frame number (test clips), or a timestamp on HandBrake's
/// 90 kHz clock. `--start-at frame:N` makes HandBrake decode everything before N, so pieces of
/// a chunked encode start by timestamp, which it seeks to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HbStart {
    Frame(i64),
    Pts(u64),
}

/// The 90 kHz start for frame `frame`, half a frame early, so millisecond rounding in the
/// container's timestamps can't move it onto the next frame.
pub fn hb_start_pts(frame: u64, fps: f64) -> u64 {
    ((frame as f64 - 0.5).max(0.0) / fps * 90_000.0).round() as u64
}

/// `crop` is measured once for the whole file ([`crate::plan`]) and passed as exact numbers, so
/// every chunk of a resumable encode is cut the same way; `None` keeps the full frame.
pub fn handbrake_args(
    src: &Path,
    out: &Path,
    s: &Settings,
    crop: Option<Crop>,
    clip: Option<(HbStart, u64)>,
) -> Vec<OsString> {
    let mut a = os(["-i"]);
    a.push(src.into());
    a.push("-o".into());
    a.push(out.into());
    a.extend(os([
        "-f".to_string(),
        "av_mkv".into(),
        "-e".into(),
        "svt_av1_10bit".into(),
        "-q".into(),
        s.crf.to_string(),
        "--encoder-preset".into(),
        s.preset.to_string(),
    ]));
    if !s.tune.is_empty() {
        a.extend(os(["--encoder-tune", &s.tune]));
    }
    a.extend(os(["--hdr-dynamic-metadata".to_string(), "all".into()]));
    match crop {
        Some(c) => a.extend(os([
            "--crop-mode".to_string(),
            "custom".into(),
            "--crop".into(),
            format!("{}:{}:{}:{}", c.t, c.b, c.l, c.r),
        ])),
        None => a.extend(os(["--crop-mode", "none"])),
    }
    a.extend(os([
        "--no-comb-detect".to_string(),
        "--no-decomb".into(),
        "--no-deinterlace".into(),
        "--no-detelecine".into(),
        "-a".into(),
        "none".into(),
        "-s".into(),
        "none".into(),
        "--no-markers".into(),
    ]));
    if !s.svt_params.is_empty() {
        a.extend(os(["-x", &s.svt_params]));
    }
    if let Some((start, frames)) = clip {
        match start {
            HbStart::Frame(0) | HbStart::Pts(0) => {}
            HbStart::Frame(n) => a.extend(os(["--start-at".to_string(), format!("frame:{n}")])),
            HbStart::Pts(t) => a.extend(os(["--start-at".to_string(), format!("pts:{t}")])),
        }
        a.extend(os(["--stop-at".to_string(), format!("frame:{frames}")]));
    }
    a
}

/// ffprobe listing of the first video stream's packets (timestamps and flags), to find the
/// source's keyframes: chunked HandBrake encodes cut there, where HandBrake starts exactly.
pub fn keyframe_args(file: &Path) -> Vec<OsString> {
    let mut a = os([
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-show_entries",
        "packet=pts_time,dts_time,flags",
        "-of",
        "csv=p=0",
    ]);
    a.push(file.into());
    a
}

/// Keyframe frame numbers from `keyframe_args` output (`pts,dts,flags` lines; VC-1 in MKV has
/// no pts, so the dts is used then), sorted and unique.
pub fn parse_keyframes(text: &str, fps: f64) -> Vec<u64> {
    let packets: Vec<(f64, bool)> = text
        .lines()
        .filter_map(|l| {
            let mut f = l.split(',');
            let (pts, dts, flags) = (f.next()?, f.next()?, f.next()?);
            let t: f64 = pts.parse().or_else(|_| dts.parse()).ok()?;
            Some((t, flags.starts_with('K')))
        })
        .collect();
    // Some files start a few frames in
    let first = packets.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
    let mut frames: Vec<u64> = packets
        .iter()
        .filter(|p| p.1)
        .map(|p| ((p.0 - first) * fps).round().max(0.0) as u64)
        .filter(|f| *f > 0)
        .collect();
    frames.sort_unstable();
    frames.dedup();
    frames
}

/// VMAF of `encoded` against `source`: their first video streams, both 10-bit, the source
/// cropped as the encode was. Every 5th frame is scored (`n_subsample`), which keeps the
/// result within a fraction of a point of scoring them all at a fifth of the time. Sources
/// of 2000 lines and more use the 4K model. The score is in ffmpeg's log ([`parse_vmaf`]).
pub fn vmaf_args(
    encoded: &Path,
    source: &Path,
    crop: Option<Crop>,
    src_w: u32,
    src_h: u32,
    threads: usize,
) -> Vec<OsString> {
    let crop_filter = crop.map_or(String::new(), |c| {
        format!(
            "crop={}:{}:{}:{},",
            src_w - c.l - c.r,
            src_h - c.t - c.b,
            c.l,
            c.t
        )
    });
    let model = if src_h >= 2000 {
        ":model='version=vmaf_4k_v0.6.1'"
    } else {
        ""
    };
    let fc = format!(
        "[0:v:0]format=yuv420p10le,setpts=PTS-STARTPTS[d];[1:v:0]{crop_filter}format=yuv420p10le,setpts=PTS-STARTPTS[r];[d][r]libvmaf=n_subsample=5:n_threads={threads}{model}"
    );
    let mut a = os(["-hide_banner", "-nostats", "-i"]);
    a.push(encoded.into());
    a.push("-i".into());
    a.push(source.into());
    a.extend(os([
        "-filter_complex",
        &fc,
        "-an",
        "-sn",
        "-f",
        "null",
        "-",
    ]));
    a
}

/// y4m on stdin, stored as it is.
pub fn lossless_args(out: &Path) -> Vec<OsString> {
    let mut a = os(["-v", "error", "-y", "-f", "yuv4mpegpipe", "-i", "-"]);
    a.extend(os([
        "-c:v", "ffv1", "-level", "3", "-slices", "16", "-g", "1",
    ]));
    a.push(out.into());
    a
}

/// The files of a concat list as one y4m on stdout.
pub fn samples_y4m_args(list: &Path) -> Vec<OsString> {
    let mut a = os(["-v", "error", "-f", "concat", "-safe", "0", "-i"]);
    a.push(list.into());
    a.extend(os(["-f", "yuv4mpegpipe", "-strict", "-1", "-"]));
    a
}

/// VMAF of `encoded` against the files of a concat list, frame by frame. The usual model at every
/// size: with it CRF 16 is about 97 in 1080p and in 4K, while the 4K model gives 97 to CRF 44.
pub fn samples_vmaf_args(encoded: &Path, list: &Path, threads: usize) -> Vec<OsString> {
    // The same tags on both, or ffmpeg converts one to match the other
    let same = "format=yuv420p10le,setsar=1,setparams=range=tv:color_primaries=bt709:\
                color_trc=bt709:colorspace=bt709,settb=1/24,setpts=N";
    let graph = format!(
        "[0:v:0]{same}[d];[1:v:0]{same}[r];[d][r]libvmaf=n_subsample=3:n_threads={threads}"
    );
    let mut a = os(["-hide_banner", "-nostats", "-i"]);
    a.push(encoded.into());
    a.extend(os(["-f", "concat", "-safe", "0", "-i"]));
    a.push(list.into());
    a.extend(os(["-filter_complex", &graph, "-f", "null", "-"]));
    a
}

/// The score from libvmaf's `VMAF score: 95.123456` line.
pub fn parse_vmaf(log: &str) -> Option<f64> {
    log.lines()
        .find_map(|l| l.split("VMAF score:").nth(1)?.trim().parse::<f64>().ok())
        .filter(|v| (0.0..=100.0).contains(v))
}

/// ffprobe: the first video stream's tags, where mkvmerge records the frame count
/// (`NUMBER_OF_FRAMES`). Read from the file's header, so it takes a moment even for a 60 GB
/// film on a network share.
pub fn frame_tag_args(file: &Path) -> Vec<OsString> {
    let mut a = os([
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-show_entries",
        "stream_tags",
        "-of",
        "json",
    ]);
    a.push(file.into());
    a
}

/// The frame count from `frame_tag_args` output (`NUMBER_OF_FRAMES`, or with a language
/// suffix: `NUMBER_OF_FRAMES-eng`), if the file has one.
pub fn parse_frame_tag(json: &str) -> Option<u64> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    v.pointer("/streams/0/tags")?
        .as_object()?
        .iter()
        .find(|(k, _)| k.to_ascii_uppercase().starts_with("NUMBER_OF_FRAMES"))
        .and_then(|(_, n)| n.as_str()?.trim().parse().ok())
        .filter(|n| *n > 0)
}

/// ffprobe packet count of the first video stream.
pub fn count_packets_args(file: &Path) -> Vec<OsString> {
    let mut a = os([
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-count_packets",
        "-show_entries",
        "stream=nb_read_packets",
        "-of",
        "csv=p=0",
    ]);
    a.push(file.into());
    a
}

/// The count from `count_packets_args` output, or `None` if there isn't one. A stream with side
/// data (seen on Dolby Vision) prints extra empty CSV fields: `88714,`.
pub fn parse_packet_count(text: &str) -> Option<u64> {
    text.lines().next()?.split(',').next()?.trim().parse().ok()
}

pub fn eac3_args(src: &Path, e: &Eac3, out: &Path) -> Vec<OsString> {
    let mut a = os(["-y", "-v", "error", "-stats"]);
    // A 7.1 TrueHD track carries the studio's own 5.1 mix, with levels set so it doesn't clip:
    // the decoder hands that over. `-ac 6` below folds whatever else has more than 6 channels
    if e.channels > 6 && crate::tracks::is_truehd(&e.codec) {
        a.extend(os(["-downmix", "5.1(side)"]));
    }
    a.push("-i".into());
    a.push(src.into());
    a.extend(os([
        "-map".to_string(),
        format!("0:{}", e.stream_index),
        "-vn".into(),
        "-c:a".into(),
        "eac3".into(),
        "-b:a".into(),
        e.bitrate.into(),
    ]));
    if e.channels > 6 {
        a.extend(os(["-ac", "6"]));
    }
    a.push(out.into());
    a
}

/// An EAC3 companion that was encoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewTrack {
    pub path: std::path::PathBuf,
    pub name: String,
    pub lang: String,
}

/// What the default-flag decisions log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DefaultsNote {
    Audio(String),
    NoAudioInLanguage,
    Subtitles(String),
    /// No subtitles on by default; the text is Auto's reason, if any.
    SubtitlesNone(Option<String>),
    NoSubtitlesInLanguage,
}

/// Where the finished file's video track comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoFrom {
    /// Our own encode (an `.ivf` or chunk join): colour tags are added here.
    Encoded,
    /// HandBrake's output, which already carries colour, HDR and Dolby Vision info.
    HandBrake,
    /// The source itself (Tracks only): its video track with this id, copied as it is.
    Source(i64),
}

/// mkvmerge: the video stream (+ colour tags), then the source's kept audio/subs/chapters/
/// attachments, then the EAC3 companions. `tracks` is `None` for a video-only mux (HandBrake
/// output, test clips). `title` becomes the file's title.
#[allow(clippy::too_many_arguments)]
pub fn mkvmerge_args(
    partial: &Path,
    video: &Path,
    from: VideoFrom,
    vc: &VideoColor,
    source: &Path,
    title: &str,
    tracks: Option<(&TrackPlan, &[NewTrack], &Defaults)>,
) -> (Vec<OsString>, Vec<DefaultsNote>) {
    let mut a = os(["--output"]);
    a.push(partial.into());
    // The title is the file's name: a release or disc name in the source's title would otherwise
    // carry over
    a.extend(os(["--title", title]));
    let mut notes = Vec::new();
    let video_id = match from {
        VideoFrom::Source(id) => id,
        _ => 0,
    };
    if from == VideoFrom::Encoded {
        a.extend(os(vc.mkv_opts.iter().map(String::as_str)));
    } else {
        // HandBrake's output or the source already has its colour, HDR and Dolby Vision info;
        // take only the video track (chapters and attachments come with the source's tracks)
        if let VideoFrom::Source(id) = from {
            // Tags on the source's video track can carry a description too
            a.extend(os([
                "--video-tracks".to_string(),
                id.to_string(),
                "--no-track-tags".into(),
            ]));
        }
        a.extend(os([
            "--no-audio",
            "--no-subtitles",
            "--no-chapters",
            "--no-attachments",
            "--no-global-tags",
        ]));
    }
    // No description on the video track: a source's "MPEG-4 AVC Video / 33 Mbps" or a release
    // note goes, whatever made the video
    a.extend(os(["--track-name".to_string(), format!("{video_id}:")]));
    a.push(video.into());
    let Some((tp, new_tracks, d)) = tracks else {
        return (a, notes);
    };

    let flag = |a: &mut Vec<OsString>, id: i64, on: bool| {
        a.push("--default-track-flag".into());
        a.push(format!("{id}:{}", if on { "yes" } else { "no" }).into());
    };
    let reason = |r: &Option<String>| r.as_ref().map(|r| format!(" ({r})")).unwrap_or_default();
    let set_audio_flags = d.eac3.is_some() || d.audio_id.is_some();
    if set_audio_flags {
        let label = match d.eac3 {
            Some(i) => new_tracks[i].name.clone(),
            None => {
                let id = d.audio_id.unwrap_or_default();
                let name = tp
                    .kept_audio()
                    .find(|t| t.id == id)
                    .and_then(|t| t.new_name.clone())
                    .unwrap_or_default();
                format!("#{id} {name}")
            }
        };
        notes.push(DefaultsNote::Audio(format!(
            "{label}{}",
            reason(&d.audio_reason)
        )));
        for t in tp.kept_audio() {
            flag(&mut a, t.id, Some(t.id) == d.audio_id);
        }
    } else {
        notes.push(DefaultsNote::NoAudioInLanguage);
    }
    if let Some(sub) = d.sub_id {
        let name = d
            .sub_names
            .iter()
            .find(|(id, _)| *id == sub)
            .map(|(_, n)| n.clone())
            .or_else(|| {
                tp.sub_tracks
                    .iter()
                    .find(|t| t.id == sub)
                    .and_then(|t| t.track_name.clone())
            })
            .unwrap_or_default();
        notes.push(DefaultsNote::Subtitles(format!(
            "#{sub} {name}{}",
            reason(&d.sub_reason)
        )));
        for t in tp.kept_subs() {
            flag(&mut a, t.id, t.id == sub);
        }
    } else if d.subs_off {
        // No subtitles on by default; forced tracks keep the source's flags (players show them anyway)
        let off: Vec<i64> = tp.kept_subs().filter(|t| !t.forced).map(|t| t.id).collect();
        for id in &off {
            flag(&mut a, *id, false);
        }
        if !off.is_empty() {
            notes.push(DefaultsNote::SubtitlesNone(d.sub_reason.clone()));
        }
    } else if !tp.keep_subs.is_empty() {
        notes.push(DefaultsNote::NoSubtitlesInLanguage);
    }

    let ids = |v: &[i64]| v.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
    if tp.keep_audio.is_empty() {
        a.push("--no-audio".into());
    } else {
        a.extend(os(["--audio-tracks".to_string(), ids(&tp.keep_audio)]));
    }
    if tp.keep_subs.is_empty() {
        a.push("--no-subtitles".into());
    } else {
        a.extend(os(["--subtitle-tracks".to_string(), ids(&tp.keep_subs)]));
    }
    // Name every kept source audio track "Language - Format Channels"
    for t in tp.kept_audio() {
        a.extend(os([
            "--track-name".to_string(),
            format!("{}:{}", t.id, t.new_name.as_deref().unwrap_or("")),
        ]));
    }
    for (id, name) in &d.sub_names {
        a.extend(os(["--track-name".to_string(), format!("{id}:{name}")]));
    }
    // Cover art goes (Windows and players would show it instead of the video); fonts stay
    if !tp.images_dropped.is_empty() {
        let ids: Vec<String> = tp
            .images_dropped
            .iter()
            .map(|(id, _)| id.to_string())
            .collect();
        a.extend(os([
            "--attachments".to_string(),
            format!("!{}", ids.join(",")),
        ]));
    }
    a.push("--no-video".into());
    a.push(source.into());

    for (i, t) in new_tracks.iter().enumerate() {
        a.extend(os([
            "--language".to_string(),
            format!("0:{}", t.lang),
            "--track-name".into(),
            format!("0:{}", t.name),
        ]));
        if set_audio_flags {
            a.extend(os([
                "--default-track-flag".to_string(),
                format!("0:{}", if d.eac3 == Some(i) { "yes" } else { "no" }),
            ]));
        }
        a.push(t.path.as_path().into());
    }

    // The default audio track comes first among the audio tracks (players that ignore the
    // default flag pick the first): files are 0 video, 1 source, 2.. the DD+ companions.
    // Tracks left out keep their usual order after these.
    let default_audio = match (d.eac3, d.audio_id) {
        (Some(i), _) if i < new_tracks.len() => Some(format!("{}:0", i + 2)),
        (None, Some(id)) => Some(format!("1:{id}")),
        _ => None,
    };
    if let Some(first) = default_audio {
        let mut order = vec![format!("0:{video_id}"), first.clone()];
        order.extend(tp.kept_audio().map(|t| format!("1:{}", t.id)));
        order.extend((0..new_tracks.len()).map(|i| format!("{}:0", i + 2)));
        let mut seen = std::collections::HashSet::new();
        order.retain(|t| seen.insert(t.clone()));
        a.extend(os(["--track-order".to_string(), order.join(",")]));
    }
    (a, notes)
}

/// Filters that turn an HDR picture (its transfer function) into SDR for a PNG; empty for SDR.
fn tone_map(hdr: Option<&str>) -> String {
    hdr.map_or(String::new(), |trc| {
        format!(
            "zscale=pin=bt2020:min=bt2020nc:tin={trc}:rin=tv:p=bt709:t=linear:npl=203,format=gbrpf32le,\
             tonemap=hable:desat=0,zscale=t=bt709:m=gbr:r=pc,"
        )
    })
}

/// Frame `frame` of a y4m stream from stdin (BT.709, or HDR with this transfer function) as a
/// PNG of `w` x `h`.
pub fn still_args(frame: u64, w: u32, h: u32, hdr: Option<&str>, png: &Path) -> Vec<OsString> {
    let color = if hdr.is_some() {
        tone_map(hdr)
    } else {
        "scale=in_color_matrix=bt709:in_range=tv:flags=accurate_rnd+full_chroma_int,".into()
    };
    let vf =
        format!("select=eq(n\\,{frame}),scale={w}:{h}:flags=lanczos,setsar=1,{color}format=rgb24");
    let mut a = os([
        "-v",
        "error",
        "-f",
        "yuv4mpegpipe",
        "-i",
        "-",
        "-vf",
        &vf,
        "-frames:v",
        "1",
        "-update",
        "1",
        "-y",
    ]);
    a.push(png.into());
    a
}

/// `frames` frames from `from` on of a y4m stream from stdin, as JPEGs named by `files`
/// (`…%03d.jpg`): the part `(x, y, w, h)` of the `size` picture.
pub fn clip_args(
    (from, frames): (u64, u64),
    (w, h): (u32, u32),
    (cx, cy, cw, ch): (u32, u32, u32, u32),
    hdr: Option<&str>,
    files: &Path,
) -> Vec<OsString> {
    let color = if hdr.is_some() {
        tone_map(hdr)
    } else {
        "scale=in_color_matrix=bt709:in_range=tv:flags=accurate_rnd+full_chroma_int,".into()
    };
    // JPEG is always full-range BT.601
    let vf = format!(
        "select=gte(n\\,{from}),scale={w}:{h}:flags=lanczos,crop={cw}:{ch}:{cx}:{cy},setsar=1,\
         {color}format=rgb24,scale=out_color_matrix=bt601:out_range=pc,format=yuvj444p"
    );
    let mut a = os(["-v", "error", "-f", "yuv4mpegpipe", "-i", "-", "-vf", &vf]);
    a.extend(os(["-fps_mode", "passthrough", "-frames:v"]));
    a.push(frames.to_string().into());
    a.extend(os(["-q:v", "2", "-start_number", "0", "-y"]));
    a.push(files.into());
    a
}

/// One comparison image: the source (cropped, scaled to the output size) left, the final file
/// right. `hdr` is the transfer function of an HDR pair.
#[allow(clippy::too_many_arguments)]
pub fn compare_args(
    source: &Path,
    src_at: f64,
    mkv: &Path,
    at: f64,
    crop: Option<Crop>,
    src_w: u32,
    src_h: u32,
    out_w: u32,
    out_h: u32,
    hdr: Option<&str>,
    png: &Path,
) -> Vec<OsString> {
    let crop_filter = crop.map_or(String::new(), |c| {
        format!(
            "crop={}:{}:{}:{},",
            src_w - c.l - c.r,
            src_h - c.t - c.b,
            c.l,
            c.t
        )
    });
    let sdr = tone_map(hdr);
    let fc = format!(
        "[0:v]{crop_filter}scale={out_w}:{out_h}:flags=lanczos,setsar=1,{sdr}format=rgb24[a];[1:v]setsar=1,{sdr}format=rgb24[b];[a][b]hstack=inputs=2"
    );
    let mut a = os(["-v", "error", "-y", "-ss", &fmt_inv(src_at, 3), "-i"]);
    a.push(source.into());
    a.extend(os(["-ss", &fmt_inv(at, 3), "-i"]));
    a.push(mkv.into());
    a.extend(os([
        "-filter_complex",
        &fc,
        "-frames:v",
        "1",
        "-update",
        "1",
    ]));
    a.push(png.into());
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seven_one_truehd_uses_its_own_5_1_mix() {
        let args = |codec: &str, channels: i64| {
            let e = Eac3 {
                stream_index: 1,
                codec: codec.into(),
                channels,
                out_channels: channels.min(6),
                bitrate: "960k",
                lang_code: "eng".into(),
                name: "English - DD+ 5.1".into(),
            };
            eac3_args(Path::new("in.mkv"), &e, Path::new("out.eac3"))
                .iter()
                .map(|x| x.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join(" ")
        };
        // The decoder's own 5.1 for TrueHD, before the input it applies to
        assert!(args("TrueHD Atmos", 8).contains("-downmix 5.1(side) -i in.mkv"));
        assert!(args("TrueHD", 8).ends_with("-ac 6 out.eac3"));
        // DTS-HD has no such mix in ffmpeg: folded by -ac 6 alone
        let dts = args("DTS-HD Master Audio", 8);
        assert!(!dts.contains("-downmix") && dts.contains("-ac 6"));
        // 5.1 TrueHD needs neither
        let five = args("TrueHD", 6);
        assert!(!five.contains("-downmix") && !five.contains("-ac"));
    }

    #[test]
    fn vmaf_command_and_score() {
        let s = |a: Vec<OsString>| {
            a.iter()
                .map(|x| x.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        let crop = Crop {
            l: 240,
            r: 240,
            t: 0,
            b: 0,
        };
        let a = s(vmaf_args(
            Path::new("out.mkv"),
            Path::new("src.mkv"),
            Some(crop),
            1920,
            1080,
            8,
        ));
        assert_eq!(
            &a[..4],
            ["-hide_banner", "-nostats", "-i", "out.mkv"],
            "encoded first"
        );
        assert_eq!(&a[4..6], ["-i", "src.mkv"]);
        assert_eq!(
            a[7],
            "[0:v:0]format=yuv420p10le,setpts=PTS-STARTPTS[d];[1:v:0]crop=1440:1080:240:0,format=yuv420p10le,setpts=PTS-STARTPTS[r];[d][r]libvmaf=n_subsample=5:n_threads=8"
        );
        let uhd = s(vmaf_args(
            Path::new("o"),
            Path::new("s"),
            None,
            3840,
            2160,
            4,
        ));
        assert!(uhd[7].ends_with("n_threads=4:model='version=vmaf_4k_v0.6.1'"));
        assert!(!uhd[7].contains("crop="));
        let log = "[Parsed_libvmaf_4 @ 0x5] VMAF score: 95.432156\n";
        assert_eq!(parse_vmaf(log), Some(95.432156));
        assert_eq!(parse_vmaf("No such filter: 'libvmaf'"), None);
        assert_eq!(parse_vmaf("VMAF score: nan"), None);
    }

    #[test]
    fn frame_count_from_statistics_tags() {
        let tagged = r#"{"streams":[{"tags":{"BPS":"31845921","DURATION":"01:59:10.143000000","NUMBER_OF_FRAMES":"171432","_STATISTICS_WRITING_APP":"mkvmerge v82.0"}}]}"#;
        assert_eq!(parse_frame_tag(tagged), Some(171_432));
        let suffixed = r#"{"streams":[{"tags":{"NUMBER_OF_FRAMES-eng":"34095"}}]}"#;
        assert_eq!(parse_frame_tag(suffixed), Some(34_095));
        for none in [
            r#"{"streams":[{"tags":{"DURATION":"00:23:40.000"}}]}"#,
            r#"{"streams":[{"tags":{"NUMBER_OF_FRAMES":"0"}}]}"#,
            r#"{"streams":[{}]}"#,
            r#"{"streams":[]}"#,
            "",
        ] {
            assert_eq!(parse_frame_tag(none), None, "{none}");
        }
    }

    #[test]
    fn keyframes_from_packets() {
        // Sample Movie's VC-1 has no pts; 600.725 s is frame 14403 at 23.976 fps
        let text = "N/A,599.724000,K__\nN/A,599.765000,___\nN/A,600.725000,K__\n0.5,0.4,K__\n0.0,0.0,K__\n";
        assert_eq!(parse_keyframes(text, 24000.0 / 1001.0), [12, 14379, 14403]);
        // A file whose video starts at 0.5 s: its second there is still frame 24
        assert_eq!(parse_keyframes("0.5,0.4,K__\n1.5,1.4,K__\n", 24.0), [24]);
        let args: Vec<String> = keyframe_args(Path::new("/r/m.mkv"))
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(args.last().unwrap(), "/r/m.mkv");
        assert!(args.contains(&"packet=pts_time,dts_time,flags".to_string()));
    }
    use crate::color::video_color;
    use crate::files::VideoFile;
    use crate::gpu::GpuChoice;
    use crate::plan::plan_file;
    use crate::probe::{parse_audio_streams, parse_mkvmerge, parse_source_info};
    use crate::settings::{Backend, resolve};
    use crate::tracks::{default_tracks, plan_tracks};
    use serde_json::{Value, json};
    use std::path::PathBuf;

    fn fixture(rel: &str) -> String {
        std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures")
                .join(rel),
        )
        .unwrap()
    }

    fn strings(a: &[OsString]) -> Vec<String> {
        a.iter().map(|s| s.to_string_lossy().into_owned()).collect()
    }

    const SRC: &str = r"C:\k3wz\Demo Show 1 The Arrival (2012).mkv";

    /// The vs-mlrt anime profile unless the test picks another one.
    fn demo_show(options: Value) -> (Batch, FilePlan) {
        let mut options = options.as_object().cloned().unwrap_or_default();
        options.entry("Content").or_insert(json!("anime"));
        let r = resolve(&options, &[]).unwrap();
        let src = parse_source_info(
            &fixture("demo_show1/ffprobe-video.json"),
            &fixture("demo_show1/ffprobe-frame.json"),
        )
        .unwrap();
        let file = VideoFile {
            path: SRC.into(),
            name: "demo_show1.mkv".into(),
            size: 12_123_589_155,
            mtime_ticks: 0,
        };
        let mut p = plan_file(&r, Model::Cugan, file, src, &crate::analyze::NoAnalysis);
        let tracks = parse_mkvmerge(&fixture("demo_show1/mkvmerge.json")).unwrap();
        let audio = parse_audio_streams(&fixture("demo_show1/ffprobe-audio.json")).unwrap();
        p.tracks = Some(plan_tracks(&tracks, &audio, &r.settings.keep_languages));
        let label = if r.settings.use_topaz() {
            "Topaz prob-4"
        } else {
            "Real-CUGAN"
        };
        let b = Batch {
            input: PathBuf::from(r"C:\k3wz"),
            out_dir: PathBuf::from(r"C:\k3wz\upscaled"),
            model: Model::Cugan,
            onnx: None,
            model_label: label.into(),
            backend: Backend::Trt,
            gpu: GpuChoice::default(),
            deband_available: false,
            plans: vec![p.clone()],
            resolved: r,
        };
        (b, p)
    }

    #[test]
    fn the_plan_says_where_the_file_is_and_where_it_goes() {
        let (b, p) = demo_show(json!({}));
        let plan = crate::report::file_report(&b, &p);
        assert_eq!(plan[0], "demo_show1.mkv");
        assert_eq!(
            plan[1],
            format!("  Source:    {}", Path::new(SRC).display())
        );
        let out = Path::new(r"C:\k3wz\upscaled\demo_show1.mkv");
        assert_eq!(
            crate::queue::saves_to_line(&p, Some(out)).as_deref(),
            Some(r"  Saves to:  C:\k3wz\upscaled\demo_show1.mkv")
        );
        assert!(
            crate::queue::saves_to_line(&p, None)
                .unwrap()
                .starts_with("  Saves to:  in place of the source ("),
            "Replace original"
        );
    }

    #[test]
    fn vspipe_upscale_and_prep() {
        let (b, p) = demo_show(json!({}));
        let mlrt = Path::new(r"C:\w4lc\vs-mlrt");
        let args = vpy_args(&b, &p, mlrt, mlrt, false);
        insta::assert_json_snapshot!(
            "vspipe_y4m_anime",
            strings(&vspipe_y4m_args(&args, Path::new("upscale.vpy")))
        );
        assert_eq!(
            strings(&vspipe_info_args(&args, Path::new("u.vpy")))[..3],
            ["--info", "-a", &format!("src={SRC}")]
        );
        let (b, p) = demo_show(json!({ "Content": "cg" }));
        let args = strings(&vpy_args(&b, &p, mlrt, mlrt, false));
        assert!(args.contains(&"mode=prep".to_string()) && args.contains(&"model=".to_string()));
        // Anime AV1: prepared frames straight to the encoder
        let (b, p) = demo_show(json!({ "Content": "anime-av1" }));
        let args = strings(&vpy_args(&b, &p, mlrt, mlrt, false));
        assert!(args.contains(&"mode=prep".to_string()));
        assert!(!args.iter().any(|a| a.starts_with("width=")));
    }

    #[test]
    fn a_scope_picture_tells_the_script_its_fitted_size() {
        let (b, mut p) = demo_show(json!({}));
        let mlrt = Path::new(r"C:\w4lcs-mlrt");
        assert!(
            !strings(&vpy_args(&b, &p, mlrt, mlrt, false))
                .iter()
                .any(|a| a.starts_with("width=")),
            "16:9 keeps its resume key"
        );
        p.crop = Some(Crop {
            l: 0,
            r: 0,
            t: 138,
            b: 138,
        });
        (p.out_w, p.out_h) = crate::plan::upscale_size(1920.0, 804, 2160);
        let args = strings(&vpy_args(&b, &p, mlrt, mlrt, false));
        assert!(
            args.contains(&"width=3840".to_string()) && args.contains(&"height=2160".to_string())
        );
    }

    #[test]
    fn live_action_handbrake() {
        let (b, _) = demo_show(json!({ "Content": "live" }));
        insta::assert_json_snapshot!(
            "handbrake_live",
            strings(&handbrake_args(
                Path::new("in.mkv"),
                Path::new("out.video.mkv"),
                &b.resolved.settings,
                None,
                None
            ))
        );
    }

    #[test]
    fn encoders() {
        let (b, p) = demo_show(json!({}));
        let s = &b.resolved.settings;
        let vc = video_color(&p.src, false);
        let ivf = Path::new(r"C:\k3wz\upscaled\demo_show1.ivf");
        insta::assert_json_snapshot!("svt_app", strings(&svt_app_args(s, &vc, ivf)));
        insta::assert_json_snapshot!("ffmpeg_svt", strings(&ffmpeg_svt_args(s, &vc, None, ivf)));
        insta::assert_json_snapshot!("topaz", strings(&topaz_args(&s.topaz_filter, 3840, 2160)));
        insta::assert_json_snapshot!(
            "handbrake_clip",
            strings(&handbrake_args(
                Path::new("in.mkv"),
                Path::new("out.video.mkv"),
                s,
                None,
                Some((HbStart::Frame(1000), 720))
            ))
        );
    }

    #[test]
    fn handbrake_crops_to_the_measured_borders() {
        let (b, _) = demo_show(json!({}));
        let crop = Crop {
            l: 0,
            r: 0,
            t: 276,
            b: 276,
        };
        let a = strings(&handbrake_args(
            Path::new("in.mkv"),
            Path::new("out.mkv"),
            &b.resolved.settings,
            Some(crop),
            None,
        ));
        let at = a.iter().position(|x| x == "--crop-mode").unwrap();
        assert_eq!(
            a[at..at + 4],
            ["--crop-mode", "custom", "--crop", "276:276:0:0"]
        );
        // HDR10+ and Dolby Vision metadata still pass through
        assert!(a.windows(2).any(|w| w == ["--hdr-dynamic-metadata", "all"]));
    }

    #[test]
    fn handbrake_pieces_start_by_timestamp() {
        let (b, _) = demo_show(json!({ "Content": "live" }));
        let tail = |clip| {
            let a = strings(&handbrake_args(
                Path::new("in.mkv"),
                Path::new("p.mkv"),
                &b.resolved.settings,
                None,
                Some(clip),
            ));
            a[a.len() - 4..].to_vec()
        };
        // Frame 14403 at 23.976 fps: 600.725 s, started half a frame early
        let fps = 24000.0 / 1001.0;
        assert_eq!(hb_start_pts(14403, fps), 54_063_384);
        assert_eq!(
            tail((HbStart::Pts(hb_start_pts(14403, fps)), 14386)),
            ["--start-at", "pts:54063384", "--stop-at", "frame:14386"]
        );
        // The first piece needs no start
        let a = strings(&handbrake_args(
            Path::new("in.mkv"),
            Path::new("p.mkv"),
            &b.resolved.settings,
            None,
            Some((HbStart::Pts(0), 100)),
        ));
        assert!(!a.contains(&"--start-at".to_string()));
        assert_eq!(hb_start_pts(0, fps), 0);
    }

    #[test]
    fn the_default_audio_track_comes_first() {
        use crate::tracks::{Defaults, Track, TrackPlan};
        let track = |id: i64, iso: &str, codec: &str| Track {
            id,
            codec: codec.into(),
            iso: iso.into(),
            track_name: None,
            forced: false,
            new_name: Some(format!("{iso} {codec}")),
            channels: 6,
            bytes: None,
            events: None,
        };
        let tp = TrackPlan {
            audio_tracks: vec![track(1, "eng", "DTS"), track(2, "spa", "DTS")],
            sub_tracks: vec![],
            keep_audio: vec![1, 2],
            keep_subs: vec![],
            audio_fallback: false,
            eac3: vec![],
            video_id: 0,
            lossless_dropped: vec![],
            duplicates_dropped: vec![],
            images_dropped: vec![],
            dd_plus_replaced: vec![],
        };
        let new_tracks: Vec<NewTrack> = ["spa", "eng"]
            .iter()
            .map(|l| NewTrack {
                path: format!("{l}.eac3").into(),
                name: format!("{l} DD+"),
                lang: (*l).into(),
            })
            .collect();
        let order = |d: &Defaults| {
            let (args, _) = mkvmerge_args(
                Path::new("p.mkv"),
                Path::new("v.ivf"),
                VideoFrom::Encoded,
                &video_color(&demo_show(json!({})).1.src, false),
                Path::new(SRC),
                "Demo Show 1",
                Some((&tp, &new_tracks, d)),
            );
            let args = strings(&args);
            args.iter()
                .position(|a| a == "--track-order")
                .map(|i| args[i + 1].clone())
        };
        // The English DD+ companion (file 3) is default: it leads, then the source's audio,
        // then the other companion
        let dd_plus = Defaults {
            eac3: Some(1),
            audio_lang: "eng".into(),
            ..Defaults::default()
        };
        assert_eq!(order(&dd_plus).as_deref(), Some("0:0,3:0,1:1,1:2,2:0"));
        // A source track that stays default (TrueHD) leads the same way
        let source = Defaults {
            audio_id: Some(2),
            audio_lang: "spa".into(),
            ..Defaults::default()
        };
        assert_eq!(order(&source).as_deref(), Some("0:0,1:2,1:1,2:0,3:0"));
        // No default audio: the usual order
        assert_eq!(order(&Defaults::default()), None);

        // Tracks only: the video is the source's own track (id 3 here), with nothing added
        let tp = TrackPlan { video_id: 3, ..tp };
        let (args, _) = mkvmerge_args(
            Path::new("p.mkv"),
            Path::new(SRC),
            VideoFrom::Source(3),
            &video_color(&demo_show(json!({})).1.src, false),
            Path::new(SRC),
            "demo_show1",
            Some((&tp, &[], &source)),
        );
        let args = strings(&args);
        assert_eq!(args[2..4], ["--title", "demo_show1"]);
        assert_eq!(
            args[4..15],
            [
                "--video-tracks",
                "3",
                "--no-track-tags",
                "--no-audio",
                "--no-subtitles",
                "--no-chapters",
                "--no-attachments",
                "--no-global-tags",
                "--track-name",
                "3:",
                SRC
            ]
        );
        let at = args.iter().position(|a| a == "--track-order").unwrap();
        assert_eq!(args[at + 1], "0:3,1:2,1:1");
        // The source's audio, subtitles and chapters come from its second listing
        assert_eq!(args.iter().filter(|a| *a == SRC).count(), 2);
    }

    #[test]
    fn audio_and_mux() {
        let (b, p) = demo_show(json!({}));
        let s = &b.resolved.settings;
        let tp = p.tracks.as_ref().unwrap();
        insta::assert_json_snapshot!(
            "eac3",
            strings(&eac3_args(
                Path::new(SRC),
                &tp.eac3[0],
                Path::new(r"C:\n9pd\a_stream1.eac3")
            ))
        );
        let new_tracks: Vec<NewTrack> = tp
            .eac3
            .iter()
            .map(|e| NewTrack {
                path: format!(r"C:\n9pd\a_stream{}.eac3", e.stream_index).into(),
                name: e.name.clone(),
                lang: e.lang_code.clone(),
            })
            .collect();
        let langs: Vec<&str> = new_tracks.iter().map(|t| t.lang.as_str()).collect();
        let d = default_tracks(
            tp,
            &langs,
            &s.default_audio_language,
            &s.default_subtitle_language,
        );
        let vc = video_color(&p.src, false);
        let (args, notes) = mkvmerge_args(
            Path::new(r"C:\k3wz\upscaled\demo_show1.partial.mkv"),
            Path::new(r"C:\k3wz\upscaled\demo_show1.ivf"),
            VideoFrom::Encoded,
            &vc,
            Path::new(SRC),
            "Demo Show 1 The Arrival (2012)",
            Some((tp, &new_tracks, &d)),
        );
        insta::assert_json_snapshot!("mkvmerge_anime", strings(&args));
        assert!(!strings(&args).contains(&"--attachments".to_string()));
        // Cover art is left out of the source's attachments; fonts come along
        let mut covered = tp.clone();
        covered.images_dropped = vec![(1, "cover.jpg".into()), (3, "cover_land.jpg".into())];
        let (with_cover, _) = mkvmerge_args(
            Path::new("p.mkv"),
            Path::new("v.ivf"),
            VideoFrom::Encoded,
            &vc,
            Path::new(SRC),
            "t",
            Some((&covered, &new_tracks, &d)),
        );
        let with_cover = strings(&with_cover);
        let at = with_cover
            .iter()
            .position(|a| a == "--attachments")
            .unwrap();
        assert_eq!(with_cover[at + 1], "!1,3");
        assert!(
            at < with_cover.iter().position(|a| a == SRC).unwrap(),
            "applies to the source"
        );
        assert_eq!(
            notes,
            [
                DefaultsNote::Audio("#2 Japanese - TrueHD 5.1 (jpn 5.1 vs eng 5.1)".into()),
                DefaultsNote::Subtitles(
                    "#4 English Subtitles (full subtitles for jpn audio)".into()
                )
            ]
        );

        // CG: English default, no subtitles on except forced ones
        let (b, p) = demo_show(json!({ "Content": "cg" }));
        let s = &b.resolved.settings;
        let tp = p.tracks.as_ref().unwrap();
        let d = default_tracks(
            tp,
            &langs,
            &s.default_audio_language,
            &s.default_subtitle_language,
        );
        let (args, notes) = mkvmerge_args(
            Path::new("p.mkv"),
            Path::new("v.ivf"),
            VideoFrom::Encoded,
            &vc,
            Path::new("s.mkv"),
            "s",
            Some((tp, &new_tracks, &d)),
        );
        let args = strings(&args);
        assert!(
            args.windows(2)
                .any(|w| w == ["--default-track-flag", "4:no"])
        );
        assert!(
            !args
                .windows(2)
                .any(|w| w[0] == "--default-track-flag" && w[1].starts_with("3:")),
            "the forced track keeps its flag"
        );
        assert!(
            args.windows(2)
                .any(|w| w == ["--default-track-flag", "1:yes"]),
            "the English TrueHD track stays default"
        );
        assert!(
            !args
                .windows(2)
                .any(|w| w == ["--default-track-flag", "0:yes"])
        );
        assert_eq!(
            notes,
            [
                DefaultsNote::Audio("#1 English - TrueHD 5.1".into()),
                DefaultsNote::SubtitlesNone(None)
            ]
        );

        // HandBrake output: video only
        let (args, _) = mkvmerge_args(
            Path::new("p.mkv"),
            Path::new("v.video.mkv"),
            VideoFrom::HandBrake,
            &vc,
            Path::new("s.mkv"),
            "s",
            None,
        );
        assert_eq!(
            strings(&args),
            [
                "--output",
                "p.mkv",
                "--title",
                "s",
                "--no-audio",
                "--no-subtitles",
                "--no-chapters",
                "--no-attachments",
                "--no-global-tags",
                "--track-name",
                "0:",
                "v.video.mkv"
            ]
        );
    }

    #[test]
    fn chunk_commands() {
        let (b, p) = demo_show(json!({ "ResumableEncoding": true }));
        let mlrt = Path::new("m");
        let args = vpy_args(&b, &p, mlrt, mlrt, false);
        let chunk = strings(&with_range(&args, 5760, 5616));
        assert!(
            chunk.contains(&"start=5760".to_string()) && chunk.contains(&"frames=5616".to_string())
        );
        assert_eq!(chunk.len(), args.len());
        assert!(strings(&with_prep_mode(&args)).contains(&"mode=prep".to_string()));
        assert_eq!(
            strings(&join_args(
                Path::new("v.mkv"),
                &["c0.ivf".into(), "c1.ivf".into(), "c2.ivf".into()]
            )),
            ["-o", "v.mkv", "c0.ivf", "+", "c1.ivf", "+", "c2.ivf"]
        );
    }

    #[test]
    fn packet_counts() {
        assert_eq!(parse_packet_count("88714\n"), Some(88714));
        // Dolby Vision source: captured from ffprobe on a real disc rip
        assert_eq!(parse_packet_count("88714,\n"), Some(88714));
        assert_eq!(parse_packet_count("88714,,\n"), Some(88714));
        assert_eq!(parse_packet_count("88714\r\n"), Some(88714));
        assert_eq!(parse_packet_count(""), None);
        assert_eq!(parse_packet_count("N/A,\n"), None);
    }

    #[test]
    fn verify_and_compare() {
        assert_eq!(
            strings(&count_packets_args(Path::new("x.ivf"))),
            [
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-count_packets",
                "-show_entries",
                "stream=nb_read_packets",
                "-of",
                "csv=p=0",
                "x.ivf"
            ]
        );
        let crop = Some(Crop {
            l: 240,
            r: 240,
            t: 0,
            b: 0,
        });
        insta::assert_json_snapshot!(
            "compare",
            strings(&compare_args(
                Path::new("src.mkv"),
                611.2108,
                Path::new("out.mkv"),
                611.2108,
                crop,
                1920,
                1080,
                2880,
                2160,
                None,
                Path::new(r"compare\x_01.png")
            ))
        );
    }
}
