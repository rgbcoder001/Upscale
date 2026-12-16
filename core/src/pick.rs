//! `AutoPick`: one upscaler per show (a season folder or a movie), picked from what ffprobe
//! says about a couple of its files. Tested on 2026-12-08 against DVD anime, cartoon DVDs, web and
//! VHS rips and old AMVs (see `docs/research/sd-upscaler-selection.md`; show names there and here
//! are made up):
//!
//! - **Clean SD** (a DVD or a good encode of one): Real-ESRGAN + 30% waifu2x. Sharp, keeps the
//!   line colours and some grain. `CleanSdUpscaler` = `proteus` gives these Topaz Proteus
//!   instead: cleaner and softer, for those who prefer that look over faithfulness.
//! - **Low-quality SD** (low bitrate for its codec, or a tiny picture): Topaz Iris. Real-ESRGAN
//!   turns the blur and blocking of these into thick dark outlines with halos; Iris cleans them.
//! - **Above SD (720p and up)**: the profile's own upscaler. Good 720p encodes use as few bits per
//!   pixel as poor SD ones (0.05–0.16 across the library scan), so bitrate can't tell them apart.
//! - **Tape masters** at DVD bitrate (Arena Legends): nothing ffprobe
//!   reports gives them away, so a clean-looking SD show also gets `analyze.py --tape`, which
//!   measures colour detail (dot crawl and colour bleed). Tape-sourced shows go to Iris;
//!   Real-ESRGAN keeps their dot crawl.
//!
//! Known miss: a soft DVD (Iron Brawler, 0.39 bits per pixel, not tape) gets Real-ESRGAN,
//! which draws its lines too heavy where Iris stays faithful.

use crate::probe::SourceInfo;
use crate::settings::{CleanSdUpscaler, Pick};

/// Bits per pixel (in H.264 terms, see [`codec_factor`]) below which a source counts as low
/// quality. Library tests (2026-12-08): Real-ESRGAN looked best on DVD rips at 0.36–2.4 and also
/// on efficient fan encodes at 0.09–0.21 (Sewer Squad 2003, Pirate Recut, Pocket Critters, Shrine Keeper), but drew heavy
/// outlines on soft sources at 0.12–0.14 (Sewer Squad 1987, an AMV). Bitrate can't separate those, and
/// Iris on a good source is only a little less crisp, so below this the safer Iris is used.
pub const LOW_BPP: f64 = 0.27;
/// Pictures shorter than this and narrower than [`SMALL_WIDTH`] are low quality at any bitrate
/// (240p and 360p web video). A cropped widescreen DVD (712x358) is full width, so not small.
pub const LOW_HEIGHT: u32 = 400;
pub const SMALL_WIDTH: u32 = 700;
/// Only SD shows (PAL 576 lines and below) are picked for; taller ones keep the profile's upscaler.
pub const MAX_HEIGHT: u32 = 576;
/// How many files of a show are looked at.
pub const SAMPLES: usize = 2;

/// How many H.264 bits one bit of this codec is worth, roughly.
fn codec_factor(codec: &str) -> f64 {
    match codec.to_ascii_lowercase().as_str() {
        "av1" => 2.0,
        "hevc" | "vp9" => 1.5,
        "h264" | "vc1" => 1.0,
        // MPEG-2 (DVD) and MPEG-4 Part 2 (XviD, DivX)
        _ => 0.8,
    }
}

/// The video's bitrate: the stream's own figure, else 90% of the file's (the rest is audio).
fn video_bits(s: &SourceInfo) -> Option<f64> {
    s.video_bit_rate
        .map(|b| b as f64)
        .or(s.format_bit_rate.map(|b| b as f64 * 0.9))
        .filter(|b| *b > 0.0)
}

/// Bits per pixel per frame, in H.264 terms.
pub fn bits_per_pixel(s: &SourceInfo) -> Option<f64> {
    let fps = if s.avg_frame_rate > 0.0 {
        s.avg_frame_rate
    } else {
        s.frame_rate
    };
    let pixels = s.width as f64 * s.height as f64 * fps;
    (pixels > 0.0).then_some(())?;
    Some(video_bits(s)? / pixels * codec_factor(&s.codec))
}

/// Why one file is low quality, or `None` when it looks clean.
fn low_quality(s: &SourceInfo) -> Option<String> {
    if s.height < LOW_HEIGHT && s.width < SMALL_WIDTH {
        return Some(format!("{}x{} picture", s.width, s.height));
    }
    match bits_per_pixel(s) {
        Some(bpp) if bpp < LOW_BPP => Some(format!("low bitrate ({bpp:.2} bits per pixel)")),
        _ => None,
    }
}

/// The pick for a show from a few of its files, with the reason for the plan. `clean` is what a
/// clean SD show gets. `vs_mlrt` is whether Real-ESRGAN can run here (Windows); without it a
/// clean show meant for Real-ESRGAN keeps the profile's upscaler.
pub fn pick(samples: &[SourceInfo], clean: CleanSdUpscaler, vs_mlrt: bool) -> (Pick, String) {
    if samples.is_empty() {
        return (Pick::Profile, "no files to measure".into());
    }
    let mut heights: Vec<u32> = samples.iter().map(|s| s.height).collect();
    heights.sort_unstable();
    let tallest = heights[heights.len() - 1];
    if heights[0] > MAX_HEIGHT {
        return (
            Pick::Profile,
            format!("{tallest}p source (above SD): the profile's upscaler"),
        );
    }
    let low: Vec<String> = samples.iter().filter_map(low_quality).collect();
    let desc = describe(&samples[0]);
    // Ties go to Iris: it is also fine on clean sources, Real-ESRGAN is not on poor ones
    if low.len() * 2 >= samples.len() {
        return (
            Pick::Iris,
            format!(
                "low-quality source, {}: {}x{} {}",
                low[0], samples[0].width, samples[0].height, samples[0].codec
            ),
        );
    }
    if clean == CleanSdUpscaler::Proteus {
        (Pick::Proteus, format!("clean source: {desc}"))
    } else if vs_mlrt {
        (Pick::Esrgan, format!("clean source: {desc}"))
    } else {
        (
            Pick::Profile,
            format!("clean source: {desc}; Real-ESRGAN needs Windows, so the profile's upscaler"),
        )
    }
}

fn describe(s: &SourceInfo) -> String {
    let bpp = bits_per_pixel(s)
        .map(|b| format!(", {b:.2} bits per pixel"))
        .unwrap_or_default();
    format!("{}x{} {}{bpp}", s.width, s.height, s.codec)
}

/// `analyze.py --tape` for one file: chroma edge strength over luma's, and whether that is above
/// its tape threshold (0.52; tested: a tape master 0.58–0.75, 33 other sources 0.17–0.44).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tape {
    pub chroma: f64,
    pub tape: bool,
}

/// All samples at SD (where the pick is made from the picture at all).
pub fn is_sd(samples: &[SourceInfo]) -> bool {
    !samples.is_empty() && samples.iter().all(|s| s.height <= MAX_HEIGHT)
}

/// Why the show is a tape master, when at least half the measured files look like one.
pub fn tape_reason(measured: &[Tape]) -> Option<String> {
    let tape: Vec<&Tape> = measured.iter().filter(|t| t.tape).collect();
    (!tape.is_empty() && tape.len() * 2 >= measured.len()).then(|| {
        format!(
            "tape-sourced picture (colour detail {:.2}, dot crawl or colour bleed)",
            tape[0].chroma
        )
    })
}

/// Which files to look at: the ones a third and two thirds of the way in (episode 1 is often
/// a pilot or a different master), or the only one.
pub fn sample_indices(n: usize) -> Vec<usize> {
    match n {
        0 => Vec::new(),
        1 => vec![0],
        _ => {
            let mut v: Vec<usize> = (1..=SAMPLES).map(|k| n * k / (SAMPLES + 1)).collect();
            v.dedup();
            v
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const E: CleanSdUpscaler = CleanSdUpscaler::Esrgan;
    const P: CleanSdUpscaler = CleanSdUpscaler::Proteus;

    fn src(
        codec: &str,
        w: u32,
        h: u32,
        fps: f64,
        video: Option<u64>,
        format: Option<u64>,
    ) -> SourceInfo {
        SourceInfo {
            codec: codec.into(),
            width: w,
            height: h,
            frame_rate: fps,
            avg_frame_rate: fps,
            video_bit_rate: video,
            format_bit_rate: format,
            ..Default::default()
        }
    }

    // The test library (2026-12-08), as ffprobe reported it
    fn thunder_saga_z() -> SourceInfo {
        src("h264", 708, 480, 23.976, Some(19_201_233), None)
    }
    fn twin_fist() -> SourceInfo {
        // AV1 in MKV: no stream bitrate, only the file's
        src("av1", 710, 480, 29.97, None, Some(3_173_864))
    }
    fn night_hunter() -> SourceInfo {
        src("h264", 720, 480, 29.97, Some(4_204_900), None)
    }
    fn sewer_squad_87() -> SourceInfo {
        src("h264", 640, 480, 23.976, Some(858_162), None)
    }
    fn arena_movie() -> SourceInfo {
        src("h264", 1280, 720, 29.97, Some(1_458_847), None)
    }
    fn amv() -> SourceInfo {
        src("h264", 720, 480, 29.97, Some(1_488_188), None)
    }
    fn amv_240p() -> SourceInfo {
        src("h264", 360, 240, 29.97, Some(607_666), None)
    }

    #[test]
    fn clean_dvds_get_esrgan() {
        for s in [thunder_saga_z(), twin_fist(), night_hunter()] {
            let (p, why) = pick(&[s.clone(), s], E, true);
            assert_eq!(p, Pick::Esrgan, "{why}");
            assert!(why.starts_with("clean source"), "{why}");
        }
    }

    #[test]
    fn clean_dvds_get_proteus_when_preferred() {
        for s in [thunder_saga_z(), twin_fist(), night_hunter()] {
            let (p, why) = pick(&[s.clone(), s], P, true);
            assert_eq!(p, Pick::Proteus, "{why}");
            assert!(why.starts_with("clean source"), "{why}");
        }
        // Also where Real-ESRGAN can't run (Mac)
        assert_eq!(pick(&[thunder_saga_z()], P, false).0, Pick::Proteus);
        // A cropped widescreen DVD is clean SD too
        let iron_brawler = src("hevc", 712, 358, 29.97, Some(2_000_000), None);
        assert_eq!(pick(&[iron_brawler], P, true).0, Pick::Proteus);
    }

    #[test]
    fn the_clean_sd_preference_leaves_the_other_branches_alone() {
        for clean in [E, P] {
            for s in [sewer_squad_87(), amv(), amv_240p()] {
                assert_eq!(pick(&[s], clean, true).0, Pick::Iris);
            }
            assert_eq!(pick(&[arena_movie()], clean, true).0, Pick::Profile);
            assert_eq!(
                pick(&[thunder_saga_z(), sewer_squad_87()], clean, true).0,
                Pick::Iris
            );
            assert_eq!(pick(&[], clean, true).0, Pick::Profile);
        }
    }

    #[test]
    fn poor_sources_get_iris() {
        for s in [sewer_squad_87(), amv(), amv_240p()] {
            let (p, why) = pick(&[s], E, true);
            assert_eq!(p, Pick::Iris, "{why}");
        }
        assert!(pick(&[amv_240p()], E, true).1.contains("360x240 picture"));
        assert!(
            pick(&[sewer_squad_87()], E, true)
                .1
                .contains("low bitrate (0.12")
        );
    }

    #[test]
    fn hd_and_mac_keep_the_profile() {
        let hd = src("hevc", 1912, 1072, 23.976, None, Some(1_680_000));
        assert_eq!(pick(&[hd], E, true).0, Pick::Profile);
        // 720p: bitrate can't tell a poor source (a VHS capture) from a good encode
        assert_eq!(pick(&[arena_movie()], E, true).0, Pick::Profile);
        // A cropped widescreen DVD is full width: judged by its bitrate, not its height
        let iron_brawler = src("hevc", 712, 358, 29.97, Some(2_000_000), None);
        assert_eq!(pick(&[iron_brawler], E, true).0, Pick::Esrgan);
        // Without vs-mlrt a clean show keeps Topaz; a poor one still gets Iris
        assert_eq!(pick(&[thunder_saga_z()], E, false).0, Pick::Profile);
        assert_eq!(pick(&[sewer_squad_87()], E, false).0, Pick::Iris);
        assert_eq!(pick(&[], E, true).0, Pick::Profile);
    }

    #[test]
    fn a_split_show_goes_to_iris() {
        assert_eq!(
            pick(&[thunder_saga_z(), sewer_squad_87()], E, true).0,
            Pick::Iris
        );
    }

    #[test]
    fn tape_masters() {
        let t = |chroma: f64| Tape {
            chroma,
            tape: chroma > 0.52,
        };
        // Arena Legends, and Thunder Saga Z's grain (no tape)
        assert!(
            tape_reason(&[t(0.65), t(0.68)])
                .unwrap()
                .contains("colour detail 0.65")
        );
        assert_eq!(tape_reason(&[t(0.28), t(0.30)]), None);
        assert!(
            tape_reason(&[t(0.28), t(0.60)]).is_some(),
            "a tie goes to Iris"
        );
        assert_eq!(tape_reason(&[]), None);
        assert!(is_sd(&[thunder_saga_z()]) && !is_sd(&[arena_movie()]) && !is_sd(&[]));
    }

    #[test]
    fn samples_a_third_and_two_thirds_in() {
        assert_eq!(sample_indices(0), Vec::<usize>::new());
        assert_eq!(sample_indices(1), vec![0]);
        assert_eq!(sample_indices(2), vec![0, 1]);
        assert_eq!(sample_indices(26), vec![8, 17]);
    }
}
