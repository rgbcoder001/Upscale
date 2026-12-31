//! The quality target: a score instead of a CRF. A few moments of a show are upscaled once, then
//! encoded at different CRFs until the highest one that reaches the score is found. The score is
//! VMAF of the encode against the upscaled picture, so it is what the encoder loses, not what the
//! upscaler does. The CRF is kept with the show (`crf.json`): every episode gets the same.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde::{Deserialize, Serialize};

use crate::batch::Batch;
use crate::cmd;
use crate::log::Log;
use crate::pipeline::Control;
use crate::plan::{FilePlan, Route};
use crate::platform::{ProcessGroup, command};
use crate::tools::set::ToolSet;
use crate::tools::svt::EncoderKind;
use crate::trials::{handover, spawn, spawn_topaz};
use crate::{Error, Result};

/// Where the samples are in the film, and the frames of each: long enough for the encoder to use
/// one frame for the next, as in a real encode.
const PLACES: [f64; 5] = [0.15, 0.32, 0.5, 0.67, 0.85];
const FRAMES: u64 = 48;
/// CRFs tried: beyond these a score says little.
const RANGE: (u32, u32) = (6, 45);
/// The most encodes to try.
const TRIES: usize = 6;
/// Points of VMAF a step of CRF costs, before two scores say better.
const SLOPE: f64 = 0.35;

/// A CRF and the score it got.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Tried {
    pub crf: u32,
    pub score: f64,
}

/// The highest CRF that reached `target`, else the lowest tried.
fn best(tried: &[Tried], target: f64) -> Option<Tried> {
    let good = tried.iter().filter(|t| t.score >= target);
    good.max_by_key(|t| t.crf)
        .or_else(|| tried.iter().min_by_key(|t| t.crf))
        .copied()
}

/// Points a step of CRF cost between the last two tries; pictures differ a lot in this.
fn slope(tried: &[Tried]) -> Option<f64> {
    let [.., a, b] = tried else {
        return None;
    };
    let slope = (a.score - b.score) / (b.crf as f64 - a.crf as f64);
    // Scores that hardly differ would send it to the end of the range
    Some(slope.max(0.03))
}

/// The CRF to try next, starting at `start`; `None` when [`best`] can't get better.
fn next(tried: &[Tried], target: f64, start: u32) -> Option<u32> {
    if tried.is_empty() {
        return Some(start.clamp(RANGE.0, RANGE.1));
    }
    if tried.len() >= TRIES {
        return None;
    }
    let good = tried.iter().filter(|t| t.score >= target);
    let good = good.max_by_key(|t| t.crf);
    let short = tried
        .iter()
        .filter(|t| t.score < target && good.is_none_or(|g| t.crf > g.crf))
        .min_by_key(|t| t.crf);
    let (low, high) = (
        good.map_or(RANGE.0, |g| g.crf + 1),
        short.map_or(RANGE.1, |s| s.crf - 1),
    );
    if low > high {
        return None;
    }
    let guess = match (good, short) {
        (Some(g), Some(s)) => {
            let part = (g.score - target) / (g.score - s.score);
            g.crf as f64 + part * (s.crf - g.crf) as f64
        }
        (Some(t), None) | (None, Some(t)) => {
            t.crf as f64 + (t.score - target) / slope(tried).unwrap_or(SLOPE)
        }
        (None, None) => start as f64,
    };
    Some((guess.round().max(0.0) as u32).clamp(low, high))
}

/// Why `p` keeps its CRF, if it does.
fn unsuited(b: &Batch, p: &FilePlan) -> Option<&'static str> {
    if p.route == Route::Handbrake {
        Some("it's encoded with HandBrake")
    } else if p.color().label != "SDR" {
        Some("the score doesn't work for HDR")
    } else if b.resolved.settings.frames > 0 {
        Some("it's a test clip")
    } else {
        None
    }
}

/// What a kept CRF is good for: the show, the target and everything else that decides the size.
fn key(b: &Batch, p: &FilePlan) -> String {
    let s = &b.resolved.settings;
    let show = match crate::episodes::episode(&p.file.name) {
        Some(e) => e.show.to_lowercase(),
        // Files without an episode number share a folder with anything
        None => {
            let folder = p.file.path.parent().unwrap_or(Path::new(""));
            let name = crate::watch::show_name(&p.file.path);
            folder.join(name).to_string_lossy().into_owned()
        }
    };
    let how = if !p.upscale {
        "encode only".to_string()
    } else if s.use_topaz() {
        s.topaz_filter.clone()
    } else {
        format!("{} noise {}", b.model_label, p.noise)
    };
    format!(
        "{show} | {} | {}p | {how} | preset {} | {}",
        s.target_vmaf, p.out_h, s.preset, s.svt_params
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Kept {
    key: String,
    #[serde(flatten)]
    found: Tried,
}

fn load(store: &Path) -> Vec<Kept> {
    std::fs::read_to_string(store)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn save(store: &Path, key: String, found: Tried) -> std::io::Result<()> {
    let mut all = load(store);
    all.retain(|k| k.key != key);
    all.push(Kept { key, found });
    let extra = all.len().saturating_sub(500);
    all.drain(..extra);
    std::fs::write(store, serde_json::to_string_pretty(&all)?)
}

/// Gives `b` the CRF its quality target needs, found with its first video to encode. `store`:
/// where shows' CRFs are kept. When it can't be found, the CRF stays as it is, with a warning.
#[allow(clippy::too_many_arguments)]
pub async fn settle(
    b: &mut Batch,
    tools: &ToolSet,
    vpy: &Path,
    temp: &Path,
    store: &Path,
    control: &Control,
    log: &dyn Log,
    status: &(dyn Fn(&str) + Sync),
) {
    let target = b.resolved.settings.target_vmaf;
    let encodes = |p: &&FilePlan| !matches!(p.route, Route::Skip | Route::Tracks);
    let Some(p) = b.plans.iter().find(encodes).filter(|_| target > 0.0) else {
        return;
    };
    let usual = b.resolved.settings.crf;
    if let Some(why) = unsuited(b, p) {
        log.info(&format!(
            "Quality target: not used for {} ({why}); CRF {usual}",
            p.file.name
        ));
        return;
    }
    let key = key(b, p);
    if let Some(k) = load(store).into_iter().find(|k| k.key == key) {
        log.info(&format!(
            "Quality target: VMAF {target} is CRF {} for this show",
            k.found.crf
        ));
        b.resolved.settings.crf = k.found.crf;
        return;
    }
    let dir = temp.join(format!("target-{}", std::process::id()));
    let search = Search {
        b,
        p,
        tools,
        vpy,
        dir: &dir,
        control,
    };
    let found = search.run(target, log, status).await;
    let _ = std::fs::remove_dir_all(&dir);
    match found {
        Ok(found) => {
            let short = if found.score < target {
                " (as close as it gets)"
            } else {
                ""
            };
            log.info(&format!(
                "Quality target: CRF {} for this show, VMAF {:.1}{short}",
                found.crf, found.score
            ));
            if let Err(e) = save(store, key, found) {
                log.warn(&format!("The show's CRF couldn't be saved: {e}"));
            }
            b.resolved.settings.crf = found.crf;
        }
        // The job itself then ends as cancelled
        Err(_) if control.is_cancelled() => {}
        Err(e) => log.warn(&format!(
            "Quality target: no CRF found ({e}); using CRF {usual}"
        )),
    }
}

struct Search<'a> {
    b: &'a Batch,
    p: &'a FilePlan,
    tools: &'a ToolSet,
    vpy: &'a Path,
    dir: &'a Path,
    control: &'a Control,
}

impl Search<'_> {
    async fn run(
        &self,
        target: f64,
        log: &dyn Log,
        status: &(dyn Fn(&str) + Sync),
    ) -> Result<Tried> {
        std::fs::create_dir_all(self.dir)?;
        status("Quality target: preparing samples of the show ...");
        let samples = self.samples().await?;
        let mut tried: Vec<Tried> = Vec::new();
        while let Some(crf) = next(&tried, target, self.b.resolved.settings.crf) {
            status(&format!("Quality target: trying CRF {crf} ..."));
            let score = self.score(&samples, crf).await?;
            log.info(&format!("  Quality target: CRF {crf} is VMAF {score:.2}"));
            tried.push(Tried { crf, score });
        }
        best(&tried, target).ok_or_else(|| Error::Tool("nothing was encoded".into()))
    }

    /// Waits for the last process of a chain; its error output when it fails.
    async fn finish(
        &self,
        group: ProcessGroup,
        before: Vec<tokio::process::Child>,
        last: tokio::process::Child,
    ) -> Result<String> {
        let out = tokio::select! {
            o = last.wait_with_output() => o.map_err(Error::from),
            () = self.control.wait_cancelled() => Err(Error::Tool("Stopped.".into())),
        };
        group.kill();
        for mut c in before {
            let _ = c.wait().await;
        }
        let out = out?;
        let log = String::from_utf8_lossy(&out.stderr).into_owned();
        if !out.status.success() {
            let last = log.lines().last().unwrap_or("no reason given");
            return Err(Error::Tool(last.trim().into()));
        }
        Ok(log)
    }

    /// The moments of the film as the encoder will get them, stored without loss.
    async fn samples(&self) -> Result<PathBuf> {
        let (b, p) = (self.b, self.p);
        let s = &b.resolved.settings;
        let kept = if p.ivtc_mode == "decimate" { 0.8 } else { 1.0 };
        let total = (p.src.duration * p.src.frame_rate * kept) as u64;
        // A short clip is one sample, from its start
        let places: &[f64] = if total > FRAMES * 2 * PLACES.len() as u64 {
            &PLACES
        } else {
            &[0.0]
        };
        let mut clip = b.clone();
        clip.resolved.settings.frames = FRAMES;
        let mlrt = self.tools.mlrt.clone().unwrap_or_default();
        let mut list = String::new();
        for (i, at) in places.iter().enumerate() {
            let mut plan = p.clone();
            plan.start = (total as f64 * at) as i64;
            let deband = s.deband && self.tools.deband;
            let script = cmd::vpy_args(&clip, &plan, &mlrt, &self.tools.mlrt_root, deband);
            let group = ProcessGroup::new()?;
            let args = cmd::vspipe_y4m_args(&script, self.vpy);
            let mut last = spawn(&group, &self.tools.vspipe, &args, vec![], Stdio::null())?;
            let mut before = Vec::new();
            if s.use_topaz() {
                let topaz = self
                    .tools
                    .topaz
                    .as_ref()
                    .ok_or_else(|| Error::Tool("Topaz Video AI isn't set up".into()))?;
                let input = handover(&mut last)?;
                let size = (p.out_w, p.out_h);
                let next = spawn_topaz(&group, topaz, &s.topaz_filter, size, input)?;
                before.push(std::mem::replace(&mut last, next));
            }
            let name = format!("sample-{i}.mkv");
            let args = cmd::lossless_args(&self.dir.join(&name));
            let keep = command(&self.tools.ffmpeg, &args)
                .stdin(handover(&mut last)?)
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()?;
            group.add(&keep)?;
            before.push(last);
            self.finish(group, before, keep).await?;
            list.push_str(&format!("file '{name}'\n"));
        }
        let list_file = self.dir.join("samples.txt");
        std::fs::write(&list_file, list)?;
        Ok(list_file)
    }

    /// VMAF of the samples encoded at `crf`.
    async fn score(&self, samples: &Path, crf: u32) -> Result<f64> {
        let mut s = self.b.resolved.settings.clone();
        s.crf = crf;
        let vc = self.p.color();
        let out = self.dir.join("try.ivf");
        let group = ProcessGroup::new()?;
        let args = cmd::samples_y4m_args(samples);
        let mut frames = spawn(&group, &self.tools.ffmpeg, &args, vec![], Stdio::null())?;
        let enc = &self.tools.encoder;
        let args: Vec<OsString> = match enc.kind {
            EncoderKind::SvtApp => cmd::svt_app_args(&s, &vc, &out),
            EncoderKind::Ffmpeg => cmd::ffmpeg_svt_args(&s, &vc, None, &out),
        };
        let encoder = command(&enc.path, &args)
            .stdin(handover(&mut frames)?)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        group.add(&encoder)?;
        self.finish(group, vec![frames], encoder).await?;

        let group = ProcessGroup::new()?;
        // Each thread keeps 4K frames of its own: more would take several GB
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(6));
        let args = cmd::samples_vmaf_args(&out, samples, threads);
        let judge = command(&self.tools.ffmpeg, &args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        group.add(&judge)?;
        let log = self.finish(group, vec![], judge).await?;
        cmd::parse_vmaf(&log).ok_or_else(|| Error::Tool("this FFmpeg can't measure VMAF".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Searches against an encoder that scores `f(crf)`: the CRF found and the encodes it took.
    fn search(target: f64, start: u32, f: impl Fn(f64) -> f64) -> (u32, usize) {
        let mut tried = Vec::new();
        while let Some(crf) = next(&tried, target, start) {
            assert!(tried.iter().all(|t: &Tried| t.crf != crf), "tried twice");
            let score = f(crf as f64);
            tried.push(Tried { crf, score });
        }
        (best(&tried, target).unwrap().crf, tried.len())
    }

    #[test]
    fn finds_the_highest_crf_that_reaches_the_target() {
        // Like real encodes: slow at first, then faster
        let live = |crf: f64| 99.0 - 0.004 * crf * crf;
        // Measured on a smooth cartoon, which hardly suffers
        let smooth = |crf: f64| 97.2 - 0.0018 * crf * crf;
        for (real, targets) in [
            (&live as &dyn Fn(f64) -> f64, [92.0, 95.0, 97.0, 98.0]),
            (&smooth, [94.0, 95.0, 96.0, 97.0]),
        ] {
            for target in targets {
                let want = (RANGE.0..=RANGE.1)
                    .filter(|c| real(*c as f64) >= target)
                    .max()
                    .unwrap();
                for start in [14, 16, 30] {
                    let (crf, _) = search(target, start, real);
                    assert_eq!(crf, want, "VMAF {target} from CRF {start}");
                }
            }
        }
    }

    #[test]
    fn a_target_out_of_reach_gets_the_nearest_crf() {
        assert_eq!(search(99.5, 16, |c| 99.0 - 0.1 * c).0, RANGE.0);
        assert_eq!(search(50.0, 16, |c| 99.0 - 0.1 * c).0, RANGE.1);
    }

    #[test]
    fn a_show_s_crf_is_kept_and_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("crf.json");
        let found = |crf| Tried { crf, score: 95.2 };
        save(&store, "a".into(), found(20)).unwrap();
        save(&store, "b".into(), found(22)).unwrap();
        save(&store, "a".into(), found(24)).unwrap();
        let kept: Vec<_> = load(&store)
            .into_iter()
            .map(|k| (k.key, k.found.crf))
            .collect();
        assert_eq!(kept, [("b".to_string(), 22), ("a".to_string(), 24)]);
    }
}
