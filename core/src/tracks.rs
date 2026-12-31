//! Which audio and subtitle tracks to keep, which EAC3 companions to make, and which tracks
//! are default (`Get-TrackPlan`, `Get-DefaultTracks`).

use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

use crate::lang::{
    audio_format_label, audio_track_name, channel_label, iso_lang, language_name, with_source_title,
};
use crate::probe::{AudioStream, MkvTrack};

static SIGNS_SONGS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("(?i)sign|song").expect("valid regex"));
/// Subtitles that transcribe the dub: kept, never default.
static DUBTITLES: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("(?i)dubtitle").expect("valid regex"));
/// Staff credits for the opening and ending (DVDs often carry them as their own track): kept,
/// never default.
static CREDITS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\bcredits?\b").expect("valid regex"));
static COMMENTARY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("(?i)commentary").expect("valid regex"));
static FORCED: LazyLock<Regex> = LazyLock::new(|| Regex::new("(?i)forced").expect("valid regex"));
/// Subtitles for the deaf and hard of hearing, however the source names them.
static SDH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\bsdh\b|hearing|\bcc\b|closed caption").expect("valid regex")
});
static PGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bpgs\b").expect("valid regex"));

/// `DefaultAudioLanguage` / `DefaultSubtitleLanguage` value that decides from the tracks.
pub const AUTO: &str = "auto";
pub const FULL_SUBS_NAME: &str = "English Subtitles";
pub const SIGNS_SUBS_NAME: &str = "English Signs and Songs";

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: i64,
    pub codec: String,
    /// ISO 639-2 language.
    pub iso: String,
    /// The source's track name.
    pub track_name: Option<String>,
    pub forced: bool,
    /// Audio only: "Language - Format Channels".
    pub new_name: Option<String>,
    /// Audio only.
    pub channels: i64,
    /// Size from the source's statistics tags, if it has them.
    pub bytes: Option<u64>,
    /// Subtitles: how many events the source indexes, if it does.
    pub events: Option<u64>,
}

impl Track {
    fn name(&self) -> &str {
        self.track_name.as_deref().unwrap_or("")
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Eac3 {
    pub stream_index: i64,
    /// e.g. `TRUEHD` or `DTS (DTS-HD MA)`.
    pub codec: String,
    pub channels: i64,
    pub out_channels: i64,
    pub bitrate: &'static str,
    pub lang_code: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackPlan {
    pub audio_tracks: Vec<Track>,
    pub sub_tracks: Vec<Track>,
    /// Ids of the kept tracks, in source order.
    pub keep_audio: Vec<i64>,
    pub keep_subs: Vec<i64>,
    /// No audio in a kept language: everything is kept rather than producing a silent file.
    pub audio_fallback: bool,
    pub eac3: Vec<Eac3>,
    /// The source's video track (Tracks only muxes it straight from the source).
    #[serde(skip)]
    pub video_id: i64,
    /// Lossless tracks dropped because a DD+ track stands in for them (DropLossless).
    #[serde(default)]
    pub lossless_dropped: Vec<i64>,
    /// Lossy DTS tracks dropped because a lossless track in the same language carries the
    /// same mix (a Blu-ray's DTS-HD MA plus a separate plain DTS copy of it).
    #[serde(default)]
    pub duplicates_dropped: Vec<i64>,
    /// The source's picture attachments (cover art) as (attachment id, file name), left out of
    /// the output so Windows and players show the video's own frame. Fonts, which styled
    /// subtitles need, stay.
    #[serde(default)]
    pub images_dropped: Vec<(i64, String)>,
    /// DD+ tracks already in the file, dropped because a new one is made from the lossless
    /// track in their language (RebuildDdPlus).
    #[serde(default)]
    pub dd_plus_replaced: Vec<i64>,
}

impl TrackPlan {
    pub fn kept_audio(&self) -> impl Iterator<Item = &Track> {
        self.audio_tracks
            .iter()
            .filter(|t| self.keep_audio.contains(&t.id))
    }
    pub fn dropped_audio(&self) -> impl Iterator<Item = &Track> {
        self.audio_tracks
            .iter()
            .filter(|t| !self.keep_audio.contains(&t.id))
    }
    /// DropLossless: drops the DTS, FLAC and PCM tracks a DD+ track stands in for, either the
    /// companion made from them or a DD+ already in the file in their language (commentary
    /// aside). TrueHD (Atmos too) is always kept: the DD+ made from it is plain 5.1.
    pub fn drop_lossless(&mut self) {
        let dd_plus_langs: Vec<&str> = self
            .kept_audio()
            .filter(|t| is_dd_plus(&t.codec) && !COMMENTARY.is_match(t.name()))
            .map(|t| t.iso.as_str())
            .collect();
        let dropped: Vec<i64> = self
            .kept_audio()
            .filter(|t| hands_default_to_dd_plus(&t.codec))
            .filter(|t| {
                self.eac3.iter().any(|e| e.stream_index == t.id)
                    || (!COMMENTARY.is_match(t.name()) && dd_plus_langs.contains(&t.iso.as_str()))
            })
            .map(|t| t.id)
            .collect();
        self.keep_audio.retain(|id| !dropped.contains(id));
        self.lossless_dropped = dropped;
    }
    /// KeepAudioTitles: every audio name, the DD+ companions' too, keeps what its source
    /// title adds to `Language - Format Channels`, so dubs in one language stay apart.
    pub fn keep_audio_titles(&mut self) {
        for t in &mut self.audio_tracks {
            if let Some(n) = &t.new_name {
                t.new_name = Some(with_source_title(n, t.track_name.as_deref()));
            }
        }
        for e in &mut self.eac3 {
            let title = self
                .audio_tracks
                .iter()
                .find(|t| t.id == e.stream_index)
                .and_then(|t| t.track_name.as_deref());
            e.name = with_source_title(&e.name, title);
        }
    }
    pub fn kept_subs(&self) -> impl Iterator<Item = &Track> {
        self.sub_tracks
            .iter()
            .filter(|t| self.keep_subs.contains(&t.id))
    }
    pub fn dropped_subs(&self) -> impl Iterator<Item = &Track> {
        self.sub_tracks
            .iter()
            .filter(|t| !self.keep_subs.contains(&t.id))
    }
}

/// `all` keeps every language (the Rip sheet's "Keep all").
fn keeps(keep_languages: &[String], iso: &str) -> bool {
    keep_languages
        .iter()
        .any(|l| l.eq_ignore_ascii_case(iso) || l.eq_ignore_ascii_case("all"))
}

/// Codecs that get an EAC3 companion track.
fn wants_eac3(codec: &str) -> bool {
    codec == "truehd" || codec == "flac" || codec.starts_with("pcm") || codec == "dts"
}

pub fn plan_tracks(
    tracks: &[MkvTrack],
    audio_streams: &[AudioStream],
    keep_languages: &[String],
) -> TrackPlan {
    plan_tracks_with(tracks, audio_streams, keep_languages, false)
}

/// ffprobe's lossless audio: TrueHD, DTS-HD MA, FLAC, PCM.
fn is_lossless_stream(s: &AudioStream) -> bool {
    let codec = s.codec_name.to_lowercase();
    codec == "truehd"
        || codec == "flac"
        || codec.starts_with("pcm")
        || (codec == "dts" && s.profile.as_deref().is_some_and(|p| p.contains("HD MA")))
}

/// DD+ with Dolby Atmos (JOC): ffprobe's profile `Dolby Digital Plus + Dolby Atmos`. A
/// rebuilt DD+ would be plain 5.1, so these are never replaced.
fn is_dd_plus_atmos(s: &AudioStream) -> bool {
    s.codec_name.eq_ignore_ascii_case("eac3")
        && (s.profile.as_deref().is_some_and(|p| p.contains("Atmos"))
            || s.title.as_deref().is_some_and(|t| t.contains("Atmos")))
}

/// [`plan_tracks`]; `rebuild_dd_plus` makes the DD+ track again from the lossless track of a
/// language that already has one (RebuildDdPlus), so a file made by an older version gets the
/// current DD+ encode, and drops the old DD+.
pub fn plan_tracks_with(
    tracks: &[MkvTrack],
    audio_streams: &[AudioStream],
    keep_languages: &[String],
    rebuild_dd_plus: bool,
) -> TrackPlan {
    let to_track = |t: &MkvTrack| {
        let iso = iso_lang(t.language.as_deref(), t.language_ietf.as_deref());
        let new_name = (t.kind == "audio").then(|| {
            audio_track_name(
                &iso,
                &audio_format_label(&t.codec),
                t.audio_channels,
                t.track_name.as_deref(),
            )
        });
        Track {
            id: t.id,
            codec: t.codec.clone(),
            iso,
            track_name: t.track_name.clone(),
            forced: t.forced,
            new_name,
            channels: t.audio_channels,
            bytes: t.bytes,
            events: t.events,
        }
    };
    let audio: Vec<Track> = tracks
        .iter()
        .filter(|t| t.kind == "audio")
        .map(to_track)
        .collect();
    let subs: Vec<Track> = tracks
        .iter()
        .filter(|t| t.kind == "subtitles")
        .map(to_track)
        .collect();

    let mut keep_audio: Vec<i64> = audio
        .iter()
        .filter(|t| keeps(keep_languages, &t.iso))
        .map(|t| t.id)
        .collect();
    let keep_subs: Vec<i64> = subs
        .iter()
        .filter(|t| keeps(keep_languages, &t.iso))
        .map(|t| t.id)
        .collect();
    let audio_fallback = !audio.is_empty() && keep_audio.is_empty();
    if audio_fallback {
        keep_audio = audio.iter().map(|t| t.id).collect();
    }
    let duplicates_dropped: Vec<i64> = audio
        .iter()
        .filter(|t| keep_audio.contains(&t.id) && is_lossy_copy(t, &audio, &keep_audio))
        .map(|t| t.id)
        .collect();
    keep_audio.retain(|id| !duplicates_dropped.contains(id));

    let eac3: Vec<Eac3> = audio_streams
        .iter()
        .filter_map(|s| {
            let codec = s.codec_name.to_lowercase();
            if !wants_eac3(&codec) || duplicates_dropped.contains(&s.index) {
                return None;
            }
            let lang = iso_lang(s.language.as_deref(), None);
            if !audio_fallback && !keeps(keep_languages, &lang) {
                return None;
            }
            // A file that already has a DD+ track in this language (one Upscale made before,
            // seen again with Tracks only) keeps that one instead of getting a second
            let has_dd_plus = audio_streams.iter().any(|o| {
                o.codec_name.eq_ignore_ascii_case("eac3")
                    && iso_lang(o.language.as_deref(), None) == lang
                    && !o.title.as_deref().is_some_and(|t| COMMENTARY.is_match(t))
            });
            // RebuildDdPlus: a language with a lossless track gets its DD+ made again, unless
            // its DD+ carries Atmos (a rebuilt one would be plain 5.1)
            let in_lang = |o: &AudioStream| iso_lang(o.language.as_deref(), None) == lang;
            let rebuild = rebuild_dd_plus
                && audio_streams.iter().any(|o| {
                    is_lossless_stream(o) && in_lang(o) && !duplicates_dropped.contains(&o.index)
                })
                && !audio_streams
                    .iter()
                    .any(|o| is_dd_plus_atmos(o) && in_lang(o));
            if has_dd_plus && !rebuild {
                return None;
            }
            // FFmpeg's EAC3 encoder tops out at 5.1
            let out_channels = s.channels.min(6);
            let mut label = codec.to_uppercase();
            if let Some(p) = s.profile.as_deref().filter(|p| !p.is_empty()) {
                label.push_str(&format!(" ({p})"));
            }
            Some(Eac3 {
                stream_index: s.index,
                codec: label,
                channels: s.channels,
                out_channels,
                bitrate: if out_channels >= 6 { "960k" } else { "320k" },
                name: audio_track_name(&lang, "DD+", out_channels, s.title.as_deref()),
                lang_code: lang,
            })
        })
        .collect();

    // The DD+ tracks the rebuilt ones replace (commentary aside)
    let dd_plus_replaced: Vec<i64> = audio
        .iter()
        .filter(|t| {
            rebuild_dd_plus
                && keep_audio.contains(&t.id)
                && is_dd_plus(&t.codec)
                && !COMMENTARY.is_match(t.name())
                && eac3.iter().any(|e: &Eac3| e.lang_code == t.iso)
        })
        .map(|t| t.id)
        .collect();
    keep_audio.retain(|id| !dd_plus_replaced.contains(id));

    TrackPlan {
        audio_tracks: audio,
        sub_tracks: subs,
        keep_audio,
        keep_subs,
        audio_fallback,
        eac3,
        video_id: tracks
            .iter()
            .find(|t| t.kind == "video")
            .map_or(0, |t| t.id),
        lossless_dropped: Vec::new(),
        duplicates_dropped,
        images_dropped: tracks
            .iter()
            .filter_map(|t| {
                let name = t.track_name.clone().unwrap_or_default();
                (t.kind == "attachment" && is_image(&t.codec, &name)).then_some((t.id, name))
            })
            .collect(),
        dd_plus_replaced,
    }
}

/// A picture attachment (cover art), by MIME type or, when that's missing, file extension.
fn is_image(content_type: &str, file_name: &str) -> bool {
    let name = file_name.to_ascii_lowercase();
    content_type.to_ascii_lowercase().starts_with("image/")
        || [".jpg", ".jpeg", ".png", ".webp", ".bmp", ".gif"]
            .iter()
            .any(|e| name.ends_with(e))
}

/// mkvmerge's names for lossless audio: `DTS-HD Master Audio`, TrueHD (Atmos too), FLAC, PCM.
fn is_lossless(codec: &str) -> bool {
    let c = codec.to_ascii_lowercase();
    c.contains("master audio") || is_truehd(&c) || c.contains("flac") || c.contains("pcm")
}

/// A plain DTS track (`DTS`, `DTS-ES`) that repeats a kept lossless track: same language,
/// neither is commentary, and the same channels, or 5.1 or more on both. Blu-rays often carry
/// a DTS copy of the DTS-HD MA mix for old players; it would only add a second, identical
/// DD+ track. A stereo DTS beside a 5.1 lossless track is a different mix and stays.
fn is_lossy_copy(t: &Track, audio: &[Track], keep: &[i64]) -> bool {
    let c = t.codec.to_ascii_lowercase();
    let plain_dts = c.starts_with("dts") && !c.contains("-hd") && !c.contains("express");
    if !plain_dts || COMMENTARY.is_match(t.name()) {
        return false;
    }
    audio.iter().any(|o| {
        o.id != t.id
            && keep.contains(&o.id)
            && is_lossless(&o.codec)
            && o.iso == t.iso
            && !COMMENTARY.is_match(o.name())
            && (o.channels == t.channels || (o.channels >= 6 && t.channels >= 6))
    })
}

/// The name a kept subtitle track gets: its language and what kind of track it is, e.g.
/// `English Subtitles`, `English SDH`, `Spanish PGS`, `French Forced`, `English Signs and
/// Songs`, `English Credits`. Whatever else the source's name says is dropped.
pub fn subtitle_track_name(iso: &str, source_name: Option<&str>, forced: bool) -> String {
    let lang = language_name(iso);
    let n = source_name.unwrap_or("");
    let kind = if DUBTITLES.is_match(n) {
        "Dubtitles"
    } else if COMMENTARY.is_match(n) {
        "Commentary"
    } else if CREDITS.is_match(n) {
        "Credits"
    } else if SIGNS_SONGS.is_match(n) {
        "Signs and Songs"
    } else if forced || FORCED.is_match(n) {
        "Forced"
    } else if SDH.is_match(n) {
        "SDH"
    } else if PGS.is_match(n) {
        "PGS"
    } else {
        "Subtitles"
    };
    format!("{lang} {kind}")
}

/// mkvmerge's codec names for Dolby TrueHD: `TrueHD`, `TrueHD Atmos`.
pub(crate) fn is_truehd(codec: &str) -> bool {
    codec.to_ascii_lowercase().contains("truehd")
}

/// mkvmerge's names for the sources other than TrueHD that get a DD+ companion (DTS, FLAC,
/// PCM), as `wants_eac3` picks them from ffprobe's.
fn hands_default_to_dd_plus(codec: &str) -> bool {
    let c = codec.to_ascii_lowercase();
    c.contains("dts") || c.contains("flac") || c.contains("pcm")
}

/// mkvmerge's name for Dolby Digital Plus: `E-AC-3`.
fn is_dd_plus(codec: &str) -> bool {
    codec.eq_ignore_ascii_case("e-ac-3")
}

/// Default tracks. `eac3_langs` are the companions that exist (planned, or actually encoded).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Defaults {
    /// Index into `eac3_langs` of the default companion.
    pub eac3: Option<usize>,
    /// The default source audio track, when no companion is default.
    pub audio_id: Option<i64>,
    pub sub_id: Option<i64>,
    /// The default audio language (Auto resolved).
    pub audio_lang: String,
    /// No subtitle track on by default (forced tracks keep the source's flags).
    pub subs_off: bool,
    /// Why Auto picked the audio language, e.g. `eng 5.1 beats jpn 2.0`.
    pub audio_reason: Option<String>,
    /// Why Auto picked the subtitles, e.g. `full subtitles for jpn audio`.
    pub sub_reason: Option<String>,
    /// Kept subtitle tracks whose name changes: (track id, new name).
    pub sub_names: Vec<(i64, String)>,
}

/// Auto audio: English when its best track has more channels than the best Japanese one,
/// otherwise Japanese. Commentary tracks don't count.
fn auto_audio(plan: &TrackPlan) -> (String, String) {
    let best = |lang: &str| {
        plan.kept_audio()
            .filter(|t| t.iso.eq_ignore_ascii_case(lang) && !COMMENTARY.is_match(t.name()))
            .map(|t| t.channels)
            .max()
    };
    match (best("eng"), best("jpn")) {
        (Some(e), Some(j)) if e > j => (
            "eng".into(),
            format!("eng {} beats jpn {}", channel_label(e), channel_label(j)),
        ),
        (Some(e), Some(j)) => (
            "jpn".into(),
            format!("jpn {} vs eng {}", channel_label(j), channel_label(e)),
        ),
        (Some(_), None) => ("eng".into(), "only eng audio".into()),
        (None, Some(_)) => ("jpn".into(), "only jpn audio".into()),
        (None, None) => ("jpn".into(), "no eng or jpn audio".into()),
    }
}

/// English subtitles split into the full track (for Japanese audio) and Signs and Songs (for
/// English audio). With two or more tracks, the smaller is signs when it holds under half the
/// data of the larger (by bytes, or else by event count); otherwise (and without either) the
/// names decide. Credits tracks are neither.
struct EnglishSubs<'a> {
    full: Option<&'a Track>,
    signs: Option<&'a Track>,
    /// Exactly these two tracks, told apart: safe to rename.
    rename: bool,
}

fn by_name<'a>(c: &[&'a Track]) -> EnglishSubs<'a> {
    EnglishSubs {
        full: c.iter().find(|t| !SIGNS_SONGS.is_match(t.name())).copied(),
        signs: c.iter().find(|t| SIGNS_SONGS.is_match(t.name())).copied(),
        rename: false,
    }
}

/// Tracks that never hold the dialogue: dubtitles and credits.
fn not_dialogue(t: &Track) -> bool {
    DUBTITLES.is_match(t.name()) || CREDITS.is_match(t.name())
}

fn english_subs(plan: &TrackPlan) -> EnglishSubs<'_> {
    let mut c: Vec<&Track> = plan
        .kept_subs()
        .filter(|t| t.iso == "eng" && !t.forced && !not_dialogue(t))
        .collect();
    // Bytes when every track has them, else event counts when every track has them
    let size: fn(&Track) -> Option<u64> = if c.iter().all(|t| t.bytes.is_some()) {
        |t| t.bytes
    } else {
        |t| t.events
    };
    if c.len() < 2 || c.iter().any(|t| size(t).is_none()) {
        return by_name(&c);
    }
    c.sort_by_key(|t| std::cmp::Reverse(size(t)));
    let (large, small) = (c[0], c[c.len() - 1]);
    if size(small).unwrap_or(0).saturating_mul(2) >= size(large).unwrap_or(0) {
        return by_name(&c);
    }
    EnglishSubs {
        full: Some(large),
        signs: Some(small),
        rename: c.len() == 2,
    }
}

pub fn default_tracks(
    plan: &TrackPlan,
    eac3_langs: &[&str],
    default_audio: &str,
    default_subs: &str,
) -> Defaults {
    let (audio_lang, audio_reason) = if default_audio.eq_ignore_ascii_case(AUTO) {
        let (l, r) = auto_audio(plan);
        (l, Some(r))
    } else {
        (default_audio.to_string(), None)
    };
    // TrueHD (Atmos too) stays default, wherever it sits among the language's tracks: the one
    // with the most channels, commentary aside. Other lossless sources (DTS, FLAC, PCM) hand
    // the default to their DD+ companion.
    let in_lang = || {
        plan.kept_audio()
            .filter(|t| t.iso.eq_ignore_ascii_case(&audio_lang))
    };
    let truehd_track = in_lang()
        .filter(|t| is_truehd(&t.codec) && !COMMENTARY.is_match(t.name()))
        .max_by_key(|t| (t.channels, std::cmp::Reverse(t.id)));
    let truehd = truehd_track.is_some();
    let source = truehd_track.or_else(|| in_lang().next());
    let eac3 = eac3_langs
        .iter()
        .position(|l| l.eq_ignore_ascii_case(&audio_lang))
        .filter(|_| !truehd);
    // A DD+ track already in the file (Tracks only, on a file Upscale made) stands in for the
    // companion: default over DTS, FLAC or PCM, as a new one would be
    let dd_plus = in_lang()
        .filter(|t| is_dd_plus(&t.codec) && !COMMENTARY.is_match(t.name()))
        .max_by_key(|t| (t.channels, std::cmp::Reverse(t.id)));
    let audio_id = match (eac3, source, dd_plus) {
        (Some(_), _, _) => None,
        (None, Some(s), Some(dd)) if !truehd && hands_default_to_dd_plus(&s.codec) => Some(dd.id),
        (None, s, _) => s.map(|t| t.id),
    };
    let mut d = Defaults {
        eac3,
        audio_id,
        audio_reason,
        audio_lang: audio_lang.clone(),
        ..Defaults::default()
    };

    // Every kept subtitle track is named for its language and kind. Auto can tell an
    // unnamed signs-and-songs track by its size, and names it so.
    let signs_by_size = if default_subs.eq_ignore_ascii_case(AUTO) {
        let subs = english_subs(plan);
        subs.signs.filter(|_| subs.rename).map(|t| t.id)
    } else {
        None
    };
    let named: Vec<(&Track, String)> = plan
        .kept_subs()
        .map(|t| {
            let name = if Some(t.id) == signs_by_size {
                SIGNS_SUBS_NAME.to_string()
            } else {
                subtitle_track_name(&t.iso, t.track_name.as_deref(), t.forced)
            };
            (t, name)
        })
        .collect();
    for (t, name) in &named {
        // Two tracks that would share a name (`Honorifics` and `No honorifics` both being
        // English Subtitles) keep the source's names, which tell them apart
        let shared = named.iter().filter(|(_, n)| n == name).count() > 1;
        if shared && !t.name().trim().is_empty() {
            continue;
        }
        if t.name() != name {
            d.sub_names.push((t.id, name.clone()));
        }
    }

    if default_subs.eq_ignore_ascii_case("none") {
        d.subs_off = true;
    } else if default_subs.eq_ignore_ascii_case(AUTO) {
        let subs = english_subs(plan);
        let (pick, what) = if audio_lang.eq_ignore_ascii_case("eng") {
            (subs.signs, "signs and songs")
        } else {
            (subs.full, "full subtitles")
        };
        d.sub_id = pick.map(|t| t.id);
        d.subs_off = pick.is_none();
        d.sub_reason = Some(match pick {
            Some(_) => format!("{what} for {audio_lang} audio"),
            None => format!("no {what} for {audio_lang} audio"),
        });
    } else {
        let in_lang: Vec<&Track> = plan
            .kept_subs()
            .filter(|t| t.iso.eq_ignore_ascii_case(default_subs) && !not_dialogue(t))
            .collect();
        d.sub_id = in_lang
            .iter()
            .find(|t| !t.forced && !SIGNS_SONGS.is_match(t.name()))
            .or(in_lang.first())
            .map(|t| t.id);
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::{parse_audio_streams, parse_mkvmerge};
    use std::path::Path;

    fn langs(l: &[&str]) -> Vec<String> {
        l.iter().map(|s| s.to_string()).collect()
    }

    fn fixture(rel: &str) -> String {
        std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures")
                .join(rel),
        )
        .unwrap()
    }

    fn mkv(
        id: i64,
        kind: &str,
        codec: &str,
        lang: &str,
        ch: i64,
        name: Option<&str>,
        forced: bool,
    ) -> MkvTrack {
        MkvTrack {
            id,
            kind: kind.into(),
            codec: codec.into(),
            language: Some(lang.into()),
            language_ietf: None,
            audio_channels: ch,
            track_name: name.map(Into::into),
            forced,
            bytes: None,
            events: None,
        }
    }

    fn stream(
        index: i64,
        codec: &str,
        profile: Option<&str>,
        ch: i64,
        lang: &str,
        title: Option<&str>,
    ) -> AudioStream {
        AudioStream {
            index,
            codec_name: codec.into(),
            profile: profile.map(Into::into),
            channels: ch,
            language: Some(lang.into()),
            title: title.map(Into::into),
        }
    }

    fn sub(id: i64, name: Option<&str>, bytes: u64) -> MkvTrack {
        MkvTrack {
            bytes: Some(bytes),
            ..mkv(id, "subtitles", "HDMV PGS", "eng", 0, name, false)
        }
    }

    fn auto(tracks: &[MkvTrack]) -> Defaults {
        let p = plan_tracks(tracks, &[], &langs(&["eng", "jpn", "und"]));
        default_tracks(&p, &[], AUTO, AUTO)
    }

    #[test]
    fn auto_prefers_english_with_more_channels_and_signs_for_it() {
        // Sample Series: English TrueHD 5.1, Japanese TrueHD 2.0
        let tracks = [
            mkv(1, "audio", "TrueHD", "eng", 6, None, false),
            mkv(2, "audio", "TrueHD", "jpn", 2, None, false),
            sub(3, Some("Signs and Songs"), 400_000),
            sub(4, Some("English Subtitles"), 7_000_000),
        ];
        let d = auto(&tracks);
        assert_eq!((d.audio_id, d.sub_id), (Some(1), Some(3)));
        assert_eq!(d.audio_reason.as_deref(), Some("eng 5.1 beats jpn 2.0"));
        assert_eq!(
            d.sub_names,
            [(3, SIGNS_SUBS_NAME.to_string())],
            "only the language is added"
        );

        // Same channels: Japanese, with the full subtitles
        let mut tracks = tracks;
        tracks[0].audio_channels = 2;
        let d = auto(&tracks);
        assert_eq!((d.audio_id, d.sub_id), (Some(2), Some(4)));
    }

    #[test]
    fn auto_tells_subtitles_apart_by_size_and_renames_them() {
        let tracks = [
            mkv(1, "audio", "FLAC", "jpn", 2, None, false),
            mkv(2, "audio", "FLAC", "eng", 2, None, false),
            sub(3, Some("Dialogue"), 9_000_000),
            sub(4, None, 300_000),
        ];
        let d = auto(&tracks);
        assert_eq!(d.sub_id, Some(3));
        assert_eq!(
            d.sub_names,
            [
                (3, FULL_SUBS_NAME.to_string()),
                (4, SIGNS_SUBS_NAME.to_string())
            ]
        );

        // Two full tracks of about the same size: no renames, names decide
        let tracks = [
            mkv(1, "audio", "FLAC", "eng", 6, None, false),
            mkv(2, "audio", "FLAC", "jpn", 2, None, false),
            sub(3, Some("Honorifics"), 9_000_000),
            sub(4, Some("No honorifics"), 8_000_000),
        ];
        let d = auto(&tracks);
        assert!(d.sub_names.is_empty());
        assert_eq!(
            (d.sub_id, d.subs_off),
            (None, true),
            "no signs track for eng"
        );
    }

    #[test]
    fn subtitle_names_say_language_and_kind() {
        let name = |iso: &str, n: Option<&str>, forced: bool| subtitle_track_name(iso, n, forced);
        assert_eq!(
            name("eng", Some("Subtitle 3 [Stream 4]"), false),
            "English Subtitles"
        );
        assert_eq!(name("eng", None, false), "English Subtitles");
        assert_eq!(name("eng", Some("English (SDH)"), false), "English SDH");
        assert_eq!(name("eng", Some("eng.sdh.pgs"), false), "English SDH");
        assert_eq!(name("eng", Some("Hearing Impaired"), false), "English SDH");
        assert_eq!(name("eng", Some("ENGLISH PGS"), false), "English PGS");
        assert_eq!(name("spa", Some("Castilian PGS"), false), "Spanish PGS");
        assert_eq!(name("spa", Some("Latin (SDH)"), false), "Spanish SDH");
        assert_eq!(name("fre", Some("Parisian"), false), "French Subtitles");
        assert_eq!(name("eng", Some("English"), true), "English Forced");
        assert_eq!(
            name("eng", Some("Forced Narrative"), false),
            "English Forced"
        );
        assert_eq!(
            name("eng", Some("Director's Commentary"), false),
            "English Commentary"
        );
        assert_eq!(name("eng", Some("Signs & Songs"), false), SIGNS_SUBS_NAME);
        assert_eq!(
            name("jpn", Some("Songs"), false),
            "Japanese Signs and Songs"
        );
        assert_eq!(name("eng", Some("Dubtitles"), false), "English Dubtitles");
        // Not mistaken for SDH or PGS inside other words
        assert_eq!(name("eng", Some("Accent subs"), false), "English Subtitles");
    }

    #[test]
    fn every_kept_subtitle_track_is_renamed() {
        let tracks = [
            mkv(1, "audio", "TrueHD", "eng", 8, None, false),
            sub(2, Some("English Subtitles [Original] Track 4"), 30_000_000),
            sub(3, Some("SDH English"), 32_000_000),
            mkv(
                4,
                "subtitles",
                "HDMV PGS",
                "spa",
                0,
                Some("Spanish PGS 2"),
                false,
            ),
            mkv(5, "subtitles", "HDMV PGS", "fre", 0, Some("fr"), false),
            mkv(6, "subtitles", "HDMV PGS", "eng", 0, None, true),
        ];
        let p = plan_tracks(&tracks, &[], &langs(&["eng", "spa", "fre"]));
        // Any default-subtitle setting: names don't depend on it
        for mode in [AUTO, "eng", "none"] {
            let d = default_tracks(&p, &[], AUTO, mode);
            assert_eq!(
                d.sub_names,
                [
                    (2, "English Subtitles".to_string()),
                    (3, "English SDH".to_string()),
                    (4, "Spanish PGS".to_string()),
                    (5, "French Subtitles".to_string()),
                    (6, "English Forced".to_string()),
                ],
                "{mode}"
            );
        }
        // A track already named right isn't renamed
        let tracks = [
            mkv(1, "audio", "TrueHD", "eng", 8, None, false),
            sub(2, Some("English SDH"), 30_000_000),
        ];
        let p = plan_tracks(&tracks, &[], &langs(&["eng"]));
        assert!(default_tracks(&p, &[], AUTO, "eng").sub_names.is_empty());
    }

    #[test]
    fn dubtitles_are_kept_but_never_default() {
        let tracks = [
            mkv(1, "audio", "FLAC", "jpn", 2, None, false),
            mkv(2, "audio", "FLAC", "eng", 2, None, false),
            sub(3, Some("Dubtitles"), 12_000_000),
            sub(4, Some("Signs & Songs"), 300_000),
            sub(5, Some("Full Subtitles"), 9_000_000),
        ];
        let p = plan_tracks(&tracks, &[], &langs(&["eng", "jpn"]));
        assert_eq!(p.keep_subs, [3, 4, 5]);
        let d = default_tracks(&p, &[], AUTO, AUTO);
        assert_eq!(d.sub_id, Some(5));
        assert_eq!(
            d.sub_names,
            [
                (3, "English Dubtitles".to_string()),
                (4, SIGNS_SUBS_NAME.to_string()),
                (5, FULL_SUBS_NAME.to_string()),
            ],
            "the dubtitles track is left out of the size comparison"
        );
        assert_eq!(default_tracks(&p, &[], "jpn", "eng").sub_id, Some(5));

        let only_dub = [
            mkv(1, "audio", "FLAC", "jpn", 2, None, false),
            sub(2, Some("English (Dubtitle)"), 12_000_000),
        ];
        let p = plan_tracks(&only_dub, &[], &langs(&["eng", "jpn"]));
        assert_eq!(default_tracks(&p, &[], "jpn", "eng").sub_id, None);
        assert_eq!(default_tracks(&p, &[], AUTO, AUTO).sub_id, None);
    }

    #[test]
    fn demo_show_plan() {
        let tracks = parse_mkvmerge(&fixture("demo_show1/mkvmerge.json")).unwrap();
        let audio = parse_audio_streams(&fixture("demo_show1/ffprobe-audio.json")).unwrap();
        let p = plan_tracks(&tracks, &audio, &langs(&["eng", "jpn", "und"]));
        assert_eq!(p.keep_audio, [1, 2]);
        assert_eq!(p.keep_subs, [3, 4]);
        let names: Vec<_> = p
            .kept_audio()
            .map(|t| t.new_name.clone().unwrap())
            .collect();
        assert_eq!(names, ["English - TrueHD 5.1", "Japanese - TrueHD 5.1"]);
        let e: Vec<_> = p
            .eac3
            .iter()
            .map(|e| (e.stream_index, e.codec.as_str(), e.bitrate, e.name.as_str()))
            .collect();
        assert_eq!(
            e,
            [
                (1, "TRUEHD", "960k", "English - DD+ 5.1"),
                (2, "TRUEHD", "960k", "Japanese - DD+ 5.1")
            ]
        );

        let langs_made: Vec<&str> = p.eac3.iter().map(|e| e.lang_code.as_str()).collect();
        let d = default_tracks(&p, &langs_made, "jpn", "eng");
        assert_eq!(
            (d.eac3, d.audio_id, d.sub_id),
            (None, Some(2), Some(4)),
            "TrueHD stays default; skips forced Signs and Songs"
        );
        let d = default_tracks(&p, &langs_made, "eng", "none");
        assert_eq!((d.eac3, d.audio_id, d.sub_id), (None, Some(1), None));
    }

    #[test]
    fn truehd_atmos_stays_default_wherever_it_is() {
        // A disc like the one that showed it: Atmos first, then an AC-3 track; a DD+ companion is made
        let tracks = [
            mkv(
                1,
                "audio",
                "TrueHD Atmos",
                "eng",
                8,
                Some("English - Dolby Atmos 7.1"),
                false,
            ),
            mkv(2, "audio", "AC-3 Dolby Surround EX", "eng", 6, None, false),
        ];
        let p = plan_tracks(&tracks, &[], &langs(&["eng"]));
        let d = default_tracks(&p, &["eng"], AUTO, AUTO);
        assert_eq!(
            (d.eac3, d.audio_id),
            (None, Some(1)),
            "Atmos, not its DD+ copy"
        );

        // TrueHD listed after another track of the language still wins, and commentary doesn't
        let tracks = [
            mkv(1, "audio", "AC-3", "eng", 6, None, false),
            mkv(
                2,
                "audio",
                "TrueHD",
                "eng",
                2,
                Some("Director's Commentary"),
                false,
            ),
            mkv(3, "audio", "TrueHD Atmos", "eng", 8, None, false),
        ];
        let p = plan_tracks(&tracks, &[], &langs(&["eng"]));
        let d = default_tracks(&p, &["eng"], "eng", AUTO);
        assert_eq!((d.eac3, d.audio_id), (None, Some(3)));

        // Without TrueHD, a DD+ companion is still default
        let tracks = [mkv(
            1,
            "audio",
            "DTS-HD Master Audio",
            "eng",
            6,
            None,
            false,
        )];
        let p = plan_tracks(&tracks, &[], &langs(&["eng"]));
        let d = default_tracks(&p, &["eng"], AUTO, AUTO);
        assert_eq!((d.eac3, d.audio_id), (Some(0), None));
    }

    #[test]
    fn a_dts_copy_of_the_dts_hd_track_is_dropped_with_no_dd_plus() {
        // The Blu-ray that showed it: DTS-HD MA 5.1 and a DTS 5.1 copy, both English
        let tracks = [
            mkv(0, "video", "AVC", "und", 0, None, false),
            mkv(
                1,
                "audio",
                "DTS-HD Master Audio",
                "eng",
                6,
                Some("Surround 5.1"),
                false,
            ),
            mkv(2, "audio", "DTS", "eng", 6, Some("Surround 5.1"), false),
        ];
        let streams = [
            stream(1, "dts", Some("DTS-HD MA"), 6, "eng", Some("Surround 5.1")),
            stream(2, "dts", Some("DTS"), 6, "eng", Some("Surround 5.1")),
        ];
        let p = plan_tracks(&tracks, &streams, &langs(&["eng"]));
        assert_eq!(p.keep_audio, [1]);
        assert_eq!(p.duplicates_dropped, [2]);
        let made: Vec<i64> = p.eac3.iter().map(|e| e.stream_index).collect();
        assert_eq!(made, [1], "one DD+ track, from the DTS-HD MA");

        // DropLossless then keeps only that DD+
        let mut p = plan_tracks(&tracks, &streams, &langs(&["eng"]));
        p.drop_lossless();
        assert!(p.keep_audio.is_empty() && p.eac3.len() == 1);

        // 7.1 lossless with a 5.1 DTS copy, and TrueHD with one, are duplicates too
        for (codec, ch) in [("DTS-HD Master Audio", 8), ("TrueHD Atmos", 8), ("FLAC", 6)] {
            let t = [
                mkv(1, "audio", codec, "eng", ch, None, false),
                mkv(2, "audio", "DTS", "eng", 6, None, false),
            ];
            assert_eq!(
                plan_tracks(&t, &[], &langs(&["eng"])).duplicates_dropped,
                [2],
                "{codec}"
            );
        }
    }

    #[test]
    fn cover_art_is_dropped_and_fonts_stay() {
        let json = r#"{"tracks": [
            {"id": 0, "type": "video", "codec": "AVC/H.264/MPEG-4p10", "properties": {}},
            {"id": 1, "type": "audio", "codec": "AC-3", "properties": {"language": "eng", "audio_channels": 6}}
          ],
          "attachments": [
            {"id": 1, "file_name": "small_cover.jpg", "content_type": "image/jpeg", "size": 5037},
            {"id": 2, "file_name": "Nunito-Bold.ttf", "content_type": "font/ttf", "size": 132148},
            {"id": 3, "file_name": "cover_land.PNG", "content_type": "", "size": 24552}
          ]}"#;
        let tracks = parse_mkvmerge(json).unwrap();
        assert_eq!(tracks.len(), 5);
        let p = plan_tracks(&tracks, &[], &langs(&["eng"]));
        assert_eq!(
            p.images_dropped,
            [
                (1, "small_cover.jpg".to_string()),
                (3, "cover_land.PNG".to_string())
            ]
        );
        assert_eq!(p.keep_audio, [1], "attachment ids aren't track ids");
        assert!(p.sub_tracks.is_empty() && p.audio_tracks.len() == 1);
    }

    #[test]
    fn a_dts_track_that_is_not_a_copy_stays() {
        let keep = |tracks: &[MkvTrack]| plan_tracks(tracks, &[], &langs(&["all"]));
        // Other language
        let p = keep(&[
            mkv(1, "audio", "DTS-HD Master Audio", "eng", 6, None, false),
            mkv(2, "audio", "DTS", "jpn", 6, None, false),
        ]);
        assert!(p.duplicates_dropped.is_empty());
        // A stereo mix beside a 5.1 lossless track
        let p = keep(&[
            mkv(1, "audio", "DTS-HD Master Audio", "eng", 6, None, false),
            mkv(2, "audio", "DTS", "eng", 2, None, false),
        ]);
        assert!(p.duplicates_dropped.is_empty());
        // Commentary
        let p = keep(&[
            mkv(1, "audio", "DTS-HD Master Audio", "eng", 6, None, false),
            mkv(2, "audio", "DTS", "eng", 6, Some("Commentary"), false),
        ]);
        assert!(p.duplicates_dropped.is_empty());
        // No lossless track: the DTS is the best there is
        let p = keep(&[
            mkv(1, "audio", "DTS", "eng", 6, None, false),
            mkv(2, "audio", "AC-3", "eng", 6, None, false),
        ]);
        assert!(p.duplicates_dropped.is_empty() && p.keep_audio == [1, 2]);
        // DTS-HD High Resolution is lossy but not a plain copy
        let p = keep(&[
            mkv(1, "audio", "DTS-HD Master Audio", "eng", 8, None, false),
            mkv(
                2,
                "audio",
                "DTS-HD High Resolution Audio",
                "eng",
                6,
                None,
                false,
            ),
        ]);
        assert!(p.duplicates_dropped.is_empty());
    }

    #[test]
    fn drop_lossless_keeps_only_the_dd_plus() {
        // DTS-HD and FLAC get DD+ companions and go; AAC and TrueHD Atmos stay
        let tracks = [
            mkv(0, "video", "AVC", "und", 0, None, false),
            mkv(1, "audio", "DTS-HD Master Audio", "eng", 6, None, false),
            mkv(2, "audio", "FLAC", "jpn", 2, None, false),
            mkv(3, "audio", "AAC", "spa", 2, None, false),
            mkv(4, "audio", "TrueHD Atmos", "fre", 8, None, false),
        ];
        let streams = [
            stream(1, "dts", Some("DTS-HD MA"), 6, "eng", None),
            stream(2, "flac", None, 2, "jpn", None),
            stream(3, "aac", None, 2, "spa", None),
            stream(4, "truehd", None, 8, "fre", None),
        ];
        let all = langs(&["eng", "jpn", "spa", "fre"]);
        let mut p = plan_tracks(&tracks, &streams, &all);
        assert_eq!(p.eac3.len(), 3);
        p.drop_lossless();
        assert_eq!(p.keep_audio, [3, 4]);
        assert_eq!(p.lossless_dropped, [1, 2]);
        let made: Vec<&str> = p.eac3.iter().map(|e| e.lang_code.as_str()).collect();
        let d = default_tracks(&p, &made, "eng", AUTO);
        assert_eq!(
            (d.eac3, d.audio_id),
            (Some(0), None),
            "the English DD+ is default"
        );

        // Without it nothing changes
        let p = plan_tracks(&tracks, &streams, &all);
        assert_eq!(p.keep_audio, [1, 2, 3, 4]);
        assert!(p.lossless_dropped.is_empty());

        // Tracks only on a file that already has its DD+: the DTS goes, a DTS commentary
        // (no DD+ of its own) stays
        let tracks = [
            mkv(1, "audio", "DTS-HD Master Audio", "eng", 6, None, false),
            mkv(
                2,
                "audio",
                "E-AC-3",
                "eng",
                6,
                Some("English - DD+ 5.1"),
                false,
            ),
            mkv(3, "audio", "DTS", "eng", 2, Some("Commentary"), false),
        ];
        let streams = [
            stream(1, "dts", Some("DTS-HD MA"), 6, "eng", None),
            stream(2, "eac3", None, 6, "eng", Some("English - DD+ 5.1")),
            stream(3, "dts", None, 2, "eng", Some("Commentary")),
        ];
        let mut p = plan_tracks(&tracks, &streams, &langs(&["eng"]));
        assert!(p.eac3.is_empty());
        p.drop_lossless();
        assert_eq!(p.keep_audio, [2, 3]);
        let d = default_tracks(&p, &[], AUTO, AUTO);
        assert_eq!(d.audio_id, Some(2));
    }

    #[test]
    fn rebuild_dd_plus_makes_it_again_from_the_lossless_track() {
        // A file an older version made: DTS-HD MA, a DTS copy, two DD+ (one from each) and a
        // DD+ commentary
        let tracks = [
            mkv(0, "video", "AV1", "und", 0, None, false),
            mkv(1, "audio", "DTS-HD Master Audio", "eng", 6, None, false),
            mkv(2, "audio", "DTS", "eng", 6, None, false),
            mkv(
                3,
                "audio",
                "E-AC-3",
                "eng",
                6,
                Some("English - DD+ 5.1"),
                false,
            ),
            mkv(
                4,
                "audio",
                "E-AC-3",
                "eng",
                6,
                Some("English - DD+ 5.1"),
                false,
            ),
            mkv(5, "audio", "E-AC-3", "eng", 2, Some("Commentary"), false),
        ];
        let streams = [
            stream(1, "dts", Some("DTS-HD MA"), 6, "eng", None),
            stream(2, "dts", Some("DTS"), 6, "eng", None),
            stream(3, "eac3", None, 6, "eng", Some("English - DD+ 5.1")),
            stream(4, "eac3", None, 6, "eng", Some("English - DD+ 5.1")),
            stream(5, "eac3", None, 2, "eng", Some("Commentary")),
        ];
        let p = plan_tracks_with(&tracks, &streams, &langs(&["eng"]), true);
        let made: Vec<i64> = p.eac3.iter().map(|e| e.stream_index).collect();
        assert_eq!(made, [1], "one new DD+, from the DTS-HD MA");
        assert_eq!(p.dd_plus_replaced, [3, 4]);
        assert_eq!(p.duplicates_dropped, [2]);
        assert_eq!(
            p.keep_audio,
            [1, 5],
            "the lossless track and the commentary stay"
        );
        let d = default_tracks(&p, &["eng"], AUTO, AUTO);
        assert_eq!(
            (d.eac3, d.audio_id),
            (Some(0), None),
            "the new DD+ is default"
        );

        // Off: nothing changes
        let p = plan_tracks(&tracks, &streams, &langs(&["eng"]));
        assert!(p.eac3.is_empty() && p.dd_plus_replaced.is_empty());

        // No lossless track left (Drop lossless was on): the DD+ there is the best, and stays
        let p = plan_tracks_with(
            &[tracks[0].clone(), tracks[3].clone()],
            &[streams[2].clone()],
            &langs(&["eng"]),
            true,
        );
        assert!(p.eac3.is_empty() && p.keep_audio == [3]);

        // Only plain DTS: not lossless, so its DD+ isn't redone
        let p = plan_tracks_with(
            &[tracks[2].clone(), tracks[3].clone()],
            &[streams[1].clone(), streams[2].clone()],
            &langs(&["eng"]),
            true,
        );
        assert!(p.eac3.is_empty() && p.keep_audio == [2, 3]);

        // Each language on its own: Japanese TrueHD rebuilds, English AAC-only DD+ stays
        let t = [
            mkv(1, "audio", "TrueHD", "jpn", 6, None, false),
            mkv(2, "audio", "E-AC-3", "jpn", 6, None, false),
            mkv(3, "audio", "E-AC-3", "eng", 6, None, false),
        ];
        let st = [
            stream(1, "truehd", None, 6, "jpn", None),
            stream(2, "eac3", None, 6, "jpn", None),
            stream(3, "eac3", None, 6, "eng", None),
        ];
        let p = plan_tracks_with(&t, &st, &langs(&["jpn", "eng"]), true);
        assert_eq!((p.eac3.len(), p.dd_plus_replaced.as_slice()), (1, &[2][..]));
        assert_eq!(p.keep_audio, [1, 3]);

        // DD+ with Atmos is never replaced: the rebuilt one would be plain 5.1
        let t = [
            mkv(1, "audio", "TrueHD", "eng", 8, None, false),
            mkv(
                2,
                "audio",
                "E-AC-3",
                "eng",
                6,
                Some("English - DD+ 5.1"),
                false,
            ),
        ];
        let mut st = [
            stream(1, "truehd", None, 8, "eng", None),
            stream(
                2,
                "eac3",
                Some("Dolby Digital Plus + Dolby Atmos"),
                6,
                "eng",
                None,
            ),
        ];
        let p = plan_tracks_with(&t, &st, &langs(&["eng"]), true);
        assert!(p.eac3.is_empty() && p.dd_plus_replaced.is_empty());
        assert_eq!(p.keep_audio, [1, 2]);
        // Plain DD+ beside it in the same language: left as well, one language at a time
        st[1].profile = None;
        let p = plan_tracks_with(&t, &st, &langs(&["eng"]), true);
        assert_eq!(p.dd_plus_replaced, [2], "without Atmos it's rebuilt");
    }

    #[test]
    fn a_file_that_already_has_dd_plus_gets_no_second_one() {
        // A file Upscale made before: DTS-HD, its DD+ companion, and a DD+ commentary
        let tracks = [
            mkv(0, "video", "AV1", "und", 0, None, false),
            mkv(1, "audio", "DTS-HD Master Audio", "eng", 6, None, false),
            mkv(
                2,
                "audio",
                "E-AC-3",
                "eng",
                6,
                Some("English - DD+ 5.1"),
                false,
            ),
            mkv(3, "audio", "E-AC-3", "eng", 2, Some("Commentary"), false),
        ];
        let streams = [
            stream(1, "dts", Some("DTS-HD MA"), 6, "eng", None),
            stream(2, "eac3", None, 6, "eng", Some("English - DD+ 5.1")),
            stream(3, "eac3", None, 2, "eng", Some("Commentary")),
        ];
        let p = plan_tracks(&tracks, &streams, &langs(&["eng"]));
        assert!(p.eac3.is_empty(), "no second DD+ track");
        assert_eq!(p.keep_audio, [1, 2, 3]);
        let d = default_tracks(&p, &[], AUTO, AUTO);
        assert_eq!(
            (d.eac3, d.audio_id),
            (None, Some(2)),
            "the DD+ already there is default"
        );

        // A commentary DD+ alone doesn't count: a companion is still made
        let p = plan_tracks(
            &[tracks[1].clone(), tracks[3].clone()],
            &[streams[0].clone(), streams[2].clone()],
            &langs(&["eng"]),
        );
        assert_eq!(p.eac3.len(), 1);

        // TrueHD keeps the default over a DD+ already there
        let tracks = [
            mkv(1, "audio", "TrueHD Atmos", "eng", 8, None, false),
            mkv(2, "audio", "E-AC-3", "eng", 6, None, false),
        ];
        let streams = [
            stream(1, "truehd", None, 8, "eng", None),
            stream(2, "eac3", None, 6, "eng", None),
        ];
        let p = plan_tracks(&tracks, &streams, &langs(&["eng"]));
        assert!(p.eac3.is_empty());
        let d = default_tracks(&p, &[], AUTO, AUTO);
        assert_eq!((d.eac3, d.audio_id), (None, Some(1)));
        assert_eq!(p.video_id, 0);
    }

    #[test]
    fn dts_hands_the_default_to_its_dd_plus_companion() {
        let tracks = [
            mkv(1, "audio", "DTS-HD Master Audio", "eng", 6, None, false),
            mkv(2, "audio", "TrueHD", "jpn", 2, None, false),
        ];
        let p = plan_tracks(&tracks, &[], &langs(&["eng", "jpn"]));
        let d = default_tracks(&p, &["eng", "jpn"], AUTO, AUTO);
        assert_eq!((d.eac3, d.audio_id), (Some(0), None), "DTS -> DD+");
        let d = default_tracks(&p, &["eng", "jpn"], "jpn", AUTO);
        assert_eq!((d.eac3, d.audio_id), (None, Some(2)), "TrueHD stays");
    }

    #[test]
    fn drops_other_languages_and_names_commentary() {
        let tracks = [
            mkv(1, "audio", "AC-3", "jpn", 2, None, false),
            mkv(2, "audio", "AC-3", "fre", 6, None, false),
            mkv(
                3,
                "audio",
                "AC-3",
                "eng",
                2,
                Some("Commentary with the director"),
                false,
            ),
            mkv(
                4,
                "subtitles",
                "SubStationAlpha",
                "eng",
                0,
                Some("Signs/Songs"),
                false,
            ),
            mkv(
                5,
                "subtitles",
                "SubStationAlpha",
                "eng",
                0,
                Some("Full"),
                false,
            ),
            mkv(6, "subtitles", "SubStationAlpha", "spa", 0, None, false),
        ];
        let p = plan_tracks(&tracks, &[], &langs(&["eng", "jpn", "und"]));
        assert_eq!(p.keep_audio, [1, 3]);
        assert_eq!(p.dropped_audio().map(|t| t.id).collect::<Vec<_>>(), [2]);
        assert_eq!(p.keep_subs, [4, 5]);
        assert_eq!(
            p.audio_tracks[2].new_name.as_deref(),
            Some("English - DD 2.0 (Commentary)")
        );
        assert!(p.eac3.is_empty());
        let d = default_tracks(&p, &[], "jpn", "eng");
        assert_eq!((d.eac3, d.audio_id, d.sub_id), (None, Some(1), Some(5)));
    }

    /// A DVD rip: an English credits track before the full one, two
    /// 2.0 audio tracks, no statistics tags; mkvmerge indexes the VobSub events.
    fn dvd_with_credits(credits_name: Option<&str>) -> Vec<MkvTrack> {
        let vobsub = |id, name: Option<&str>, events| MkvTrack {
            events: Some(events),
            ..mkv(id, "subtitles", "VobSub", "eng", 0, name, false)
        };
        vec![
            mkv(
                1,
                "audio",
                "AC-3",
                "eng",
                2,
                Some("English - DD 2.0"),
                false,
            ),
            mkv(
                2,
                "audio",
                "AC-3",
                "jpn",
                2,
                Some("Japanese - DD 2.0"),
                false,
            ),
            vobsub(3, credits_name, 26),
            vobsub(4, Some("English Subtitles"), 419),
        ]
    }

    #[test]
    fn a_credits_track_is_never_the_default() {
        let d = auto(&dvd_with_credits(Some("English Credits")));
        assert_eq!(d.audio_id, Some(2), "jpn 2.0 vs eng 2.0");
        assert_eq!(d.sub_id, Some(4), "the full track, not the credits");
        assert_eq!(
            d.sub_reason.as_deref(),
            Some("full subtitles for jpn audio")
        );
        assert!(
            d.sub_names.is_empty(),
            "the credits track is not renamed Signs and Songs: {:?}",
            d.sub_names
        );

        // English audio: no signs track, so nothing on (the credits are not signs)
        let mut tracks = dvd_with_credits(Some("English Credits"));
        tracks[0].audio_channels = 6;
        let d = auto(&tracks);
        assert_eq!((d.sub_id, d.subs_off), (None, true));

        // An explicit language skips it too, and so would a lone credits track
        let p = plan_tracks(&tracks, &[], &langs(&["eng", "jpn"]));
        assert_eq!(default_tracks(&p, &[], "jpn", "eng").sub_id, Some(4));
        let p = plan_tracks(&tracks[..3], &[], &langs(&["eng", "jpn"]));
        assert_eq!(default_tracks(&p, &[], "jpn", "eng").sub_id, None);

        // Neither track is forced
        let p = plan_tracks(&tracks, &[], &langs(&["eng", "jpn"]));
        assert!(p.kept_subs().all(|t| !t.forced));
    }

    #[test]
    fn event_counts_tell_subtitles_apart_without_statistics_tags() {
        // Unnamed tracks: the one with 26 events is signs, the 419-event one is full
        let d = auto(&dvd_with_credits(None));
        assert_eq!(d.sub_id, Some(4));
        assert_eq!(
            d.sub_names,
            [(3, SIGNS_SUBS_NAME.to_string())],
            "#4 is already English Subtitles"
        );
        assert_eq!(
            subtitle_track_name("eng", Some("English Credits"), false),
            "English Credits"
        );
    }

    #[test]
    fn falls_back_to_first_subtitle_when_all_are_signs_or_forced() {
        let tracks = [
            mkv(1, "audio", "FLAC", "jpn", 2, None, false),
            mkv(2, "subtitles", "PGS", "eng", 0, Some("Songs"), false),
            mkv(3, "subtitles", "PGS", "eng", 0, None, true),
        ];
        let p = plan_tracks(&tracks, &[], &langs(&["eng", "jpn"]));
        assert_eq!(default_tracks(&p, &[], "jpn", "eng").sub_id, Some(2));
        let d = default_tracks(&p, &[], "kor", "kor");
        assert_eq!((d.eac3, d.audio_id, d.sub_id), (None, None, None));
    }

    #[test]
    fn all_keeps_every_language() {
        let all = ["all".to_string()];
        assert!(keeps(&all, "kor") && keeps(&all, "chi") && keeps(&all, "und"));
        assert!(!keeps(&["eng".to_string()], "kor"));
    }

    #[test]
    fn keeps_all_audio_when_no_language_matches() {
        let tracks = [mkv(
            1,
            "audio",
            "DTS-HD Master Audio",
            "fre",
            8,
            None,
            false,
        )];
        let audio = [stream(1, "dts", Some("DTS-HD MA"), 8, "fre", None)];
        let p = plan_tracks(&tracks, &audio, &langs(&["eng", "jpn"]));
        assert!(p.audio_fallback);
        assert_eq!(p.keep_audio, [1]);
        assert_eq!(
            p.eac3.len(),
            1,
            "fallback also makes companions for every language"
        );
        let e = &p.eac3[0];
        assert_eq!(
            (e.codec.as_str(), e.out_channels, e.bitrate, e.name.as_str()),
            ("DTS (DTS-HD MA)", 6, "960k", "French - DD+ 5.1")
        );
    }

    #[test]
    fn eac3_selection_and_bitrate() {
        let audio = [
            stream(1, "pcm_s24le", None, 2, "jpn", None),
            stream(2, "ac3", None, 6, "jpn", None),
            stream(3, "flac", None, 6, "eng", Some("Commentary")),
            stream(4, "truehd", None, 8, "ger", None),
        ];
        let p = plan_tracks(
            &[mkv(1, "audio", "PCM", "jpn", 2, None, false)],
            &audio,
            &langs(&["eng", "jpn"]),
        );
        let e: Vec<_> = p
            .eac3
            .iter()
            .map(|e| (e.stream_index, e.bitrate, e.name.as_str()))
            .collect();
        assert_eq!(
            e,
            [
                (1, "320k", "Japanese - DD+ 2.0"),
                (3, "960k", "English - DD+ 5.1 (Commentary)")
            ]
        );
    }
}
