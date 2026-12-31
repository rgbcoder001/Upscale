//! Picture check: small copies of a few frames of an encode are compared with the same frames of
//! its source. The frame count can't see a picture that is black, garbled or the wrong colour,
//! and the original may be deleted once a file passes its checks.

use std::ffi::OsString;
use std::path::Path;

use crate::analyze::Crop;

/// Frames are compared at this size, where an upscale and its source look the same.
pub const W: usize = 64;
pub const H: usize = 36;
/// RGB bytes of the two pictures side by side.
pub const PAIR_BYTES: usize = 2 * W * H * 3;

/// One frame is looked at for about this many seconds of video.
const EVERY_SECS: f64 = 60.0;
const MAX_SAMPLES: u64 = 24;
/// Seconds to the frames looked at when a sample differs: a cut a frame early is not a fault.
const NEARBY_SECS: f64 = 0.5;

/// Average difference per colour value (0-255) no upscale or encode comes near.
const MAX_DIFF: f64 = 30.0;
/// When most samples are off by this much, the colours of the whole video are wrong. Good encodes
/// measured 0.2 to 2.9; one converted from BT.601 to BT.709 a second time, 7 to 9.
const MAX_TYPICAL_DIFF: f64 = 6.0;
/// How alike the brightness patterns must be, in a frame that has a pattern at all.
const MIN_LIKENESS: f64 = 0.5;
const PATTERN: f64 = 4.0;

/// Frames to compare in a video of `frames`, spread evenly and away from both ends.
pub fn sample_frames(frames: u64, fps: f64) -> Vec<u64> {
    if frames == 0 {
        return Vec::new();
    }
    let n = ((frames as f64 / fps.max(1.0) / EVERY_SECS).round() as u64)
        .clamp(3, MAX_SAMPLES)
        .min(frames);
    (0..n).map(|i| (2 * i + 1) * frames / (2 * n)).collect()
}

/// The frames either side of `frame` that decide whether a difference is real.
pub fn nearby(frame: u64, frames: u64, fps: f64) -> [u64; 2] {
    let step = (fps * NEARBY_SECS).round().max(1.0) as u64;
    [
        frame.saturating_sub(step),
        (frame + step).min(frames.saturating_sub(1)),
    ]
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Likeness {
    /// Average difference per colour value, 0-255.
    pub diff: f64,
    /// Correlation of the brightness, -1 to 1; `None` when the source frame is nearly flat.
    pub pattern: Option<f64>,
}

impl Likeness {
    pub fn is_bad(self) -> bool {
        self.diff > MAX_DIFF || self.pattern.is_some_and(|p| p < MIN_LIKENESS)
    }
}

/// Compares the two halves of a [`pair_filter`] picture. `None` when it isn't a whole one.
pub fn compare(pair: &[u8]) -> Option<Likeness> {
    if pair.len() < PAIR_BYTES {
        return None;
    }
    let (mut diff, mut a, mut b) = (0.0, Vec::new(), Vec::new());
    let luma = |p: &[u8]| 0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64;
    for row in pair[..PAIR_BYTES].chunks(2 * W * 3) {
        let (left, right) = row.split_at(W * 3);
        for (l, r) in left.iter().zip(right) {
            diff += (*l as f64 - *r as f64).abs();
        }
        a.extend(left.chunks(3).map(luma));
        b.extend(right.chunks(3).map(luma));
    }
    let n = a.len() as f64;
    let mean = |v: &[f64]| v.iter().sum::<f64>() / n;
    let (ma, mb) = (mean(&a), mean(&b));
    let (mut aa, mut bb, mut ab) = (0.0, 0.0, 0.0);
    for (x, y) in a.iter().zip(&b) {
        aa += (x - ma).powi(2);
        bb += (y - mb).powi(2);
        ab += (x - ma) * (y - mb);
    }
    let pattern =
        ((aa / n).sqrt() > PATTERN).then(|| if bb > 0.0 { ab / (aa * bb).sqrt() } else { 0.0 });
    Some(Likeness {
        diff: diff / (3.0 * n),
        pattern,
    })
}

/// Whether the usual difference over all samples says the colours of the whole video are off.
pub fn colours_off(samples: &[Likeness]) -> bool {
    let mut d: Vec<f64> = samples.iter().map(|s| s.diff).collect();
    d.sort_by(f64::total_cmp);
    d.get(d.len() / 2).is_some_and(|m| *m > MAX_TYPICAL_DIFF)
}

/// Both inputs scaled down and put side by side. The same matrix is named for both, so the
/// stored values are compared whatever their tags say.
fn pair_filter(crop: &str) -> String {
    let small = format!("scale={W}:{H}:flags=area:in_color_matrix=bt709:in_range=tv,setsar=1");
    format!(
        "[0:v:0]{crop}{small},format=rgb24[a];[1:v:0]{small},format=rgb24[b];[a][b]hstack=inputs=2"
    )
}

fn finish(mut a: Vec<OsString>, crop: &str) -> Vec<OsString> {
    a.extend(
        ["-filter_complex", &pair_filter(crop), "-frames:v", "1"]
            .into_iter()
            .chain(["-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
            .map(OsString::from),
    );
    a
}

fn start() -> Vec<OsString> {
    ["-v", "error"].map(OsString::from).into()
}

fn seek(a: &mut Vec<OsString>, secs: f64, file: &Path) {
    a.extend(["-ss".into(), format!("{secs:.4}").into(), "-i".into()]);
    a.push(file.into());
}

/// ffmpeg: the source frame as y4m on stdin, against `encoded` at `secs`.
pub fn stdin_args(encoded: &Path, secs: f64) -> Vec<OsString> {
    let mut a = start();
    a.extend(["-f", "yuv4mpegpipe", "-i", "-"].map(OsString::from));
    seek(&mut a, secs, encoded);
    finish(a, "")
}

/// ffmpeg: `source` at `source_secs` (cropped as the encode was) against `encoded` at `secs`.
pub fn file_args(
    source: &Path,
    source_secs: f64,
    crop: Option<Crop>,
    encoded: &Path,
    secs: f64,
) -> Vec<OsString> {
    let mut a = start();
    seek(&mut a, source_secs, source);
    seek(&mut a, secs, encoded);
    let crop = crop.map_or(String::new(), |c| {
        format!("crop=iw-{}:ih-{}:{}:{},", c.l + c.r, c.t + c.b, c.l, c.t)
    });
    finish(a, &crop)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A side-by-side picture from a function of x and y for each half.
    fn pair(l: impl Fn(usize, usize) -> [u8; 3], r: impl Fn(usize, usize) -> [u8; 3]) -> Vec<u8> {
        let mut v = Vec::new();
        for y in 0..H {
            (0..W).for_each(|x| v.extend(l(x, y)));
            (0..W).for_each(|x| v.extend(r(x, y)));
        }
        v
    }
    fn scene(x: usize, y: usize) -> [u8; 3] {
        [(x * 3) as u8, (y * 6) as u8, ((x + y) * 2) as u8]
    }

    #[test]
    fn the_same_picture_passes() {
        let l = compare(&pair(scene, |x, y| {
            scene(x, y).map(|v| v.saturating_add(3))
        }))
        .unwrap();
        assert!(!l.is_bad() && l.diff < 4.0, "{l:?}");
        assert!(!colours_off(&[l]));
    }

    #[test]
    fn black_garbled_and_flat_pictures_fail() {
        assert!(compare(&pair(scene, |_, _| [0; 3])).unwrap().is_bad());
        assert!(
            compare(&pair(scene, |x, y| scene(W - 1 - x, H - 1 - y)))
                .unwrap()
                .is_bad()
        );
        // A dark scene differs little from black, but its shapes are gone
        let dark = |x: usize, y: usize| scene(x, y).map(|v| v / 8);
        let l = compare(&pair(dark, |_, _| [0; 3])).unwrap();
        assert!(l.diff < MAX_DIFF && l.is_bad(), "{l:?}");
    }

    #[test]
    fn a_flat_source_frame_has_no_shapes_to_lose() {
        let l = compare(&pair(|_, _| [0; 3], |_, _| [1; 3])).unwrap();
        assert_eq!(l.pattern, None);
        assert!(!l.is_bad());
    }

    #[test]
    fn colours_that_are_off_everywhere_are_noticed() {
        let swapped = compare(&pair(scene, |x, y| {
            let [r, g, b] = scene(x, y);
            [b, g, r]
        }))
        .unwrap();
        let fine = compare(&pair(scene, scene)).unwrap();
        assert!(colours_off(&[swapped, swapped, fine]));
        assert!(!colours_off(&[swapped, fine, fine]));
        assert!(!colours_off(&[]));
    }

    #[test]
    fn a_short_picture_is_not_judged() {
        assert_eq!(compare(&[0; 10]), None);
    }

    #[test]
    fn samples_are_spread_over_the_video() {
        assert_eq!(sample_frames(720, 24.0), [120, 360, 600]);
        assert_eq!(sample_frames(24 * 240, 24.0).len(), 4);
        assert_eq!(sample_frames(24 * 7200, 24.0).len(), MAX_SAMPLES as usize);
        assert_eq!(sample_frames(1, 24.0), [0]);
        assert!(sample_frames(0, 24.0).is_empty());
        assert_eq!(nearby(5, 10, 24.0), [0, 9]);
        assert_eq!(nearby(100, 1000, 24.0), [88, 112]);
    }
}
