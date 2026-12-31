//! Short runs outside the queue: a speed test of this computer (Proteus, AV1 and both at once),
//! and one frame of a video upscaled with several Proteus settings, to pick by eye.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::process::Child;

use crate::batch::Batch;
use crate::cmd;
use crate::color::video_color;
use crate::pipeline::Control;
use crate::plan::{FilePlan, Route};
use crate::platform::{ProcessGroup, command};
use crate::probe::SourceInfo;
use crate::pump::pump;
use crate::settings::Settings;
use crate::tools::set::ToolSet;
use crate::tools::svt::EncoderKind;
use crate::tools::topaz::Topaz;
use crate::{Error, Result};

/// Frames per timing: enough to outlast start-up, few enough to stay near two minutes in all.
const FRAMES: u64 = 72;
/// The usual preset, and the range the test looks in. Lower is slower and better.
const USUAL: i32 = 5;
const BEST: i32 = 4;
const FASTEST: i32 = 8;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PresetSpeed {
    pub preset: i32,
    pub fps: f64,
}

/// What a 1080p source does on this computer, going to 4K.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SpeedReport {
    /// Proteus on its own; `None` without Topaz.
    pub proteus: Option<f64>,
    /// Two Proteus at the same time, together; `None` when they couldn't run, e.g. for lack of
    /// graphics memory.
    pub proteus_two: Option<f64>,
    /// AV1 on its own.
    pub av1: Vec<PresetSpeed>,
    /// Both at once, as a real encode runs.
    pub both: Vec<PresetSpeed>,
    /// The preset to use, once both were timed.
    pub suggested: Option<i32>,
    /// How many Proteus to run at once (1 or 2).
    pub at_once: u32,
    /// The timing used a generated picture, not one of the user's files.
    pub generated: bool,
}

/// The preset worth trying next to the usual one, given Proteus's speed and AV1's at the usual
/// preset: a better one when the CPU has time to spare, a faster one when it holds Proteus up.
fn other_preset(proteus: f64, av1: f64) -> Option<i32> {
    if av1 > proteus * 1.5 {
        Some(BEST)
    } else if av1 < proteus * 0.7 {
        Some(FASTEST)
    } else if av1 < proteus * 1.1 {
        Some(USUAL + 1)
    } else {
        None
    }
}

/// The preset to suggest: a better one if it costs next to nothing, a faster one only if it
/// gains something worth having.
fn suggest(both: &[PresetSpeed]) -> Option<i32> {
    let usual = both.iter().find(|b| b.preset == USUAL)?;
    let other = both.iter().find(|b| b.preset != USUAL);
    Some(match other {
        Some(o) if o.preset < USUAL && o.fps >= usual.fps * 0.95 => o.preset,
        Some(o) if o.preset > USUAL && o.fps >= usual.fps * 1.15 => o.preset,
        _ => USUAL,
    })
}

/// How many Proteus to run at once: two only if that is clearly faster and the encoder at its
/// preset, `av1`, keeps up.
fn suggest_at_once(one: f64, two: Option<f64>, av1: f64) -> u32 {
    let gain = two.is_some_and(|two| two.min(av1) >= one.min(av1) * 1.1);
    if gain { 2 } else { 1 }
}

/// A two-minute film's worth of nothing in particular: moving shapes with a little noise.
const PATTERN: &str = "testsrc2=s=1920x1080:r=24,noise=alls=4:allf=t";

struct Bench<'a> {
    tools: &'a ToolSet,
    settings: &'a Settings,
    source: Option<(&'a Path, f64)>,
    control: &'a Control,
}

/// A child's stdout as the next one's stdin.
pub(crate) fn handover(child: &mut Child) -> Result<Stdio> {
    Ok(child.stdout.take().expect("piped").try_into()?)
}

pub(crate) fn spawn(
    group: &ProcessGroup,
    program: &Path,
    args: &[OsString],
    envs: Vec<(OsString, OsString)>,
    stdin: Stdio,
) -> Result<Child> {
    let child = command(program, args)
        .envs(envs)
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    group.add(&child)?;
    Ok(child)
}

pub(crate) fn spawn_topaz(
    group: &ProcessGroup,
    topaz: &Topaz,
    filter: &str,
    (w, h): (u32, u32),
    stdin: Stdio,
) -> Result<Child> {
    let (program, args) = topaz.command(cmd::topaz_args(filter, w, h));
    spawn(group, program, &args, topaz.env_os(), stdin)
}

fn cancelled() -> Error {
    Error::Tool("Stopped.".into())
}

impl Bench<'_> {
    /// ffmpeg writing 1080p frames, or 4K ones when nothing upscales them.
    fn frames_args(&self, four_k: bool) -> Vec<OsString> {
        let (w, h) = if four_k { (3840, 2160) } else { (1920, 1080) };
        let mut a: Vec<OsString> = ["-v", "error"].map(OsString::from).into();
        match self.source {
            Some((file, at)) => {
                a.extend(["-ss".into(), format!("{at:.3}").into(), "-i".into()]);
                a.push(file.into());
            }
            None => a.extend(["-f", "lavfi", "-i", PATTERN].map(OsString::from)),
        }
        let vf = format!("scale={w}:{h}:flags=bilinear,setsar=1,format=yuv420p10le");
        a.extend(["-map", "0:v:0", "-vf", &vf, "-frames:v"].map(OsString::from));
        a.push(FRAMES.to_string().into());
        a.extend(["-f", "yuv4mpegpipe", "-strict", "-1", "-"].map(OsString::from));
        a
    }

    /// Frames a second, from the first frame out of the upscaler (or the source) to the end: how
    /// fast they came, and how fast they were done with, encoder included.
    async fn time(&self, topaz: Option<&Topaz>, preset: Option<i32>) -> Result<(f64, f64)> {
        let group = ProcessGroup::new()?;
        let args = self.frames_args(topaz.is_none());
        let mut last = spawn(&group, &self.tools.ffmpeg, &args, vec![], Stdio::null())?;
        let mut before = Vec::new();
        if let Some(t) = topaz {
            let input = handover(&mut last)?;
            let filter = &self.settings.topaz_filter;
            let next = spawn_topaz(&group, t, filter, (3840, 2160), input)?;
            before.push(std::mem::replace(&mut last, next));
        }
        let frames = AtomicU64::new(0);
        let out = last.stdout.take().expect("piped");
        let paused = self.control.paused();
        let first = async {
            while frames.load(Ordering::Relaxed) == 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            Instant::now()
        };
        let mut arrived = Instant::now();
        let run = async {
            match preset {
                Some(preset) => {
                    let mut s = self.settings.clone();
                    s.preset = preset;
                    let vc = video_color(&SourceInfo::default(), false);
                    let sink = Path::new(if cfg!(windows) { "NUL" } else { "/dev/null" });
                    let enc = &self.tools.encoder;
                    let args = match enc.kind {
                        EncoderKind::SvtApp => cmd::svt_app_args(&s, &vc, sink),
                        EncoderKind::Ffmpeg => cmd::ffmpeg_svt_args(&s, &vc, None, sink),
                    };
                    let mut encoder = spawn(&group, &enc.path, &args, vec![], Stdio::piped())?;
                    drop(encoder.stdout.take());
                    let input = encoder.stdin.take().expect("piped");
                    pump(out, input, paused, &frames)
                        .await
                        .map_err(|e| Error::Tool(e.to_string()))?;
                    arrived = Instant::now();
                    encoder.wait().await?;
                }
                None => {
                    pump(out, tokio::io::sink(), paused, &frames)
                        .await
                        .map_err(|e| Error::Tool(e.to_string()))?;
                    arrived = Instant::now();
                }
            }
            Ok::<_, Error>((arrived, Instant::now()))
        };
        let timed = async {
            tokio::pin!(run);
            let start = tokio::select! {
                t = first => t,
                r = &mut run => return r.map(|_| None),
            };
            run.await.map(|(came, end)| Some((start, came, end)))
        };
        let r = tokio::select! {
            r = timed => r,
            () = self.control.wait_cancelled() => Err(cancelled()),
        };
        group.kill();
        for mut c in before.into_iter().chain([last]) {
            let _ = c.wait().await;
        }
        let n = frames.load(Ordering::Relaxed);
        match r? {
            Some((start, came, end)) if n > 1 && came > start => {
                let rate = |to: Instant| {
                    ((n - 1) as f64 / (to - start).as_secs_f64() * 10.0).round() / 10.0
                };
                Ok((rate(came), rate(end)))
            }
            _ => Err(Error::Tool(
                "The speed test got no video. Try another file, or none.".into(),
            )),
        }
    }
}

/// Times Proteus, AV1 and both at once. `source` is a file and where to start in it (seconds);
/// `status` hears what is being timed.
pub async fn speed_test(
    tools: &ToolSet,
    settings: &Settings,
    source: Option<(&Path, f64)>,
    control: &Control,
    status: &(dyn Fn(&str) + Sync),
) -> Result<SpeedReport> {
    let bench = Bench {
        tools,
        settings,
        source,
        control,
    };
    let mut report = SpeedReport {
        generated: source.is_none(),
        at_once: 1,
        ..SpeedReport::default()
    };
    let topaz = tools.topaz.as_ref();
    if topaz.is_some() {
        status("Speed test: Proteus on its own ...");
        report.proteus = Some(bench.time(topaz, None).await?.0);
        status("Speed test: two Proteus at once ...");
        let (a, b) = tokio::join!(bench.time(topaz, None), bench.time(topaz, None));
        report.proteus_two = a.ok().zip(b.ok()).map(|(a, b)| a.0 + b.0);
        if control.is_cancelled() {
            return Err(cancelled());
        }
    }
    status("Speed test: AV1 on its own ...");
    let usual = bench.time(None, Some(USUAL)).await?.1;
    report.av1.push(PresetSpeed {
        preset: USUAL,
        fps: usual,
    });
    let Some(proteus) = report.proteus else {
        return Ok(report);
    };
    let other = other_preset(proteus, usual);
    if let Some(preset) = other {
        let fps = bench.time(None, Some(preset)).await?.1;
        report.av1.push(PresetSpeed { preset, fps });
    }
    for preset in [Some(USUAL), other].into_iter().flatten() {
        status(&format!(
            "Speed test: both at once, AV1 preset {preset} ..."
        ));
        // The encoder takes in frames well before it has encoded them, so in a run this short a
        // slow one shows only in its own timing, and its last frames would count twice as much
        let came = bench.time(topaz, Some(preset)).await?.0;
        let alone = report.av1.iter().find(|a| a.preset == preset);
        let fps = alone.map_or(came, |a| came.min(a.fps));
        report.both.push(PresetSpeed { preset, fps });
    }
    report.suggested = suggest(&report.both);
    let encoder = report
        .av1
        .iter()
        .find(|a| Some(a.preset) == report.suggested);
    report.at_once = suggest_at_once(
        proteus,
        report.proteus_two,
        encoder.map_or(usual, |a| a.fps),
    );
    Ok(report)
}

/// Proteus looks at the frames before the one shown, and estimates its settings from them.
const LEAD_IN: u64 = 12;

/// Frames of a moving comparison: long enough to see flicker and crawling edges, few enough to
/// wait for and to keep in memory.
const CLIP: u64 = 36;
/// The part of the picture a moving comparison shows, at full size.
const CLIP_SIZE: (u32, u32) = (1280, 720);

/// What a comparison shows.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Look {
    /// One whole frame.
    Frame,
    /// A moment of the part around `x`, `y` (0-1 of the picture), as it moves.
    Clip { x: f64, y: f64 },
}

impl Look {
    fn frames(self) -> u64 {
        match self {
            Self::Frame => 1,
            Self::Clip { .. } => CLIP,
        }
    }
}

/// Where the part shown sits in a `w` x `h` picture: left, top, width, height, all even.
fn window((w, h): (u32, u32), x: f64, y: f64) -> (u32, u32, u32, u32) {
    let (cw, ch) = (CLIP_SIZE.0.min(w), CLIP_SIZE.1.min(h));
    let start = |size: u32, part: u32, at: f64| {
        let middle = size as f64 * at.clamp(0.0, 1.0) - part as f64 / 2.0;
        (middle.clamp(0.0, (size - part) as f64) as u32) & !1
    };
    (start(w, cw, x), start(h, ch, y), cw, ch)
}

/// The pictures of a comparison: the source first, then one entry per filter.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Comparison {
    pub fps: f64,
    /// Each entry's frames in order; a still has one.
    pub pictures: Vec<Vec<PathBuf>>,
}

/// The options a trial is planned with: a short clip `at` (0-1) into the file.
pub fn trial_clip(src_frames: u64, at: f64, look: Look) -> (i64, u64) {
    let frames = LEAD_IN + look.frames();
    let last = src_frames.saturating_sub(frames);
    (
        ((src_frames as f64 * at.clamp(0.0, 1.0)) as u64).min(last) as i64,
        frames,
    )
}

/// The same frame (or moment) of `plan`'s file in `dir`: the source scaled up, then one per filter.
/// `batch` must have been planned with the clip from [`trial_clip`].
#[allow(clippy::too_many_arguments)]
pub async fn compare_filters(
    tools: &ToolSet,
    vpy: &Path,
    batch: &Batch,
    plan: &FilePlan,
    filters: &[String],
    look: Look,
    dir: &Path,
    control: &Control,
    status: &(dyn Fn(&str) + Sync),
) -> Result<Comparison> {
    let topaz = tools
        .topaz
        .as_ref()
        .ok_or_else(|| Error::Tool("Topaz Video AI isn't set up.".into()))?;
    if plan.route != Route::Upscale || !plan.upscale {
        return Err(Error::Tool(format!(
            "{} isn't upscaled, so there is nothing to compare.",
            plan.file.name
        )));
    }
    std::fs::create_dir_all(dir)?;
    let script = cmd::vpy_args(batch, plan, Path::new(""), &tools.mlrt_root, false);
    // A new name each time, or the window shows the pictures it already has
    let stamp = chrono::Utc::now().timestamp_millis();
    let color = plan.color();
    let hdr = (color.label != "SDR").then_some(color.trc_name.as_str());
    let mut made = Vec::new();
    for i in 0..=filters.len() {
        let png = dir.join(format!("{stamp}-{i}.png"));
        let named = |n: u64| dir.join(format!("{stamp}-{i}-{n:03}.jpg"));
        let filter = i.checked_sub(1).map(|i| filters[i].as_str());
        status(&match filter {
            Some(_) => format!("Comparing Proteus settings: {i} of {} ...", filters.len()),
            None => "Reading the video ...".into(),
        });
        let group = ProcessGroup::new()?;
        let vs_args = cmd::vspipe_y4m_args(&script, vpy);
        let mut last = spawn(&group, &tools.vspipe, &vs_args, vec![], Stdio::null())?;
        let mut before = Vec::new();
        if let Some(f) = filter {
            let input = handover(&mut last)?;
            let next = spawn_topaz(&group, topaz, f, (plan.out_w, plan.out_h), input)?;
            before.push(std::mem::replace(&mut last, next));
        }
        let input = handover(&mut last)?;
        before.push(last);
        let size = (plan.out_w, plan.out_h);
        let args = match look {
            Look::Frame => cmd::still_args(LEAD_IN, size.0, size.1, hdr, &png),
            Look::Clip { x, y } => cmd::clip_args(
                (LEAD_IN, CLIP),
                size,
                window(size, x, y),
                hdr,
                &dir.join(format!("{stamp}-{i}-%03d.jpg")),
            ),
        };
        let mut still = spawn(&group, &tools.ffmpeg, &args, vec![], input)?;
        let done = tokio::select! {
            s = still.wait() => s.map_err(Error::from),
            () = control.wait_cancelled() => Err(cancelled()),
        };
        group.kill();
        for mut c in before {
            let _ = c.wait().await;
        }
        done?;
        // A clip near the end of the file may be shorter
        let files: Vec<PathBuf> = match look {
            Look::Frame => Some(png).filter(|p| p.is_file()).into_iter().collect(),
            Look::Clip { .. } => (0..CLIP).map(named).take_while(|p| p.is_file()).collect(),
        };
        if files.is_empty() {
            return Err(Error::Tool(match filter {
                Some(f) => format!("Topaz made no picture with these settings: {f}"),
                None => format!("Couldn't read a frame of {}.", plan.file.name),
            }));
        }
        made.push(files);
    }
    let rate = plan.src.frame_rate;
    Ok(Comparison {
        fps: if plan.ivtc_mode == "decimate" {
            rate * 0.8
        } else {
            rate
        },
        pictures: made,
    })
}

/// How close a filter comes to a picture it hasn't seen.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Score {
    /// VMAF without credit for sharpening, 0-100.
    pub vmaf: f64,
    /// Like PSNR, weighted by what the eye notices, in dB.
    pub xpsnr: f64,
}

fn score_from(log: &str) -> Option<Score> {
    let after = |label: &str| {
        let rest = &log[log.rfind(label)? + label.len()..];
        rest.split_whitespace().next()?.parse().ok()
    };
    Some(Score {
        vmaf: after("VMAF score:")?,
        xpsnr: after("XPSNR  y:")?,
    })
}

/// Halves `file` (`w` x `h`, progressive), upscales it back with `filter` and compares the
/// result with the original.
pub async fn rebuild_score(
    tools: &ToolSet,
    file: &Path,
    (w, h): (u32, u32),
    filter: &str,
    control: &Control,
) -> Result<Score> {
    let topaz = tools
        .topaz
        .as_ref()
        .ok_or_else(|| Error::Tool("Topaz Video AI isn't set up.".into()))?;
    let group = ProcessGroup::new()?;
    let half = format!(
        "scale={}:{}:flags=bicubic,setsar=1,format=yuv420p10le",
        w / 4 * 2,
        h / 4 * 2
    );
    let mut args: Vec<OsString> = vec!["-v".into(), "error".into(), "-i".into(), file.into()];
    args.extend(["-map", "0:v:0", "-vf", &half].map(OsString::from));
    args.extend(["-f", "yuv4mpegpipe", "-strict", "-1", "-"].map(OsString::from));
    let mut small = spawn(&group, &tools.ffmpeg, &args, vec![], Stdio::null())?;
    let input = handover(&mut small)?;
    let mut big = spawn_topaz(&group, topaz, filter, (w, h), input)?;
    // The same tags on both, or ffmpeg converts one to match the other
    let same = format!(
        "scale={w}:{h},setsar=1,format=yuv420p10le,setparams=range=tv:color_primaries=bt709:\
         color_trc=bt709:colorspace=bt709,settb=1/24,setpts=N,split"
    );
    let graph = format!(
        "[0:v]{same}[a][b];[1:v:0]{same}[c][d];\
         [a][c]libvmaf=model=version=vmaf_v0.6.1neg:n_threads=8;[b][d]xpsnr"
    );
    let mut args: Vec<OsString> = ["-hide_banner", "-nostats", "-f", "yuv4mpegpipe", "-i", "-"]
        .map(OsString::from)
        .into();
    args.extend(["-i".into(), file.into()]);
    args.extend(["-filter_complex", &graph, "-f", "null", "-"].map(OsString::from));
    let judge = command(&tools.ffmpeg, &args)
        .stdin(handover(&mut big)?)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    group.add(&judge)?;
    let out = tokio::select! {
        o = judge.wait_with_output() => o.map_err(Error::from),
        () = control.wait_cancelled() => Err(cancelled()),
    };
    group.kill();
    for mut c in [small, big] {
        let _ = c.wait().await;
    }
    let log = String::from_utf8_lossy(&out?.stderr).into_owned();
    score_from(&log)
        .ok_or_else(|| Error::Tool(format!("No score for {}: {}", file.display(), log.trim())))
}

/// Deletes the pictures of earlier comparisons.
pub fn clear(dir: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.path()
            .extension()
            .is_some_and(|x| x == "png" || x == "jpg")
        {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(v: &[(i32, f64)]) -> Vec<PresetSpeed> {
        v.iter()
            .map(|&(preset, fps)| PresetSpeed { preset, fps })
            .collect()
    }

    #[test]
    fn looks_at_a_better_preset_only_with_time_to_spare() {
        assert_eq!(
            other_preset(4.0, 11.0),
            Some(4),
            "the graphics card is slow"
        );
        assert_eq!(other_preset(10.0, 12.0), None, "about even");
        assert_eq!(other_preset(12.0, 11.0), Some(6));
        assert_eq!(other_preset(25.0, 11.0), Some(8), "the CPU is slow");
    }

    #[test]
    fn suggests_what_is_worth_it() {
        assert_eq!(suggest(&at(&[(5, 4.2), (4, 4.1)])), Some(4), "free quality");
        assert_eq!(suggest(&at(&[(5, 4.2), (4, 3.5)])), Some(5));
        assert_eq!(suggest(&at(&[(5, 11.0), (8, 21.0)])), Some(8));
        assert_eq!(
            suggest(&at(&[(5, 11.0), (6, 11.5)])),
            Some(5),
            "too little gained for the quality lost"
        );
        assert_eq!(suggest(&at(&[(5, 9.0)])), Some(5));
        assert_eq!(suggest(&[]), None);
    }

    #[test]
    fn suggests_two_proteus_only_when_faster() {
        assert_eq!(suggest_at_once(4.2, Some(3.9), 9.0), 1, "the card is full");
        assert_eq!(suggest_at_once(6.0, Some(8.0), 12.0), 2);
        assert_eq!(suggest_at_once(9.0, Some(12.0), 9.0), 1, "the CPU is full");
        assert_eq!(suggest_at_once(6.0, None, 12.0), 1, "no memory for two");
    }

    #[test]
    fn a_trial_clip_fits_in_the_file() {
        let clip = Look::Clip { x: 0.5, y: 0.5 };
        assert_eq!(trial_clip(1000, 0.5, Look::Frame), (500, 13));
        assert_eq!(trial_clip(1000, 1.0, Look::Frame), (987, 13));
        assert_eq!(trial_clip(1000, 1.0, clip), (952, 48));
        assert_eq!(trial_clip(5, 0.5, clip), (0, 48));
    }

    #[test]
    fn the_part_shown_stays_in_the_picture() {
        assert_eq!(window((3840, 2160), 0.5, 0.5), (1280, 720, 1280, 720));
        assert_eq!(window((3840, 2160), 0.0, 1.0), (0, 1440, 1280, 720));
        assert_eq!(window((1440, 1080), 1.0, 0.5), (160, 180, 1280, 720));
        assert_eq!(window((640, 480), 0.9, 0.9), (0, 0, 640, 480));
    }

    #[test]
    fn reads_scores() {
        let log = "[Parsed_xpsnr_9] XPSNR  y: 41.3811  u: 45.0  v: 46.1  (minimum: 41.3811)\n\
                   [Parsed_libvmaf_8] VMAF score: 93.482101\n";
        assert_eq!(
            score_from(log),
            Some(Score {
                vmaf: 93.482101,
                xpsnr: 41.3811
            })
        );
        assert_eq!(score_from("Conversion failed!"), None);
    }
}
