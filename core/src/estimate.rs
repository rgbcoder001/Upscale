//! How long a job will take and how big its file gets, before it starts. The best guess is what
//! finished jobs did on this computer (`history.json`); until there are some, the time comes from
//! the speed test. A file's size depends on the picture, so there is none until a file like it
//! has been encoded here.

use serde::{Deserialize, Serialize};

use crate::batch::Batch;
use crate::plan::{FilePlan, Route};
use crate::queue::AppSettings;
use crate::trials::SpeedReport;

/// Finished jobs kept.
const KEEP: usize = 300;
/// The latest jobs of a kind that count.
const RECENT: usize = 9;
/// Files of other shows needed before they say something about size.
const OTHERS: usize = 3;
/// A job shorter than this is mostly start-up, and says little about longer ones.
const WORTH_TIMING: f64 = 180.0;
const PIXELS_4K: f64 = 3840.0 * 2160.0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Estimate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
}

/// What decides a job's speed and size, and how much of it there is.
#[derive(Debug, Clone, PartialEq)]
pub struct Work {
    /// What does the work, e.g. `topaz prob-4 x1 preset 5`.
    how: String,
    /// What decides the size besides the picture, e.g. `anime-topaz crf 16 2160p`.
    look: String,
    show: String,
    /// Pixels of all output frames.
    pixels: f64,
    preset: i32,
    topaz: bool,
}

/// A finished job.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Past {
    how: String,
    look: String,
    show: String,
    /// Output pixels a second, everything included; `None` when it was paused or picked up
    /// halfway.
    speed: Option<f64>,
    /// Bytes per output pixel.
    density: Option<f64>,
}

/// What `p` asks of this computer; `None` when no video is encoded.
pub fn work(b: &Batch, p: &FilePlan, app: &AppSettings) -> Option<Work> {
    let s = &b.resolved.settings;
    let topaz = p.route == Route::Upscale && p.upscale && s.use_topaz();
    let what = match p.route {
        Route::Skip | Route::Tracks => return None,
        Route::Handbrake => "handbrake".into(),
        Route::Upscale if !p.upscale => format!("av1 x{}", app.parallel_chunks),
        Route::Upscale if topaz => {
            let model = s.topaz_filter.split(':').next().unwrap_or("");
            format!("topaz {model} x{}", app.proteus_at_once)
        }
        Route::Upscale => format!("mlrt {}", b.model_label),
    };
    let src = &p.src;
    let rate = if src.avg_frame_rate > 0.0 {
        src.avg_frame_rate
    } else {
        src.frame_rate
    };
    let kept = if p.ivtc_mode == "decimate" { 0.8 } else { 1.0 };
    let frames = match s.frames {
        0 => src.duration * rate * kept,
        n => n as f64,
    };
    // Which CRF a quality target needs isn't known before the job starts
    let quality = if s.target_vmaf > 0.0 {
        format!("vmaf {}", s.target_vmaf)
    } else {
        format!("crf {}", s.crf)
    };
    let show = crate::watch::show_of(&p.file.path).to_lowercase();
    let pixels = frames * p.out_w as f64 * p.out_h as f64;
    (pixels > 0.0).then(|| Work {
        how: format!("{what} preset {}", s.preset),
        look: format!("{} {quality} {}p", s.content, p.out_h),
        show,
        pixels,
        preset: s.preset,
        topaz,
    })
}

fn median(mut v: Vec<f64>) -> Option<f64> {
    v.truncate(RECENT);
    v.sort_by(f64::total_cmp);
    (!v.is_empty()).then(|| (v[(v.len() - 1) / 2] + v[v.len() / 2]) / 2.0)
}

/// 4K frames a second the speed test promises for a Topaz upscale at `preset`.
fn tested(r: &SpeedReport, preset: i32, at_once: u32) -> Option<f64> {
    let of =
        |v: &[crate::trials::PresetSpeed]| v.iter().find(|s| s.preset == preset).map(|s| s.fps);
    match (at_once, r.proteus_two) {
        (2, Some(two)) => Some(two.min(of(&r.av1)?)),
        _ => of(&r.both),
    }
}

/// `history` has the latest job last.
pub fn estimate(
    w: &Work,
    history: &[Past],
    test: Option<&SpeedReport>,
    at_once: u32,
) -> Option<Estimate> {
    let past = |same: &dyn Fn(&Past) -> bool, value: &dyn Fn(&Past) -> Option<f64>| {
        let found = history.iter().rev().filter(|h| same(h));
        found.filter_map(value).collect::<Vec<f64>>()
    };
    let speed = median(past(&|h| h.how == w.how, &|h| h.speed)).or_else(|| {
        let fps = test
            .filter(|_| w.topaz)
            .and_then(|t| tested(t, w.preset, at_once));
        fps.map(|f| f * PIXELS_4K)
    });
    let density = median(past(&|h| h.look == w.look && h.show == w.show, &|h| {
        h.density
    }))
    .or_else(|| {
        let others = past(&|h| h.look == w.look, &|h| h.density);
        median(others).filter(|_| history.iter().filter(|h| h.look == w.look).count() >= OTHERS)
    });
    let e = Estimate {
        seconds: speed
            .filter(|s| *s > 0.0)
            .map(|s| (w.pixels / s).round() as u64),
        bytes: density.map(|d| (w.pixels * d).round() as u64),
    };
    (e != Estimate::default()).then_some(e)
}

/// Adds a finished job. `seconds` is `None` when they don't say how fast it was.
pub fn remember(history: &mut Vec<Past>, w: &Work, seconds: Option<f64>, bytes: Option<u64>) {
    history.push(Past {
        how: w.how.clone(),
        look: w.look.clone(),
        show: w.show.clone(),
        speed: seconds.filter(|s| *s >= WORTH_TIMING).map(|s| w.pixels / s),
        density: bytes.map(|b| b as f64 / w.pixels),
    });
    let extra = history.len().saturating_sub(KEEP);
    history.drain(..extra);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trials::PresetSpeed;

    /// An episode of 1000 4K frames.
    fn episode(show: &str) -> Work {
        Work {
            how: "topaz model=prob-4 x1 preset 5".into(),
            look: "anime-topaz crf 16 2160p".into(),
            show: show.into(),
            pixels: PIXELS_4K * 1000.0,
            preset: 5,
            topaz: true,
        }
    }

    #[test]
    fn the_speed_test_gives_the_time_until_there_is_history() {
        let test = SpeedReport {
            proteus: Some(5.0),
            proteus_two: Some(8.0),
            av1: vec![PresetSpeed {
                preset: 5,
                fps: 7.0,
            }],
            both: vec![PresetSpeed {
                preset: 5,
                fps: 4.0,
            }],
            ..SpeedReport::default()
        };
        let mut w = episode("a");
        let only = |seconds| {
            Some(Estimate {
                seconds: Some(seconds),
                bytes: None,
            })
        };
        assert_eq!(estimate(&w, &[], Some(&test), 1), only(250));
        assert_eq!(
            estimate(&w, &[], Some(&test), 2),
            only(143),
            "the encoder's 7"
        );
        assert_eq!(estimate(&w, &[], None, 1), None);
        // A quarter of the pixels takes a quarter of the time
        w.pixels /= 4.0;
        assert_eq!(estimate(&w, &[], Some(&test), 1), only(63));
        // Not a preset that was timed, and not another upscaler
        w.preset = 6;
        assert_eq!(estimate(&w, &[], Some(&test), 1), None);
        let other = Work {
            topaz: false,
            ..episode("a")
        };
        assert_eq!(estimate(&other, &[], Some(&test), 1), None);
        // What really happened counts more
        let mut history = Vec::new();
        remember(&mut history, &episode("b"), Some(500.0), None);
        let e = estimate(&episode("a"), &history, Some(&test), 1).unwrap();
        assert_eq!(e.seconds, Some(500));
    }

    #[test]
    fn sizes_come_from_the_same_show_then_from_enough_others() {
        let mut history = Vec::new();
        let size =
            |h: &[Past], show: &str| estimate(&episode(show), h, None, 1).and_then(|e| e.bytes);
        remember(&mut history, &episode("a"), None, Some(1000));
        assert_eq!(size(&history, "a"), Some(1000));
        assert_eq!(size(&history, "b"), None);
        remember(&mut history, &episode("a"), None, Some(3000));
        remember(&mut history, &episode("c"), None, Some(8000));
        assert_eq!(size(&history, "a"), Some(2000));
        assert_eq!(size(&history, "b"), Some(3000));
        let better = Work {
            look: "anime-topaz crf 12 2160p".into(),
            ..episode("a")
        };
        assert_eq!(estimate(&better, &history, None, 1), None);
    }

    #[test]
    fn only_the_latest_jobs_count_and_are_kept() {
        let mut history = Vec::new();
        for i in 0..KEEP + 50 {
            let took = if i < KEEP { 1000.0 } else { 500.0 };
            remember(&mut history, &episode("a"), Some(took), None);
        }
        assert_eq!(history.len(), KEEP);
        let e = estimate(&episode("a"), &history, None, 1).unwrap();
        assert_eq!(e.seconds, Some(500));
        remember(&mut history, &episode("b"), Some(20.0), None);
        assert_eq!(history.last().unwrap().speed, None, "too short to tell");
    }
}
