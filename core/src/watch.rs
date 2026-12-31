//! The watch folder: videos that arrive in it are queued by themselves, with the watch folder's
//! profile, the Settings defaults and the Proteus settings saved for their show.
//!
//! What was there when the folder was chosen is left alone, and so is everything queued once:
//! `watched.json` remembers it, so files that arrive while the app is closed are still found.
//! Names are remembered without their extension, because a replaced source (`01.avi` that became
//! `01.mkv`) must not be upscaled again.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::ProfileId;
use crate::queue::{AppSettings, OriginalFile, ProteusPreset};

/// How often the folder is looked at.
pub const EVERY: Duration = Duration::from_secs(10);
/// A file is queued once it hasn't changed for this long: until then it's still being copied.
pub const SETTLED: Duration = Duration::from_secs(30);

/// What the watcher has seen, kept in `watched.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Seen {
    pub folder: PathBuf,
    pub names: BTreeSet<PathBuf>,
}

/// A file as one look found it: size and time of the last change.
type Look = (u64, i64);

/// Watches one folder. [`Watcher::look`] does all of it and is given the time, for the tests.
#[derive(Debug, Default)]
pub struct Watcher {
    pub seen: Option<Seen>,
    /// Files that may still be growing, and since when they look the same.
    settling: HashMap<PathBuf, (Look, Instant)>,
}

fn key(file: &Path) -> PathBuf {
    file.with_extension("")
}

/// The videos below `folder`, or `None` when it can't be read (a drive that's out of reach).
fn videos(folder: &Path, skip: &[PathBuf]) -> Option<Vec<(PathBuf, Look)>> {
    std::fs::read_dir(folder).ok()?;
    let mut found = Vec::new();
    for dir in crate::files::video_folders(folder, &skip[0]) {
        if skip.iter().any(|s| dir.starts_with(s)) {
            continue;
        }
        for f in crate::files::list_videos(&dir).unwrap_or_default() {
            // Upscale's own unfinished files
            if !f.stem().ends_with(".partial") {
                found.push((f.path, (f.size, f.mtime_ticks)));
            }
        }
    }
    Some(found)
}

impl Watcher {
    pub fn new(seen: Option<Seen>) -> Self {
        Self {
            seen,
            ..Self::default()
        }
    }

    /// The files in `folder` to queue now. `skip`: folders below it that aren't looked into (the
    /// output folder first). `ours`: files the queue has or made.
    pub fn look(
        &mut self,
        folder: &Path,
        skip: &[PathBuf],
        ours: &[PathBuf],
        now: Instant,
    ) -> Vec<PathBuf> {
        let Some(found) = videos(folder, skip) else {
            return Vec::new();
        };
        let Some(seen) = self.seen.as_mut().filter(|s| s.folder == folder) else {
            self.settling.clear();
            self.seen = Some(Seen {
                folder: folder.into(),
                names: found.iter().map(|(f, _)| key(f)).collect(),
            });
            return Vec::new();
        };
        for f in ours.iter().filter(|f| f.starts_with(folder)) {
            seen.names.insert(key(f));
        }
        let new: Vec<_> = found
            .into_iter()
            .filter(|(f, _)| !seen.names.contains(&key(f)))
            .collect();
        self.settling
            .retain(|f, _| new.iter().any(|(path, _)| path == f));
        let mut ready = Vec::new();
        for (file, look) in new {
            let (was, since) = self
                .settling
                .entry(file.clone())
                .or_insert_with(|| (look, now));
            if *was != look {
                (*was, *since) = (look, now);
            } else if look.0 > 0 && now.duration_since(*since) >= SETTLED {
                ready.push(file);
            }
        }
        for f in &ready {
            seen.names.insert(key(f));
            self.settling.remove(f);
        }
        ready
    }
}

/// Mirrors `showName` in app/src/queue/proteus.ts: the name before "S01E02", or the folder above
/// "Season 1".
pub fn show_name(path: &Path) -> String {
    static GENERIC: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(season|series|specials?|disc|volume|vol)\b[\s._-]*\d*$").expect("regex")
    });
    static CUTS: LazyLock<[Regex; 4]> = LazyLock::new(|| {
        [
            r"(?i)\.(mkv|mp4|m4v|avi|ts|m2ts|mov|webm|vob|mpg|mpeg|wmv)$",
            r"^\[[^\]]*\]\s*",
            r"(?i)[\s._-]*\b(S\d{1,2}[\s._-]*E\d{1,3}|\d{1,2}x\d{2,3}|(Season|Series)[\s._-]*\d+|S\d{1,2})\b.*$",
            r"(?i)\s+-\s+\d{1,4}(v\d)?\b.*$",
        ]
        .map(|r| Regex::new(r).expect("regex"))
    });
    static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[._]+").expect("regex"));
    let mut parts: Vec<String> = path
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(n) => Some(n.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    let mut name = parts.pop().unwrap_or_default();
    while GENERIC.is_match(&name)
        && let Some(up) = parts.pop()
    {
        name = up;
    }
    for cut in CUTS.iter() {
        name = cut.replace(&name, "").into_owned();
    }
    SPACES.replace_all(&name, " ").trim().to_string()
}

/// The show of a file, by its own name if that has one, else by its folder's.
pub fn show_of(file: &Path) -> String {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    match crate::episodes::episode(&name) {
        Some(e) => e.show,
        None => file.parent().map(show_name).unwrap_or_default(),
    }
}

/// The Proteus settings saved for a file's show: by its own name, else its folder's
/// (`Show/Season 1/01.mkv`).
fn preset<'a>(presets: &'a [ProteusPreset], file: &Path) -> Option<&'a ProteusPreset> {
    let named = |path: &Path| {
        let show = show_name(path).to_lowercase();
        presets
            .iter()
            .find(|p| p.name.trim().to_lowercase() == show)
    };
    named(file).or_else(|| file.parent().and_then(named))
}

/// The job options of a watched file: what the Add sheet would start with for it.
pub fn options(s: &AppSettings, file: &Path) -> Map<String, Value> {
    let mut o = Map::new();
    o.insert("Content".into(), json!(s.watch_profile));
    if matches!(s.watch_profile, ProfileId::AnimeTopaz | ProfileId::Cg) {
        if let Some(p) = preset(&s.proteus_presets, file).filter(|p| !p.filter.trim().is_empty()) {
            o.insert("TopazFilter".into(), json!(p.filter.trim()));
        }
        if let Some(p) = s.default_preset {
            o.insert("Preset".into(), json!(p));
        }
    }
    match s.original_file {
        OriginalFile::Keep => {}
        OriginalFile::Delete => {
            o.insert("DeleteSource".into(), json!(true));
        }
        OriginalFile::Replace => {
            o.insert("ReplaceSource".into(), json!(true));
        }
    }
    if s.drop_lossless {
        o.insert("DropLossless".into(), json!(true));
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder {
        dir: tempfile::TempDir,
        start: Instant,
        watcher: Watcher,
        ours: Vec<PathBuf>,
    }

    impl Folder {
        fn new() -> Self {
            Self {
                dir: tempfile::tempdir().unwrap(),
                start: Instant::now(),
                watcher: Watcher::default(),
                ours: Vec::new(),
            }
        }
        fn put(&self, name: &str, text: &str) {
            let file = self.dir.path().join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        /// The names found `secs` after the start.
        fn at(&mut self, secs: u64) -> Vec<String> {
            let root = self.dir.path().to_path_buf();
            let skip = [root.join("Upscaled"), root.join("rips")];
            let now = self.start + Duration::from_secs(secs);
            self.watcher
                .look(&root, &skip, &self.ours, now)
                .iter()
                .map(|f| {
                    let name = f.strip_prefix(&root).unwrap().to_string_lossy();
                    name.replace('\\', "/")
                })
                .collect()
        }
    }

    #[test]
    fn only_new_and_finished_files_are_queued_once() {
        let mut f = Folder::new();
        f.put("old.mkv", "x");
        assert!(f.at(0).is_empty());
        f.put("Show/Season 1/01.mkv", "part");
        f.put("notes.txt", "x");
        f.put("empty.mkv", "");
        f.put("Upscaled/done.mkv", "x");
        f.put("rips/raw.mkv", "x");
        f.put("Show/02.partial.mkv", "x");
        assert!(f.at(10).is_empty());
        f.put("Show/Season 1/01.mkv", "part and more");
        assert!(f.at(39).is_empty(), "it grew");
        assert!(f.at(60).is_empty(), "21 seconds unchanged");
        assert_eq!(f.at(69), ["Show/Season 1/01.mkv"]);
        assert!(f.at(200).is_empty(), "not twice");
    }

    #[test]
    fn a_replaced_source_and_the_queue_s_own_files_are_not_new() {
        let mut f = Folder::new();
        f.at(0);
        f.put("01.avi", "x");
        f.at(10);
        assert_eq!(f.at(40), ["01.avi"]);
        std::fs::remove_file(f.dir.path().join("01.avi")).unwrap();
        f.at(50);
        f.put("01.mkv", "upscaled");
        f.put("made.mkv", "x");
        f.ours.push(f.dir.path().join("made.mkv"));
        f.at(60);
        assert!(f.at(100).is_empty());
    }

    #[test]
    fn a_restart_finds_what_arrived_meanwhile_and_a_new_folder_starts_over() {
        let mut f = Folder::new();
        f.put("old.mkv", "x");
        f.at(0);
        let saved = serde_json::to_string(&f.watcher.seen).unwrap();
        f.put("new.mkv", "x");
        f.watcher = Watcher::new(serde_json::from_str(&saved).unwrap());
        f.at(100);
        assert_eq!(f.at(130), ["new.mkv"]);
        // A folder out of reach changes nothing
        let seen = f.watcher.seen.clone();
        let gone = f.dir.path().join("gone");
        let skip = [PathBuf::from("/nowhere")];
        assert!(f.watcher.look(&gone, &skip, &[], f.start).is_empty());
        assert_eq!(f.watcher.seen, seen);
        // Another folder: what's in it now is left alone
        let other = tempfile::tempdir().unwrap();
        std::fs::write(other.path().join("there.mkv"), "x").unwrap();
        for secs in [0, 100] {
            let now = f.start + Duration::from_secs(secs);
            assert!(f.watcher.look(other.path(), &skip, &[], now).is_empty());
        }
    }

    #[test]
    fn shows_are_named_as_in_the_add_sheet() {
        for (path, show) in [
            (
                "/media/Sample Show/Season 1/Sample.Show.S01E02.1080p.mkv",
                "Sample Show",
            ),
            ("/media/Sample Show/Season 1", "Sample Show"),
            ("[Group] Sample Show - 03v2 [1080p].mkv", "Sample Show"),
            ("Sample Show 1x02.mkv", "Sample Show"),
            ("Sample_Film_2003.mkv", "Sample Film 2003"),
        ] {
            assert_eq!(show_name(Path::new(path)), show, "{path}");
        }
    }

    #[test]
    fn a_file_gets_its_show_s_preset_and_the_defaults() {
        let mut s = AppSettings {
            proteus_presets: vec![ProteusPreset {
                name: "Sample Show".into(),
                filter: "model=prob-4:noise=0.2".into(),
            }],
            default_preset: Some(4),
            original_file: OriginalFile::Replace,
            drop_lossless: true,
            ..AppSettings::default()
        };
        let of = |s: &AppSettings, f: &str| Value::Object(options(s, Path::new(f)));
        let all = json!({ "Content": "anime-topaz", "TopazFilter": "model=prob-4:noise=0.2",
            "Preset": 4, "ReplaceSource": true, "DropLossless": true });
        assert_eq!(of(&s, "in/sample.show.S01E02.mkv"), all);
        assert_eq!(
            of(&s, "in/Sample Show/Season 1/01.mkv"),
            all,
            "by its folder"
        );
        assert!(of(&s, "in/Other S01E02.mkv").get("TopazFilter").is_none());
        s.watch_profile = ProfileId::Live;
        s.original_file = OriginalFile::Keep;
        s.drop_lossless = false;
        assert_eq!(
            of(&s, "in/Sample Show S01E02.mkv"),
            json!({ "Content": "live" })
        );
    }
}
