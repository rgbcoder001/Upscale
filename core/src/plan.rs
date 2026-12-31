//! Every decision made before encoding a file (`Get-FileProfile`, `Get-CropArg`, `Get-CropLabel`).

use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

use crate::analyze::{Analyzer, Crop};
use crate::color::{VideoColor, video_color};
use crate::files::VideoFile;
use crate::probe::SourceInfo;
use crate::settings::{Analysis, CropMode, IvtcSetting, Model, Resolved};
use crate::tracks::TrackPlan;
use crate::util::round_even;

static SAR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[1-9]\d*:[1-9]\d*$").expect("valid regex"));

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Route {
    /// Source below the target height: upscale (vs-mlrt or Topaz) and encode.
    Upscale,
    /// Source at the target height and not AV1, or HDR at any size: encode only at the source
    /// size with HandBrake (keeps HDR10/HDR10+/DV; black bars cropped).
    Handbrake,
    /// Tracks only: the video is copied as it is; audio and subtitles are redone.
    Tracks,
    /// Already AV1 at the target height.
    Skip,
}

/// The widest upscale for a target height: 16:9 (3840 for 2160).
pub fn max_width(height: u32) -> u32 {
    (round_even(height as f64 * 16.0 / 9.0 / 2.0) * 2) as u32
}

/// Upscale size for a cropped picture `display_w` wide (sample aspect ratio applied) and
/// `h` tall: the target height, unless that makes it wider than 16:9, when it is fitted to
/// the full width instead. A 2.39:1 film cropped to 1920x804 becomes 3840x1608, not
/// 5158x2160, which is past AV1 level 5.1 and too big for most TVs and streaming boxes to
/// play. Matches `upscale.vpy`.
pub fn upscale_size(display_w: f64, h: u32, height: u32) -> (u32, u32) {
    let w = (round_even(display_w * height as f64 / h as f64 / 2.0) * 2).max(0) as u32;
    let max_w = max_width(height);
    if w <= max_w {
        return (w, height);
    }
    let fitted = (round_even(h as f64 * max_w as f64 / display_w / 2.0) * 2).max(2) as u32;
    (max_w, fitted)
}

/// Descale settings for the native-resolution step (`native_height` 0 = off).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Native {
    pub height: u32,
    pub width: u32,
    pub kernel: String,
    pub b: f64,
    pub c: f64,
    pub taps: u32,
    /// Shown in the plan, e.g. `bicubic_catrom`.
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilePlan {
    pub file: VideoFile,
    pub src: SourceInfo,
    pub route: Route,
    /// On the upscale route: false = encode at the cropped source size (Anime AV1).
    pub upscale: bool,
    /// Why a 4K file is skipped or encoded only.
    pub note: String,
    pub matrix_in: String,
    pub sar: String,
    /// `off`, `decimate` (NTSC) or `match` (PAL).
    pub ivtc_mode: String,
    pub ivtc_note: String,
    pub field_order: String,
    pub crop: Option<Crop>,
    pub auto_noise: bool,
    pub auto_native: bool,
    /// `analyze.py` result (milestone 1B).
    pub analysis: Option<serde_json::Value>,
    pub noise: i32,
    pub noise_note: String,
    pub native: Native,
    pub native_note: String,
    pub out_w: u32,
    pub out_h: u32,
    /// First frame of a test clip.
    pub start: i64,
    pub tracks: Option<TrackPlan>,
}

impl FilePlan {
    /// The colour the upscale route's encode is tagged with: the source's own HDR, else BT.709.
    pub fn color(&self) -> VideoColor {
        video_color(&self.src, is_hdr(&self.src))
    }

    /// `L,R,T,B` for `analyze.py --crop`.
    pub fn crop_arg(&self) -> String {
        let c = self.crop.unwrap_or_default();
        format!("{},{},{},{}", c.l, c.r, c.t, c.b)
    }

    /// `pillarbox L240 R240 T0 B0 -> 1440x1080`, or `none`.
    pub fn crop_label(&self) -> String {
        let Some(c) = self.crop else {
            return "none".into();
        };
        let kind = if c.l + c.r > 0 && c.t + c.b == 0 {
            "pillarbox"
        } else if c.t + c.b > 0 && c.l + c.r == 0 {
            "letterbox"
        } else {
            "borders"
        };
        let w = self.src.width.saturating_sub(c.l + c.r);
        let h = self.src.height.saturating_sub(c.t + c.b);
        format!("{kind} L{} R{} T{} B{} -> {w}x{h}", c.l, c.r, c.t, c.b)
    }

    /// mkvmerge display size for an encode that keeps non-square pixels (no upscale, SAR not
    /// 1:1, e.g. anamorphic DVDs); an upscale already applies the SAR in the output width.
    pub fn display_dimensions(&self) -> Option<(u32, u32)> {
        if self.route != Route::Upscale || self.upscale {
            return None;
        }
        let (n, d) = self.sar.split_once(':')?;
        let (n, d) = (n.parse::<f64>().ok()?, d.parse::<f64>().ok()?);
        if n == d || d == 0.0 {
            return None;
        }
        let w = (round_even(self.out_w as f64 * n / d / 2.0) * 2).max(2) as u32;
        Some((w, self.out_h))
    }
}

/// HDR that can be upscaled: a PQ or HLG picture. Topaz only sees code values, so its output
/// keeps the source's HDR curve and colours. The scene-by-scene metadata of Dolby Vision and
/// HDR10+ is carried around the upscaler ([`crate::hdr`]), which needs HEVC and tools there is
/// no private download of on macOS. Dolby Vision profile 5 has its own colours, which an
/// upscaler would get wrong, so it keeps its own size.
pub fn upscalable_hdr(src: &SourceInfo) -> bool {
    let curve = is_curve(src);
    match (src.dv_profile, src.hdr10_plus) {
        (None, false) => curve,
        (None | Some(7 | 8), _) => {
            curve && src.codec.eq_ignore_ascii_case("hevc") && !cfg!(target_os = "macos")
        }
        _ => false,
    }
}

fn is_curve(src: &SourceInfo) -> bool {
    let transfer = src.transfer.as_deref().unwrap_or_default();
    ["smpte2084", "arib-std-b67"]
        .iter()
        .any(|t| transfer.eq_ignore_ascii_case(t))
}

/// PQ (HDR10, HDR10+, Dolby Vision) or HLG. HDR below the target height is upscaled only by
/// Topaz, and only when it's [`upscalable_hdr`]; the rest is encoded at its own size with
/// HandBrake.
pub fn is_hdr(src: &SourceInfo) -> bool {
    src.dv_profile.is_some() || src.hdr10_plus || is_curve(src)
}

fn is_ntsc(fps: f64) -> bool {
    (fps - 29.97).abs() < 0.05
}

fn is_pal(fps: f64) -> bool {
    (fps - 25.0).abs() < 0.05
}

/// Plans one file. `model` is the resolved upscaler model (ignored on the Topaz route).
pub fn plan_file(
    r: &Resolved,
    model: Model,
    file: VideoFile,
    src: SourceInfo,
    analyzer: &dyn Analyzer,
) -> FilePlan {
    let s = &r.settings;
    let use_topaz = s.use_topaz();
    let target_h = s.target_height(src.height);
    let (frames, duration) = (s.frames as f64, src.duration);
    let middle = |fps: f64| round_even((duration * fps / 2.0 - frames / 2.0).max(0.0));

    let mut p = FilePlan {
        file,
        route: Route::Upscale,
        upscale: s.upscales(),
        note: String::new(),
        matrix_in: "709".into(),
        sar: "1:1".into(),
        ivtc_mode: "off".into(),
        ivtc_note: String::new(),
        field_order: "tff".into(),
        crop: None,
        auto_noise: false,
        auto_native: false,
        analysis: None,
        noise: s.noise,
        noise_note: "default".into(),
        native: Native {
            height: s.native_height,
            width: 0,
            kernel: s.native_kernel.clone(),
            b: s.native_b,
            c: s.native_c,
            taps: s.native_taps,
            name: s.native_kernel.clone(),
        },
        native_note: if s.native_height > 0 {
            "set by you"
        } else {
            "off"
        }
        .into(),
        out_w: 0,
        out_h: target_h,
        start: s.start,
        tracks: None,
        src,
    };
    // Test clip in the middle of the episode when Start is -1
    if s.start < 0 {
        p.start = middle(p.src.frame_rate);
    }

    let src = &p.src;
    if s.tracks_only {
        p.route = Route::Tracks;
        p.out_w = src.width;
        p.out_h = src.height;
        p.note = format!("{}p {}", src.height, src.codec);
        return p;
    }
    let hdr_below = is_hdr(src)
        && src.height < target_h
        && !(s.upscales() && s.use_topaz() && upscalable_hdr(src));
    if src.height >= target_h || s.handbrake_always() || hdr_below {
        let mut label = video_color(src, true).label.to_string();
        if let Some(dv) = src.dv_profile {
            label.push_str(&format!(" + Dolby Vision {dv}"));
        }
        if src.hdr10_plus {
            label.push_str(" + HDR10+");
        }
        if src.codec.eq_ignore_ascii_case("av1") {
            p.route = Route::Skip;
            p.note = format!("already {}p AV1", src.height);
        } else {
            p.route = Route::Handbrake;
            p.note = format!("{}p {} {label}", src.height, src.codec);
            if hdr_below && !s.handbrake_always() {
                p.note
                    .push_str(", HDR kept at its own size instead of upscaling");
            }
            if s.crop == CropMode::Auto {
                p.crop = analyzer.black_borders(&p.file.path, src);
            }
            let c = p.crop.unwrap_or_default();
            p.out_w = src.width.saturating_sub(c.l + c.r);
            p.out_h = src.height.saturating_sub(c.t + c.b);
        }
        return p;
    }

    p.matrix_in = if is_hdr(src) {
        // "Already right": the script then passes HDR values through as they are
        "709".into()
    } else if !s.matrix.is_empty() {
        s.matrix.clone()
    } else {
        match src.matrix.as_deref().map(str::to_lowercase).as_deref() {
            Some("bt709") => "709".into(),
            Some("smpte170m") => "170m".into(),
            Some("bt470bg") => "470bg".into(),
            _ if src.height < 720 => "170m".into(),
            _ => "709".into(),
        }
    };
    p.sar = match src.sar.as_deref() {
        Some(sar) if SAR.is_match(sar) => sar.to_string(),
        _ => "1:1".into(),
    };
    let flagged = src
        .field_order
        .as_deref()
        .map(str::to_lowercase)
        .unwrap_or_default();
    let mut interlaced = matches!(flagged.as_str(), "tt" | "bb" | "tb" | "bt");
    p.field_order = if matches!(flagged.as_str(), "bb" | "bt") {
        "bff"
    } else {
        "tff"
    }
    .into();
    p.ivtc_note = if interlaced {
        format!("flagged {}", src.field_order.as_deref().unwrap_or(""))
    } else {
        "progressive".into()
    };
    let ntsc = is_ntsc(src.frame_rate);
    let pal = is_pal(src.frame_rate);
    // Only 29.97 / 25 fps material can be telecined or interlaced anime; check the picture
    if s.ivtc == IvtcSetting::Auto
        && !interlaced
        && (ntsc || pal)
        && let Some(det) = analyzer.interlace(&p.file.path, src)
    {
        p.ivtc_note = format!("flagged progressive; {}", det.detail);
        if det.interlaced {
            interlaced = true;
            p.field_order = det.field.into();
        }
    }
    let ntsc_mode = if ntsc { "decimate" } else { "match" };
    p.ivtc_mode = match s.ivtc {
        IvtcSetting::Off => "off",
        IvtcSetting::On => ntsc_mode,
        IvtcSetting::Auto if interlaced => ntsc_mode,
        IvtcSetting::Auto => "off",
    }
    .into();

    if s.crop == CropMode::Auto {
        p.crop = analyzer.black_borders(&p.file.path, src);
    }
    let c = p.crop.unwrap_or_default();
    let cw = src.width.saturating_sub(c.l + c.r) as f64;
    let ch = src.height.saturating_sub(c.t + c.b);
    let (sar_n, sar_d) = p.sar.split_once(':').expect("validated SAR");
    let sar = sar_n.parse::<f64>().unwrap_or(1.0) / sar_d.parse::<f64>().unwrap_or(1.0);
    if !p.upscale {
        // Encode at the cropped size; non-square pixels stay and are tagged at the mux
        p.out_w = cw as u32;
        p.out_h = ch;
    } else if ch > 0 {
        (p.out_w, p.out_h) = upscale_size(cw * sar, ch, target_h);
    }

    // After decimation there are 4 frames for every 5 in the source
    if s.start < 0 && p.ivtc_mode == "decimate" {
        p.start = middle(src.frame_rate * 0.8);
    }

    // Topaz does its own denoise and works from the full frame: no analysis on that route,
    // nor without an upscale (denoise and native resolution only feed vs-mlrt)
    let analysing = s.analysis != Analysis::Off && !use_topaz && p.upscale;
    p.auto_noise = analysing && model == Model::Cugan && !r.is_explicit("Noise");
    // Native-resolution detection only makes sense for progressive 1080p (anime Blu-rays)
    p.auto_native = analysing
        && !r.is_explicit("NativeHeight")
        && ch >= 700
        && (1000..=1100).contains(&src.height)
        && p.ivtc_mode == "off";
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyze::{InterlaceDetect, NoAnalysis};
    use crate::settings::resolve;
    use serde_json::{Value, json};
    use std::path::{Path, PathBuf};

    /// The vs-mlrt anime profile unless the test picks another one.
    fn resolved(opts: Value) -> Resolved {
        let mut opts = opts.as_object().cloned().unwrap_or_default();
        opts.entry("Content").or_insert(json!("anime"));
        resolve(&opts, &[]).unwrap()
    }

    fn file() -> VideoFile {
        VideoFile {
            path: PathBuf::from("ep.mkv"),
            name: "ep.mkv".into(),
            size: 10,
            mtime_ticks: 0,
        }
    }

    fn src(w: u32, h: u32, codec: &str, fps: f64) -> SourceInfo {
        SourceInfo {
            codec: codec.into(),
            width: w,
            height: h,
            sar: Some("1:1".into()),
            field_order: Some("progressive".into()),
            frame_rate: fps,
            duration: 1440.0,
            ..SourceInfo::default()
        }
    }

    struct Fixed(Option<Crop>, Option<InterlaceDetect>);
    impl Analyzer for Fixed {
        fn black_borders(&self, _: &Path, _: &SourceInfo) -> Option<Crop> {
            self.0
        }
        fn interlace(&self, _: &Path, _: &SourceInfo) -> Option<InterlaceDetect> {
            self.1.clone()
        }
    }

    #[test]
    fn bluray_1080p_upscales_with_analysis() {
        let p = plan_file(
            &resolved(json!({})),
            Model::Cugan,
            file(),
            src(1920, 1080, "h264", 23.976),
            &NoAnalysis,
        );
        assert_eq!(p.route, Route::Upscale);
        assert_eq!((p.out_w, p.out_h), (3840, 2160));
        assert_eq!(
            (
                p.matrix_in.as_str(),
                p.ivtc_mode.as_str(),
                p.ivtc_note.as_str()
            ),
            ("709", "off", "progressive")
        );
        assert!(p.auto_noise && p.auto_native);
        assert_eq!(p.crop_label(), "none");
        assert_eq!(p.native_note, "off");
    }

    #[test]
    fn scope_films_fit_the_4k_width() {
        let letterbox = Crop {
            l: 0,
            r: 0,
            t: 138,
            b: 138,
        };
        let p = plan_file(
            &resolved(json!({})),
            Model::Cugan,
            file(),
            src(1920, 1080, "h264", 23.976),
            &Fixed(Some(letterbox), None),
        );
        assert_eq!(p.route, Route::Upscale);
        assert_eq!((p.out_w, p.out_h), (3840, 1608), "not 5158x2160");

        // 1.85:1 is wider than 16:9 too; 16:9 and narrower reach the full height
        assert_eq!(upscale_size(1920.0, 1038, 2160), (3840, 2076));
        assert_eq!(upscale_size(1440.0, 1080, 2160), (2880, 2160));
        assert_eq!(upscale_size(1920.0, 1080, 2160), (3840, 2160));
        assert_eq!(max_width(1440), 2560);
    }

    #[test]
    fn four_k_routes() {
        let r = resolved(json!({}));
        let p = plan_file(
            &r,
            Model::Cugan,
            file(),
            src(3840, 2160, "av1", 24.0),
            &NoAnalysis,
        );
        assert_eq!(
            (p.route, p.note.as_str()),
            (Route::Skip, "already 2160p AV1")
        );

        let mut hdr = src(3840, 2160, "hevc", 23.976);
        hdr.transfer = Some("smpte2084".into());
        hdr.dv_profile = Some(8);
        hdr.hdr10_plus = true;
        let p = plan_file(&r, Model::Cugan, file(), hdr, &NoAnalysis);
        assert_eq!(
            (p.route, p.note.as_str()),
            (
                Route::Handbrake,
                "2160p hevc HDR10 + Dolby Vision 8 + HDR10+"
            )
        );
    }

    #[test]
    fn hdr_below_the_target_height_stays_hdr() {
        let mut hdr = src(1920, 1080, "hevc", 23.976);
        hdr.transfer = Some("smpte2084".into());
        let letterbox = Crop {
            l: 0,
            r: 0,
            t: 140,
            b: 140,
        };
        // The Topaz profiles upscale HDR10 and keep it HDR
        for content in ["anime-topaz", "cg"] {
            let r = resolved(json!({ "Content": content }));
            let p = plan_file(&r, Model::Cugan, file(), hdr.clone(), &NoAnalysis);
            assert_eq!((p.route, p.upscale), (Route::Upscale, true), "{content}");
            assert_eq!((p.out_w, p.out_h), (3840, 2160));
            assert_eq!(p.matrix_in, "709", "values pass through as they are");
            assert_eq!(p.color().label, "HDR10");
        }
        // The built-in upscaler is SDR only, Anime AV1 would tag SDR, and "none" is a no
        for o in [
            json!({ "Content": "anime" }),
            json!({ "Content": "anime-av1" }),
            json!({ "Upscaler": "none" }),
        ] {
            let content = o.to_string();
            let r = resolved(o);
            let p = plan_file(
                &r,
                Model::Cugan,
                file(),
                hdr.clone(),
                &Fixed(Some(letterbox), None),
            );
            assert_eq!(p.route, Route::Handbrake, "{content}");
            assert_eq!(
                p.note,
                "1080p hevc HDR10, HDR kept at its own size instead of upscaling"
            );
            assert_eq!((p.out_w, p.out_h), (1920, 800));
            assert_eq!(p.crop_label(), "letterbox L0 R0 T140 B140 -> 1920x800");
        }
        // HLG upscales too, and Dolby Vision and HDR10+ from HEVC; not Dolby's own colours
        let mut hlg = src(1920, 1080, "hevc", 50.0);
        hlg.transfer = Some("arib-std-b67".into());
        let mut dv = src(1920, 1080, "hevc", 23.976);
        dv.dv_profile = Some(5);
        let r = resolved(json!({ "Content": "anime-topaz" }));
        let p = plan_file(&r, Model::Cugan, file(), hlg, &NoAnalysis);
        assert_eq!((p.route, p.color().label), (Route::Upscale, "HLG"));
        let mut plus = hdr.clone();
        plus.hdr10_plus = true;
        let mut dv8 = plus.clone();
        dv8.dv_profile = Some(8);
        let mut other = plus.clone();
        other.codec = "vp9".into();
        let carried = if cfg!(target_os = "macos") {
            Route::Handbrake
        } else {
            Route::Upscale
        };
        for (s, route) in [
            (plus, carried),
            (dv8, carried),
            (other, Route::Handbrake),
            (dv, Route::Handbrake),
        ] {
            assert_eq!(
                plan_file(&r, Model::Cugan, file(), s, &NoAnalysis).route,
                route
            );
        }
        let sdr = src(1920, 1080, "hevc", 23.976);
        assert_eq!(
            plan_file(&r, Model::Cugan, file(), sdr, &NoAnalysis).route,
            Route::Upscale
        );
    }

    #[test]
    fn four_k_crops_its_black_bars_unless_crop_is_off() {
        let scope = Crop {
            l: 0,
            r: 0,
            t: 276,
            b: 276,
        };
        let uhd = src(3840, 2160, "hevc", 23.976);
        let p = plan_file(
            &resolved(json!({})),
            Model::Cugan,
            file(),
            uhd.clone(),
            &Fixed(Some(scope), None),
        );
        assert_eq!(
            (p.route, p.crop, p.out_w, p.out_h),
            (Route::Handbrake, Some(scope), 3840, 1608)
        );
        let p = plan_file(
            &resolved(json!({ "Crop": "off" })),
            Model::Cugan,
            file(),
            uhd,
            &Fixed(Some(scope), None),
        );
        assert_eq!((p.crop, p.out_w, p.out_h), (None, 3840, 2160));
    }

    #[test]
    fn tracks_only_copies_every_video() {
        // An AV1 file Upscale made, a 4K HEVC disc and a DVD: none is encoded or analysed
        let r = resolved(json!({ "Content": "live", "TracksOnly": true }));
        assert!(!r.settings.upscales() && !r.settings.use_topaz());
        for (s, note) in [
            (src(3840, 2160, "av1", 24.0), "2160p av1"),
            (src(1920, 1080, "hevc", 23.976), "1080p hevc"),
            (src(720, 480, "mpeg2video", 29.97), "480p mpeg2video"),
        ] {
            let (w, h) = (s.width, s.height);
            let p = plan_file(&r, Model::Cugan, file(), s, &NoAnalysis);
            assert_eq!((p.route, p.note.as_str()), (Route::Tracks, note));
            assert_eq!((p.out_w, p.out_h, p.crop), (w, h, None));
        }
    }

    #[test]
    fn output_height_is_1080p_for_sd_and_720p_unless_set() {
        let plan = |opts: Value, w: u32, h: u32| {
            let r = resolved(opts);
            let p = plan_file(
                &r,
                Model::Cugan,
                file(),
                src(w, h, "h264", 23.976),
                &Fixed(None, None),
            );
            (p.out_w, p.out_h)
        };
        assert_eq!(plan(json!({}), 640, 480), (1440, 1080));
        assert_eq!(plan(json!({}), 1280, 720), (1920, 1080));
        // 1080p sources still go to 4K
        assert_eq!(plan(json!({}), 1920, 1080), (3840, 2160));
        // Height set (by a job option or a settings file) wins at every size
        assert_eq!(plan(json!({ "Height": 2160 }), 1280, 720), (3840, 2160));
        assert_eq!(plan(json!({ "Height": 1440 }), 640, 480), (1920, 1440));
    }

    #[test]
    fn dvd_anamorphic_telecine() {
        let mut dvd = src(720, 480, "mpeg2video", 30000.0 / 1001.0);
        dvd.sar = Some("32:27".into());
        let det = InterlaceDetect {
            interlaced: true,
            field: "bff",
            detail: "idet TFF 10, BFF 300, progressive 90".into(),
        };
        let crop = Crop {
            l: 8,
            r: 8,
            t: 0,
            b: 0,
        };
        let r = resolved(json!({ "Start": -1, "Frames": 720 }));
        let p = plan_file(&r, Model::Cugan, file(), dvd, &Fixed(Some(crop), Some(det)));
        assert_eq!(p.matrix_in, "170m", "SD without a matrix tag is BT.601");
        assert_eq!(
            (p.ivtc_mode.as_str(), p.field_order.as_str()),
            ("decimate", "bff")
        );
        assert_eq!(
            p.ivtc_note,
            "flagged progressive; idet TFF 10, BFF 300, progressive 90"
        );
        // SD goes to 1080p unless Height is set: 704 * 32/27 * 1080 / 480 = 1877.33 -> 1878 (even)
        assert_eq!((p.out_w, p.out_h), (1878, 1080));
        assert_eq!(p.crop_label(), "pillarbox L8 R8 T0 B0 -> 704x480");
        assert_eq!(p.crop_arg(), "8,8,0,0");
        // middle of 1440 s at 29.97 * 0.8 fps, minus half the clip
        assert_eq!(
            p.start,
            round_even(1440.0 * (30000.0 / 1001.0) * 0.8 / 2.0 - 360.0)
        );
        assert!(p.auto_noise && !p.auto_native);
    }

    #[test]
    fn anime_av1_encodes_at_the_cropped_size() {
        let r = resolved(json!({ "Content": "anime-av1" }));
        let p = plan_file(
            &r,
            Model::Cugan,
            file(),
            src(1920, 1080, "h264", 23.976),
            &NoAnalysis,
        );
        assert_eq!((p.route, p.upscale), (Route::Upscale, false));
        assert_eq!((p.out_w, p.out_h), (1920, 1080));
        assert!(!p.auto_noise && !p.auto_native, "no vs-mlrt analysis");
        assert_eq!(p.display_dimensions(), None);

        // An anamorphic DVD keeps its pixels and gets a display size; IVTC and crop still run
        let mut dvd = src(720, 480, "mpeg2video", 30000.0 / 1001.0);
        dvd.sar = Some("32:27".into());
        let det = InterlaceDetect {
            interlaced: true,
            field: "tff",
            detail: "idet".into(),
        };
        let crop = Crop {
            l: 8,
            r: 8,
            t: 0,
            b: 0,
        };
        let p = plan_file(&r, Model::Cugan, file(), dvd, &Fixed(Some(crop), Some(det)));
        assert_eq!(p.ivtc_mode, "decimate");
        assert_eq!((p.out_w, p.out_h), (704, 480));
        // 704 * 32/27 = 834.4 -> 834
        assert_eq!(p.display_dimensions(), Some((834, 480)));
    }

    #[test]
    fn live_action_always_goes_through_handbrake() {
        let r = resolved(json!({ "Content": "live" }));
        let p = plan_file(
            &r,
            Model::Cugan,
            file(),
            src(1920, 1080, "h264", 23.976),
            &NoAnalysis,
        );
        assert_eq!(p.route, Route::Handbrake);
        assert_eq!(p.note, "1080p h264 SDR");
        let p = plan_file(
            &r,
            Model::Cugan,
            file(),
            src(1920, 1080, "av1", 23.976),
            &NoAnalysis,
        );
        assert_eq!(
            (p.route, p.note.as_str()),
            (Route::Skip, "already 1080p AV1")
        );
    }

    #[test]
    fn ivtc_settings_and_flags() {
        let mut pal = src(720, 576, "mpeg2video", 25.0);
        pal.field_order = Some("tb".into());
        let p = plan_file(
            &resolved(json!({})),
            Model::Cugan,
            file(),
            pal.clone(),
            &NoAnalysis,
        );
        assert_eq!(
            (p.ivtc_mode.as_str(), p.ivtc_note.as_str()),
            ("match", "flagged tb")
        );
        let p = plan_file(
            &resolved(json!({ "Ivtc": "off" })),
            Model::Cugan,
            file(),
            pal,
            &NoAnalysis,
        );
        assert_eq!(p.ivtc_mode, "off");
        let p = plan_file(
            &resolved(json!({ "Ivtc": "on" })),
            Model::Cugan,
            file(),
            src(720, 480, "x", 29.97),
            &NoAnalysis,
        );
        assert_eq!(p.ivtc_mode, "decimate");
    }

    #[test]
    fn explicit_settings_switch_analysis_off() {
        let s = src(1920, 1080, "h264", 23.976);
        let p = plan_file(
            &resolved(json!({ "Noise": 0, "NativeHeight": 810 })),
            Model::Cugan,
            file(),
            s.clone(),
            &NoAnalysis,
        );
        assert!(!p.auto_noise && !p.auto_native);
        assert_eq!(
            (p.native.height, p.native_note.as_str()),
            (810, "set by you")
        );
        let p = plan_file(
            &resolved(json!({ "Content": "cg" })),
            Model::Cugan,
            file(),
            s.clone(),
            &NoAnalysis,
        );
        assert!(!p.auto_noise && !p.auto_native);
        let p = plan_file(&resolved(json!({})), Model::Onnx, file(), s, &NoAnalysis);
        assert!(
            !p.auto_noise && p.auto_native,
            "denoise analysis is Real-CUGAN only"
        );
    }
}
