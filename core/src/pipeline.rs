//! Running a batch: for each planned file the script's steps (lines 1300–1649), with the pump
//! for progress and pause, a process group per job for cancel, and events for the UI.

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use futures_util::stream::FuturesUnordered;
use futures_util::{StreamExt, stream};
use regex::Regex;
use tokio::io::{AsyncBufReadExt, AsyncReadExt};
use tokio::sync::{mpsc, watch};

use crate::batch::Batch;
use crate::chunks::{self, ChunkState, WorkDir};
use crate::claim::{BUSY_PREFIX, Claim, host_name};
use crate::cmd::{self, NewTrack};
use crate::color::video_color;
use crate::disk::{GB, free_space, space_needed, temp_needed};
use crate::event::{Event, Stage};
use crate::hdr::Dynamic;
use crate::log::Log;
use crate::picture;
use crate::plan::{FilePlan, Route};
use crate::platform::{ProcessGroup, command, resume, suspend};
use crate::process::Runner;
use crate::pump::{Rate, pump};
use crate::report::noise_label;
use crate::tools::install::Installer;
use crate::tools::set::ToolSet;
use crate::tools::svt::EncoderKind;
use crate::tools::vapoursynth::{info_fps, info_frames};
use crate::tracks::default_tracks;
use crate::transfer;
use crate::util::{fmt_n, parse_rational};

pub type Events = mpsc::UnboundedSender<Event>;

/// Pause, cancel and "stop after the current file", shared with whoever drives the batch.
pub struct Control {
    paused: watch::Sender<bool>,
    cancelled: watch::Sender<bool>,
    stop_after: AtomicBool,
    /// Paused at some time since [`Control::take_was_paused`].
    was_paused: AtomicBool,
}

impl Control {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            paused: watch::Sender::new(false),
            cancelled: watch::Sender::new(false),
            stop_after: AtomicBool::new(false),
            was_paused: AtomicBool::new(false),
        })
    }
    /// Pauses the video stage by not reading frames (GPU memory stays allocated).
    pub fn pause(&self) {
        self.was_paused.store(true, Ordering::Relaxed);
        self.paused.send_replace(true);
    }
    /// Whether it was paused, or still is, since the last time this was asked.
    pub(crate) fn take_was_paused(&self) -> bool {
        self.was_paused.swap(false, Ordering::Relaxed) || self.is_paused()
    }
    pub fn resume(&self) {
        self.paused.send_replace(false);
    }
    pub fn is_paused(&self) -> bool {
        *self.paused.borrow()
    }
    /// Kills the running job; its partial outputs are deleted.
    pub fn cancel(&self) {
        self.resume();
        self.cancelled.send_replace(true);
    }
    pub fn is_cancelled(&self) -> bool {
        *self.cancelled.borrow()
    }
    pub fn stop_after_current(&self, on: bool) {
        self.stop_after.store(on, Ordering::Relaxed);
    }
    pub fn stopping(&self) -> bool {
        self.stop_after.load(Ordering::Relaxed)
    }
    /// Whether the run is paused, as it changes.
    pub(crate) fn paused(&self) -> watch::Receiver<bool> {
        self.paused.subscribe()
    }
    pub(crate) async fn wait_cancelled(&self) {
        let mut rx = self.cancelled.subscribe();
        let _ = rx.wait_for(|c| *c).await;
    }
}

/// What a batch run needs.
pub struct RunEnv<'a> {
    pub batch: &'a Batch,
    pub tools: ToolSet,
    pub vpy: PathBuf,
    pub runner: &'a dyn Runner,
    /// Installs HandBrakeCLI on the first 4K file.
    pub installer: &'a Installer<'a>,
    /// The batch log.
    pub log: &'a dyn Log,
    pub events: Events,
    pub control: Arc<Control>,
    pub keep_ivf: bool,
    /// Chunk work folders and EAC3 temp files.
    pub temp_dir: PathBuf,
    /// The job was interrupted before: append to its log instead of starting a new one.
    pub restart: bool,
    /// Chunks encoded at the same time on encode-only jobs (1–3; 1 = one after another).
    pub parallel_chunks: u32,
    /// Chunks upscaled with Topaz at the same time (1–2).
    pub proteus_at_once: u32,
}

/// The most chunks encoded at once.
pub const MAX_PARALLEL_CHUNKS: u32 = 3;
/// The most chunks upscaled with Topaz at once.
pub const MAX_PROTEUS: u32 = 2;

/// Topaz takes this long to its first frame, which the next chunk can spend while the current
/// one's last frames are made.
const TOPAZ_START: f64 = 5.0;

/// Whether another chunk may start. `left` has the frames still to come of each chunk that is
/// running. With `overlap` (frames), one more may start once a running chunk is that close to
/// its end: the GPU is about to be free, and only its encoder and checks are still to finish.
fn may_start(left: &[u64], at_once: usize, overlap: Option<u64>) -> bool {
    match overlap {
        None => left.len() < at_once,
        Some(near) => left.len() <= at_once && left.iter().filter(|l| **l > near).count() < at_once,
    }
}

/// One line of the summary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobResult {
    pub file: String,
    pub result: String,
    pub time: String,
}

enum Outcome {
    /// The file, and what the user should know about it.
    Done(PathBuf, Option<String>),
    Skipped(String),
    Failed(String),
    /// Not enough disk space: the batch stops.
    StopBatch(String),
    Cancelled,
}

#[derive(Debug)]
enum JobError {
    Cancelled,
    Io(std::io::Error),
}

impl From<std::io::Error> for JobError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

/// The job's log file plus the batch log (the script's `Write-Log` writes both).
struct EpisodeLog<'a> {
    batch: &'a dyn Log,
    file: Mutex<File>,
    path: PathBuf,
    job_id: String,
    events: Events,
}

impl EpisodeLog<'_> {
    /// An append handle for a child process's output.
    fn stdio(&self) -> std::io::Result<Stdio> {
        Ok(OpenOptions::new()
            .append(true)
            .create(true)
            .open(&self.path)?
            .into())
    }
    fn raw(&self, text: &str) {
        let _ = writeln!(self.file.lock().expect("log lock"), "{text}");
    }
}

impl Log for EpisodeLog<'_> {
    fn info(&self, msg: &str) {
        self.batch.info(msg);
        let _ = writeln!(
            self.file.lock().expect("log lock"),
            "[{}] {msg}",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S")
        );
        let _ = self.events.send(Event::Log {
            job_id: self.job_id.clone(),
            line: msg.to_string(),
        });
    }
}

fn hms(d: Duration) -> String {
    let s = d.as_secs();
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

static NON_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\W").expect("valid regex"));
static NOT_SAFE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\w\-]").expect("valid regex"));
static HB_PROGRESS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"Encoding: task \d+ of \d+, ([\d.]+) %(?: \(([\d.]+) fps)?").expect("valid regex")
});

/// Resumable (chunked) encoding for this file: on, the upscale route, and long enough for
/// two chunks. Frames are estimated from the source (4 in 5 after decimation).
fn uses_chunks(s: &crate::settings::Settings, p: &FilePlan) -> bool {
    let fps = if p.ivtc_mode == "decimate" {
        p.src.frame_rate * 0.8
    } else {
        p.src.frame_rate
    };
    let frames = if s.frames > 0 {
        s.frames
    } else {
        (p.src.duration * fps) as u64
    };
    if !s.resumable_encoding {
        return false;
    }
    match p.route {
        Route::Upscale => chunks::worth_chunking(frames, fps.max(1.0)),
        // Pieces are found by time, which needs a steady frame rate
        Route::Handbrake => {
            let average = source_rate(&p.src);
            s.frames == 0
                && (average / p.src.frame_rate.max(1.0) - 1.0).abs() < 0.001
                && chunks::worth_chunking_of(frames, average, chunks::HANDBRAKE_TARGET_SECS)
        }
        _ => false,
    }
}

/// Output name: the source name, plus `_test_<model>_<start>` for a test clip.
/// Where a job's finished file goes: its `OutputDir`, else the output folder.
pub fn final_dir(b: &Batch, out_dir: &Path) -> PathBuf {
    b.resolved
        .settings
        .output_dir
        .clone()
        .unwrap_or_else(|| out_dir.to_path_buf())
}

pub fn output_base(b: &Batch, p: &FilePlan) -> String {
    let mut base = p.file.stem();
    if b.resolved.settings.frames > 0 {
        let model = Path::new(&b.model_label)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        base.push_str(&format!(
            "_test_{}_{}",
            NON_WORD.replace_all(&model, "_"),
            p.start
        ));
    }
    base
}

/// Runs a command to completion with stdout and stderr appended to the episode log.
async fn run_logged(
    exe: &Path,
    args: &[OsString],
    ep: &EpisodeLog<'_>,
    control: &Control,
) -> Result<Option<i32>, JobError> {
    let group = ProcessGroup::new()?;
    let mut child = command(exe, args)
        .stdin(Stdio::null())
        .stdout(ep.stdio()?)
        .stderr(ep.stdio()?)
        .spawn()?;
    group.add(&child)?;
    tokio::select! {
        status = child.wait() => Ok(status?.code()),
        _ = control.wait_cancelled() => { group.kill(); Err(JobError::Cancelled) }
    }
}

/// `words`, then `files`, as arguments.
fn os_args(words: &[&str], files: &[&Path]) -> Vec<OsString> {
    let files = files.iter().map(|f| f.as_os_str().to_owned());
    words.iter().map(OsString::from).chain(files).collect()
}

/// The scene-by-scene HDR that `source` has and `made` doesn't.
fn lost_hdr(source: &crate::probe::SourceInfo, made: &crate::probe::SourceInfo) -> Option<String> {
    let lost: Vec<&str> = [
        (source.dv_profile.is_some() && made.dv_profile.is_none()).then_some("Dolby Vision"),
        (source.hdr10_plus && !made.hdr10_plus).then_some("HDR10+"),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!lost.is_empty()).then(|| lost.join(" or "))
}

/// Where the source's Dolby Vision and HDR10+ wait for the encode of `base`.
fn hdr_dir(temp: &Path, base: &str) -> PathBuf {
    temp.join(format!("{base}.hdr"))
}

/// Runs a command and captures stdout and stderr.
async fn run_capture(
    exe: &Path,
    args: &[OsString],
    control: &Control,
) -> Result<(Option<i32>, String, String), JobError> {
    let (code, out, err) = run_bytes(exe, args, Stdio::null(), control).await?;
    Ok((code, String::from_utf8_lossy(&out).into_owned(), err))
}

/// [`run_capture`] with an input and stdout as bytes.
async fn run_bytes(
    exe: &Path,
    args: &[OsString],
    input: Stdio,
    control: &Control,
) -> Result<(Option<i32>, Vec<u8>, String), JobError> {
    let group = ProcessGroup::new()?;
    let child = command(exe, args)
        .stdin(input)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    group.add(&child)?;
    tokio::select! {
        out = child.wait_with_output() => {
            let out = out?;
            Ok((out.status.code(), out.stdout, String::from_utf8_lossy(&out.stderr).into_owned()))
        }
        _ = control.wait_cancelled() => { group.kill(); Err(JobError::Cancelled) }
    }
}

/// Where the finished file is built before it's copied to `partial`'s folder: next to the
/// encoded video, when that's a different folder (the output folder for this job is often a
/// network share, while the video sits on a local drive). None: mux straight to `partial`.
fn mux_staging(video_out: &Path, base: &str, partial: &Path) -> Option<PathBuf> {
    (video_out.parent() != partial.parent())
        .then(|| video_out.with_file_name(format!("{base}.mux.mkv")))
}

/// Waits before running mkvmerge again after it failed: a network share that dropped
/// mid-write is usually back by then. Inputs that mkvmerge can't read fail every time, so
/// this stays short.
const MUX_RETRY_WAITS: [Duration; 2] = [Duration::from_secs(60), Duration::from_secs(300)];

/// Renames `from` to `to`, or copies and deletes it when they're on different drives.
async fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    let (f, t) = (from.to_path_buf(), to.to_path_buf());
    tokio::task::spawn_blocking(move || std::fs::copy(&f, &t))
        .await
        .map_err(std::io::Error::other)??;
    std::fs::remove_file(from)
}

/// The container's duration in seconds; 0 when ffprobe doesn't report one.
async fn format_duration(ffprobe: &Path, file: &Path, control: &Control) -> Result<f64, JobError> {
    let args: Vec<OsString> = [
        "-v",
        "error",
        "-show_entries",
        "format=duration",
        "-of",
        "csv=p=0",
    ]
    .map(OsString::from)
    .into_iter()
    .chain([file.as_os_str().to_owned()])
    .collect();
    let (_, out, _) = run_capture(ffprobe, &args, control).await?;
    Ok(out.trim().parse().unwrap_or(0.0))
}

/// Why a film couldn't be encoded in pieces.
enum Pieces {
    /// Something went wrong that would go wrong in one piece too.
    Failed(String),
    /// HandBrake's pieces don't line up with this source's frames.
    DontFit(String),
}

/// What an encode's picture is compared with ([`RunEnv::check_picture`]).
#[derive(Clone, Copy)]
enum Reference<'a> {
    /// The upscale script with these arguments: the frames the encode was made from.
    Script(&'a [OsString]),
    /// The source file itself, starting this many seconds in (HandBrake).
    Source(f64),
}

/// Encoded packets in the first video stream.
async fn count_frames(ffprobe: &Path, file: &Path, control: &Control) -> Result<u64, JobError> {
    let (_, out, _) = run_capture(ffprobe, &cmd::count_packets_args(file), control).await?;
    Ok(cmd::parse_packet_count(&out).unwrap_or(0))
}

/// The source's frame rate: the average when ffprobe has one.
fn source_rate(src: &crate::probe::SourceInfo) -> f64 {
    if src.avg_frame_rate > 0.0 {
        src.avg_frame_rate
    } else {
        src.frame_rate
    }
}

/// Where a HandBrake encode starts in the source, in seconds: 0 unless it's a test clip.
fn handbrake_start(s: &crate::settings::Settings, p: &FilePlan) -> f64 {
    if s.frames > 0 {
        p.start.max(0) as f64 / source_rate(&p.src).max(1.0)
    } else {
        0.0
    }
}

/// The first video stream's frame rate; 0 when ffprobe doesn't report one.
async fn video_rate(ffprobe: &Path, file: &Path, control: &Control) -> Result<f64, JobError> {
    let (_, out, _) = run_capture(ffprobe, &cmd::rate_args(file), control).await?;
    Ok(out
        .trim()
        .split(',')
        .find_map(parse_rational)
        .unwrap_or(0.0))
}

/// Whether a frame count from the file's tags can be trusted: it must agree with the length
/// and frame rate ffprobe reported, within half a percent. Tags can be stale (a file cut or
/// remuxed by a tool that copies them), and a wrong count would fail a finished encode.
fn plausible_frames(frames: u64, seconds: f64, fps: f64) -> bool {
    frames > 0
        && seconds > 0.0
        && fps > 0.0
        && (frames as f64 / (seconds * fps) - 1.0).abs() <= 0.005
}

/// The encode's frame rate when it's more than 1% from `expected`. Every frame can be there at the
/// wrong speed, which the frame count can't see: the source reader once gave 10.9 fps for a
/// 23.976 film, and the picture ran at under half speed against correct audio.
fn wrong_rate(frames: u64, seconds: f64, expected: f64) -> Option<f64> {
    if frames == 0 || seconds <= 0.0 || expected <= 0.0 {
        return None;
    }
    let rate = frames as f64 / seconds;
    ((rate / expected - 1.0).abs() > 0.01).then_some(rate)
}

/// How many chunks the job has: one past the highest pending chunk, or the work folder's plan.
fn work_chunks(work: &WorkDir, pending: &[(usize, u64, u64)]) -> usize {
    let state: Option<chunks::ChunkState> = std::fs::read_to_string(work.0.join("chunks.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok());
    state
        .map_or(0, |st| st.chunks.len())
        .max(pending.iter().map(|c| c.0 + 1).max().unwrap_or(0))
}

/// No new frame for this long, while not paused, means the upscaler or the encoder hangs.
/// The job then fails instead of waiting for ever (and holding its claim, so no other machine
/// takes it); a chunked encode continues from its last finished chunk when it's retried.
const STALL_AFTER: Duration = Duration::from_secs(15 * 60);
/// Before the first frame there's more to wait for: a first run builds the TensorRT engine,
/// and Topaz may download its models.
const STALL_BEFORE_FIRST: Duration = Duration::from_secs(45 * 60);

/// Notices when progress stops.
struct Stall {
    seen: u64,
    since: Instant,
}

impl Stall {
    fn new(now: Instant) -> Self {
        Self {
            seen: 0,
            since: now,
        }
    }

    /// Whether `progress` (frames, or bytes of output) has stood still for too long at `now`.
    /// Time spent paused doesn't count.
    fn stalled(&mut self, progress: u64, paused: bool, now: Instant) -> bool {
        if progress != self.seen || paused {
            self.seen = progress;
            self.since = now;
            return false;
        }
        let limit = if progress == 0 {
            STALL_BEFORE_FIRST
        } else {
            STALL_AFTER
        };
        now.duration_since(self.since) > limit
    }
}

fn stall_error(what: &str) -> JobError {
    JobError::Io(std::io::Error::other(format!(
        "{what} made no progress for {} minutes and was stopped (details in the episode log)",
        STALL_AFTER.as_secs() / 60
    )))
}

/// Where one encode sits in the whole file (a chunk, or everything).
#[derive(Debug, Clone, Copy)]
struct Span {
    total: u64,
    /// Frames finished before this encode (earlier chunks).
    offset: u64,
    /// Bytes of the earlier chunks.
    size_offset: u64,
    chunk: Option<(u32, u32)>,
}

impl Span {
    fn whole(total: u64) -> Self {
        Self {
            total,
            offset: 0,
            size_offset: 0,
            chunk: None,
        }
    }
}

struct Progress<'a> {
    events: &'a Events,
    control: &'a Control,
    job_id: &'a str,
    span: Span,
    video: &'a Path,
    /// Send progress events. Off for chunks encoded side by side, whose progress is
    /// reported for the whole file ([`RunEnv::parallel_chunks`]); the stall check still runs.
    emit: bool,
}

impl Progress<'_> {
    /// Emits a progress event every second until `done`. When the frames stop coming
    /// ([`Stall`]) it sets `stalled` and kills `group`, which ends the encode.
    async fn tick(
        &self,
        frames: &AtomicU64,
        done: &AtomicBool,
        stalled: &AtomicBool,
        group: &ProcessGroup,
    ) {
        let start = Instant::now();
        let mut rate = Rate::default();
        let mut stall = Stall::new(start);
        let mut interval = tokio::time::interval(Duration::from_secs(1));
        while !done.load(Ordering::Relaxed) {
            interval.tick().await;
            let local = frames.load(Ordering::Relaxed);
            if !stalled.load(Ordering::Relaxed)
                && stall.stalled(local, self.control.is_paused(), Instant::now())
            {
                stalled.store(true, Ordering::Relaxed);
                group.kill();
            }
            if !self.emit {
                continue;
            }
            let fps = rate.add(start.elapsed().as_secs_f64(), local);
            let Span {
                total,
                offset,
                size_offset,
                chunk,
            } = self.span;
            let n = offset + local;
            let size = size_offset + std::fs::metadata(self.video).map(|m| m.len()).unwrap_or(0);
            let _ = self.events.send(Event::Progress {
                job_id: self.job_id.into(),
                frames_done: n,
                frames_total: total,
                fps: (fps * 100.0).round() / 100.0,
                eta_seconds: (fps > 0.0 && total >= n).then(|| ((total - n) as f64 / fps) as u64),
                projected_bytes: (n > 0 && size > 0)
                    .then_some((size as f64 * total as f64 / n as f64) as u64),
                paused: self.control.is_paused(),
                chunk,
            });
        }
    }
}

impl RunEnv<'_> {
    fn stage(&self, job_id: &str, stage: Stage) {
        let _ = self.events.send(Event::Stage {
            job_id: job_id.into(),
            stage,
        });
    }

    /// Upscale route: vspipe [→ Topaz] → pump → SVT-AV1. Returns the encoder's exit code.
    /// `shared` is the frame counter of a chunk encoded alongside others: the caller reports
    /// progress for all of them, so this encode doesn't.
    #[allow(clippy::too_many_arguments)]
    async fn upscale_video(
        &self,
        p: &FilePlan,
        script_args: &[OsString],
        video_out: &Path,
        span: Span,
        ep: &EpisodeLog<'_>,
        shared: Option<&AtomicU64>,
        dynamic: Option<(&Dynamic, u64)>,
    ) -> Result<Option<i32>, JobError> {
        let s = &self.batch.resolved.settings;
        // A job that fails is better than a panic that takes the app (and the queue) with it:
        // checked before anything is started
        let topaz = match (s.use_topaz(), self.tools.topaz.as_ref()) {
            (true, None) => {
                return Err(JobError::Io(std::io::Error::other(
                    "Topaz Video AI wasn't set up for this run; start the queue again",
                )));
            }
            (true, topaz) => topaz,
            (false, _) => None,
        };
        let vc = p.color();
        let dolby = dynamic.and_then(|(d, from)| d.stand_in(from, (p.out_w, p.out_h)));
        // Only ffmpeg can write Dolby Vision
        let (enc_path, enc_args) = match self.tools.encoder.kind {
            EncoderKind::SvtApp if dolby.is_none() => (
                &self.tools.encoder.path,
                cmd::svt_app_args(s, &vc, video_out),
            ),
            EncoderKind::SvtApp => (
                &self.tools.ffmpeg,
                cmd::ffmpeg_svt_args(s, &vc, dolby, video_out),
            ),
            EncoderKind::Ffmpeg => (
                &self.tools.encoder.path,
                cmd::ffmpeg_svt_args(s, &vc, dolby, video_out),
            ),
        };
        ep.raw("--- vspipe output ---");
        let group = ProcessGroup::new()?;
        let mut vspipe = command(
            &self.tools.vspipe,
            &cmd::vspipe_y4m_args(script_args, &self.vpy),
        )
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(ep.stdio()?)
        .spawn()?;
        group.add(&vspipe)?;
        let vs_out = vspipe.stdout.take().expect("piped");

        let mut topaz_child = None;
        let mut topaz_log = None;
        let producer: Box<dyn tokio::io::AsyncRead + Unpin + Send> = if let Some(topaz) = topaz {
            let args = cmd::topaz_args(&s.topaz_filter, p.out_w, p.out_h);
            ep.raw(&format!(
                "Topaz: {}",
                args.iter()
                    .map(|a| a.to_string_lossy())
                    .collect::<Vec<_>>()
                    .join(" ")
            ));
            ep.info("  Upscaling with Topaz + encoding ...");
            let stdin: Stdio = vs_out.try_into()?;
            let (program, args) = topaz.command(args);
            let mut child = command(program, &args)
                .envs(topaz.env_os())
                .stdin(stdin)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            group.add(&child)?;
            let out = child.stdout.take().expect("piped");
            topaz_log = child.stderr.take();
            topaz_child = Some(child);
            Box::new(out)
        } else {
            ep.info(if p.upscale {
                "  Upscaling + encoding ..."
            } else {
                "  Encoding ..."
            });
            Box::new(vs_out)
        };

        let mut encoder = command(enc_path, &enc_args)
            .stdin(Stdio::piped())
            .stdout(ep.stdio()?)
            .stderr(ep.stdio()?)
            .spawn()?;
        group.add(&encoder)?;
        let enc_in = encoder.stdin.take().expect("piped");

        let own = AtomicU64::new(0);
        let frames = shared.unwrap_or(&own);
        let done = AtomicBool::new(false);
        let stalled = AtomicBool::new(false);
        let progress = Progress {
            events: &self.events,
            control: &self.control,
            job_id: &p.file.name,
            span,
            video: video_out,
            emit: shared.is_none(),
        };
        // A sign-in that runs out during a batch doesn't stop Topaz: it carries on with a
        // watermark, and says so only in its log
        let watermarked = AtomicBool::new(false);
        let watch = async {
            let Some(log) = topaz_log else { return };
            let mut lines = tokio::io::BufReader::new(log).split(b'\n');
            // Wine's own background processes can keep the log open after Topaz has gone
            let over = async {
                while !done.load(Ordering::Relaxed) {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
            };
            tokio::pin!(over);
            loop {
                let line = tokio::select! {
                    line = lines.next_segment() => match line {
                        Ok(Some(line)) => line,
                        _ => return,
                    },
                    () = &mut over => return,
                };
                let line = String::from_utf8_lossy(&line);
                if crate::tools::topaz::adds_watermark(&line)
                    && !watermarked.swap(true, Ordering::Relaxed)
                {
                    ep.raw(&line);
                    group.kill();
                } else if !crate::tools::topaz::is_chatter(&line) {
                    ep.raw(line.trim_end());
                }
            }
        };
        let work = async {
            let pumped = pump(producer, enc_in, self.control.paused.subscribe(), frames).await;
            if let Err(e) = &pumped {
                ep.raw(&format!("pump: {e}"));
                // The encoder is gone or the stream is broken: stop the producers too
                group.kill();
            }
            let status = encoder.wait().await;
            let vs_status = vspipe.wait().await;
            if let Some(t) = topaz_child.as_mut() {
                let _ = t.wait().await;
            }
            if let Ok(st) = vs_status
                && !st.success()
            {
                ep.raw(&format!("vspipe exited with {:?}", st.code()));
            }
            done.store(true, Ordering::Relaxed);
            status
        };
        tokio::select! {
            (status, (), ()) = async { tokio::join!(work, progress.tick(frames, &done, &stalled, &group), watch) } => {
                if watermarked.load(Ordering::Relaxed) {
                    return Err(JobError::Io(std::io::Error::other(
                        crate::tools::topaz::NOT_SIGNED_IN,
                    )));
                }
                if stalled.load(Ordering::Relaxed) {
                    ep.raw("No new frame for too long: stopped.");
                    return Err(stall_error("The upscale"));
                }
                let code = status?.code();
                if let Some((Dynamic { plus: Some(plus), .. }, from)) = dynamic
                    && code == Some(0)
                {
                    crate::hdr::add_hdr10_plus(
                        video_out,
                        plus.get(from as usize..).unwrap_or_default(),
                    )?;
                }
                Ok(code)
            }
            _ = self.control.wait_cancelled() => { group.kill(); Err(JobError::Cancelled) }
        }
    }

    /// 4K route: HandBrakeCLI, progress from its stdout.
    /// HandBrake into `video_out`: the whole file, a test clip, or `range` (start, frames to ask
    /// for, frames it covers) of a chunked encode, with progress over `span`.
    async fn handbrake_video(
        &self,
        p: &FilePlan,
        video_out: &Path,
        range: Option<(cmd::HbStart, u64, u64)>,
        span: Span,
        ep: &EpisodeLog<'_>,
    ) -> Result<Option<i32>, JobError> {
        let s = &self.batch.resolved.settings;
        let hb = self
            .tools
            .handbrake
            .as_deref()
            .expect("HandBrakeCLI found before the encode");
        let clip = range
            .map(|(at, ask, _)| (at, ask))
            .or((s.frames > 0).then_some((cmd::HbStart::Frame(p.start), s.frames)));
        let len = range.map_or(span.total, |(_, _, n)| n);
        if range.is_none() {
            ep.info("  Encoding with HandBrake ...");
        }
        ep.raw("--- HandBrake log ---");
        let group = ProcessGroup::new()?;
        let mut child = command(
            hb,
            &cmd::handbrake_args(&p.file.path, video_out, s, p.crop, clip),
        )
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(ep.stdio()?)
        .spawn()?;
        group.add(&child)?;
        let pid = child.id();
        // HandBrake has no pump: pausing suspends its threads instead
        let mut paused = self.control.paused.subscribe();
        let watch_pause = async {
            let mut suspended = false;
            // The first look is at the state right now: Pause may have been pressed before
            // HandBrake started (while the source's frames were counted)
            let mut open = true;
            while open {
                let want = *paused.borrow_and_update();
                if let Some(pid) = pid
                    && want != suspended
                {
                    let r = if want { suspend(pid) } else { resume(pid) };
                    if let Err(e) = r {
                        ep.warn(&format!(
                            "Couldn't {} HandBrake: {e}",
                            if want { "pause" } else { "resume" }
                        ));
                    }
                    suspended = want;
                }
                open = paused.changed().await.is_ok();
            }
            std::future::pending::<()>().await
        };
        // Bytes of progress output so far: HandBrake prints a line several times a second
        let printed = AtomicU64::new(0);
        let watchdog = async {
            let mut stall = Stall::new(Instant::now());
            loop {
                tokio::time::sleep(Duration::from_secs(10)).await;
                let n = printed.load(Ordering::Relaxed);
                if stall.stalled(n, self.control.is_paused(), Instant::now()) {
                    return;
                }
            }
        };
        let mut out = child.stdout.take().expect("piped");
        let events = &self.events;
        let job_id = &p.file.name;
        let read = async {
            let mut buf = vec![0u8; 4096];
            let mut pending = String::new();
            while let Ok(n) = out.read(&mut buf).await {
                if n == 0 {
                    break;
                }
                printed.fetch_add(n as u64, Ordering::Relaxed);
                pending.push_str(&String::from_utf8_lossy(&buf[..n]));
                let last = pending.rfind(['\r', '\n']).map_or(0, |i| i + 1);
                for line in pending[..last].split(['\r', '\n']) {
                    if let Some(c) = HB_PROGRESS.captures(line) {
                        let pct: f64 = c[1].parse().unwrap_or(0.0);
                        let fps: f64 = c
                            .get(2)
                            .and_then(|m| m.as_str().parse().ok())
                            .unwrap_or(0.0);
                        let done = span.offset + (len as f64 * pct / 100.0) as u64;
                        let _ = events.send(Event::Progress {
                            job_id: job_id.clone(),
                            frames_done: done,
                            frames_total: span.total,
                            fps,
                            eta_seconds: (fps > 0.0)
                                .then(|| (span.total.saturating_sub(done) as f64 / fps) as u64),
                            projected_bytes: None,
                            paused: self.control.is_paused(),
                            chunk: span.chunk,
                        });
                    }
                }
                pending.drain(..last);
            }
            child.wait().await
        };
        tokio::select! {
            status = read => Ok(status?.code()),
            () = watch_pause => unreachable!("never finishes"),
            () = watchdog => {
                group.kill();
                ep.raw("No progress from HandBrake for too long: stopped.");
                Err(stall_error("HandBrake"))
            }
            _ = self.control.wait_cancelled() => { group.kill(); Err(JobError::Cancelled) }
        }
    }

    /// The source's frame count for the HandBrake route: from the file's statistics tags when
    /// they're there and believable, else by counting every packet, which reads the whole
    /// file (minutes for a 4K film on a network share).
    async fn source_frames(&self, p: &FilePlan, ep: &EpisodeLog<'_>) -> Result<u64, JobError> {
        let (_, json, _) = run_capture(
            &self.tools.ffprobe,
            &cmd::frame_tag_args(&p.file.path),
            &self.control,
        )
        .await?;
        let fps = source_rate(&p.src);
        if let Some(frames) = cmd::parse_frame_tag(&json)
            && plausible_frames(frames, p.src.duration, fps)
        {
            ep.info("  Source frames from the file's statistics tags.");
            return Ok(frames);
        }
        ep.info("  Counting source frames ...");
        count_frames(&self.tools.ffprobe, &p.file.path, &self.control).await
    }

    /// How many chunks of `p` to encode at once: the setting, on encode-only jobs (Anime AV1).
    /// Compares a few frames of `video` (`frames` long at `fps`) with its source.
    /// `Ok(Err(reason))` is a picture that doesn't match; `at` is where the video starts in the
    /// whole file, for the message.
    #[allow(clippy::too_many_arguments)]
    async fn check_picture(
        &self,
        p: &FilePlan,
        reference: Reference<'_>,
        video: &Path,
        frames: u64,
        fps: f64,
        at: f64,
        ep: &EpisodeLog<'_>,
    ) -> Result<Result<(), String>, JobError> {
        if !self.batch.resolved.settings.picture_check || fps <= 0.0 {
            return Ok(Ok(()));
        }
        let look = |n: u64| self.likeness(p, reference, video, n, fps);
        let hint = "video file kept; Retry encodes this part again, or set \"PictureCheck\": false if the video looks right";
        let mut looks = stream::iter(
            picture::sample_frames(frames, fps)
                .into_iter()
                .map(|n| async move { (n, look(n).await) }),
        )
        .buffered(3);
        let mut seen = Vec::new();
        while let Some((n, l)) = looks.next().await {
            let Some(l) = l? else { continue };
            seen.push(l);
            ep.raw(&format!(
                "Picture check, frame {n}: difference {:.1} of 255, pattern {}",
                l.diff,
                l.pattern.map_or("flat".into(), |p| format!("{p:.3}"))
            ));
            if !l.is_bad() {
                continue;
            }
            // Real only when the frames around it differ too
            let mut bad = true;
            for near in picture::nearby(n, frames, fps) {
                bad &= look(near).await?.is_none_or(picture::Likeness::is_bad);
            }
            if bad {
                let when = Duration::from_secs_f64(at + n as f64 / fps);
                return Ok(Err(format!(
                    "the picture doesn't match the source at {} ({hint})",
                    hms(when)
                )));
            }
        }
        if seen.is_empty() && frames > 0 {
            return Ok(Err(format!(
                "no frame of the video could be compared with the source ({hint})"
            )));
        }
        if picture::colours_off(&seen) {
            return Ok(Err(format!("the colours don't match the source ({hint})")));
        }
        Ok(Ok(()))
    }

    /// How alike frame `n` of `video` and its source are. `None` when one can't be read.
    async fn likeness(
        &self,
        p: &FilePlan,
        reference: Reference<'_>,
        video: &Path,
        n: u64,
        fps: f64,
    ) -> Result<Option<picture::Likeness>, JobError> {
        // Half a frame early, so rounding can't land on the next one
        let secs = (n as f64 - 0.5).max(0.0) / fps;
        let (args, input, mut script) = match reference {
            Reference::Source(from) => (
                picture::file_args(&p.file.path, from + secs, p.crop, video, secs),
                Stdio::null(),
                None,
            ),
            Reference::Script(script_args) => {
                let prep = cmd::with_prep_mode(script_args);
                let group = ProcessGroup::new()?;
                let mut child = command(
                    &self.tools.vspipe,
                    &cmd::vspipe_frame_args(&prep, &self.vpy, n),
                )
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()?;
                group.add(&child)?;
                let out = child.stdout.take().expect("piped").try_into()?;
                (picture::stdin_args(video, secs), out, Some((child, group)))
            }
        };
        let r = run_bytes(&self.tools.ffmpeg, &args, input, &self.control).await;
        if let Some((child, group)) = script.as_mut() {
            if r.is_err() {
                group.kill();
            }
            let _ = child.wait().await;
        }
        Ok(picture::compare(&r?.1))
    }

    /// An upscale mostly keeps the GPU busy with one chunk; a second only helps where the speed
    /// test said so.
    fn chunks_at_once(&self, p: &FilePlan) -> u32 {
        let s = &self.batch.resolved.settings;
        if s.use_topaz() {
            self.proteus_at_once.clamp(1, MAX_PROTEUS)
        } else if p.upscale {
            1
        } else {
            self.parallel_chunks.clamp(1, MAX_PARALLEL_CHUNKS)
        }
    }

    /// Encodes chunk `i` (frames `a..b`) and checks it, then marks it done. `Ok(Err(reason))`
    /// is a failed job.
    #[allow(clippy::too_many_arguments)]
    async fn encode_chunk(
        &self,
        p: &FilePlan,
        script_args: &[OsString],
        work: &WorkDir,
        (i, a, b): (usize, u64, u64),
        n: usize,
        span: Span,
        ep: &EpisodeLog<'_>,
        shared: Option<&AtomicU64>,
        dynamic: Option<&Dynamic>,
    ) -> Result<Result<(), String>, JobError> {
        let s = &self.batch.resolved.settings;
        let first = if s.frames > 0 { p.start } else { 0 };
        let ivf = work.ivf(i);
        let len = b - a;
        let _ = std::fs::remove_file(&ivf);
        ep.info(&format!("  Chunk {}/{n}: frames {a}-{}", i + 1, b - 1));
        let args = cmd::with_range(script_args, first + a as i64, len);
        let code = self
            .upscale_video(
                p,
                &args,
                &ivf,
                span,
                ep,
                shared,
                dynamic.map(|d| (d, first as u64 + a)),
            )
            .await?;
        if code != Some(0) || !ivf.is_file() {
            return Ok(Err(format!(
                "encoder exited with {} in chunk {} (details in the episode log)",
                code.map_or("no exit code".into(), |c| c.to_string()),
                i + 1
            )));
        }
        let got = count_frames(&self.tools.ffprobe, &ivf, &self.control).await?;
        if got != len {
            return Ok(Err(format!(
                "frame count mismatch in chunk {}: expected {len}, got {got}",
                i + 1
            )));
        }
        let fps = video_rate(&self.tools.ffprobe, &ivf, &self.control).await?;
        let at = a as f64 / fps.max(1.0);
        if let Err(why) = self
            .check_picture(p, Reference::Script(&args), &ivf, len, fps, at, ep)
            .await?
        {
            return Ok(Err(why));
        }
        work.mark_done(i, &ivf)?;
        Ok(Ok(()))
    }

    /// Encodes the `pending` chunks `at_once` at a time, reporting progress for the whole
    /// file: `done_frames` were finished before. The first chunk that fails ends the job; the
    /// encodes still running are stopped (their processes go with them) and their chunks are
    /// encoded again next time.
    #[allow(clippy::too_many_arguments)]
    async fn parallel_chunks(
        &self,
        p: &FilePlan,
        script_args: &[OsString],
        expected: u64,
        work: &WorkDir,
        pending: &[(usize, u64, u64)],
        done_frames: u64,
        at_once: usize,
        ep: &EpisodeLog<'_>,
        dynamic: Option<&Dynamic>,
    ) -> Result<Result<(), String>, JobError> {
        let n = work_chunks(work, pending);
        let counters: Vec<AtomicU64> = (0..n).map(|_| AtomicU64::new(0)).collect();
        let finished = AtomicU64::new((n - pending.len()) as u64);
        type ChunkResult<'f> = std::pin::Pin<
            Box<dyn Future<Output = Result<Result<(), String>, JobError>> + Send + 'f>,
        >;
        let mut jobs: Vec<ChunkResult<'_>> = Vec::with_capacity(pending.len());
        for &(i, a, b) in pending {
            let (counters, finished) = (&counters, &finished);
            jobs.push(Box::pin(async move {
                let span = Span {
                    total: expected,
                    offset: 0,
                    size_offset: 0,
                    chunk: Some((i as u32 + 1, n as u32)),
                };
                let r = self
                    .encode_chunk(
                        p,
                        script_args,
                        work,
                        (i, a, b),
                        n,
                        span,
                        ep,
                        Some(&counters[i]),
                        dynamic,
                    )
                    .await;
                if matches!(r, Ok(Ok(()))) {
                    finished.fetch_add(1, Ordering::Relaxed);
                }
                r
            }));
        }
        let overlap = self.batch.resolved.settings.use_topaz();
        // Frames per second of all chunks together, from the report below
        let speed = AtomicU64::new(0);
        let run = async {
            let mut waiting = pending.iter().zip(jobs).peekable();
            let mut encodes = FuturesUnordered::new();
            let mut running: Vec<(usize, u64)> = Vec::new();
            loop {
                let near = overlap.then(|| {
                    let fps = speed.load(Ordering::Relaxed) as f64 / 100.0;
                    (fps / at_once as f64 * TOPAZ_START) as u64
                });
                let left: Vec<u64> = running
                    .iter()
                    .map(|&(i, len)| len.saturating_sub(counters[i].load(Ordering::Relaxed)))
                    .collect();
                if waiting.peek().is_some() && may_start(&left, at_once, near) {
                    let (&(i, a, b), job) = waiting.next().expect("peeked");
                    running.push((i, b - a));
                    encodes.push(async move { (i, job.await) });
                    continue;
                }
                if encodes.is_empty() {
                    return Ok(Ok(()));
                }
                tokio::select! {
                    Some((i, r)) = encodes.next() => {
                        running.retain(|c| c.0 != i);
                        if let Err(why) = r? {
                            return Ok(Err(why));
                        }
                    }
                    () = tokio::time::sleep(Duration::from_millis(500)) => {}
                }
            }
        };
        // Progress for the whole file: every chunk's frames, and the size of every chunk file
        let report = async {
            let start = Instant::now();
            let mut rate = Rate::default();
            let mut interval = tokio::time::interval(Duration::from_secs(1));
            let files: Vec<PathBuf> = (0..n).map(|i| work.ivf(i)).collect();
            loop {
                interval.tick().await;
                let fresh: u64 = counters.iter().map(|c| c.load(Ordering::Relaxed)).sum();
                let done = done_frames + fresh;
                let fps = rate.add(start.elapsed().as_secs_f64(), fresh);
                speed.store((fps * 100.0) as u64, Ordering::Relaxed);
                let size: u64 = files
                    .iter()
                    .map(|f| std::fs::metadata(f).map(|m| m.len()).unwrap_or(0))
                    .sum();
                let chunk = (finished.load(Ordering::Relaxed) + 1).min(n as u64) as u32;
                let _ = self.events.send(Event::Progress {
                    job_id: p.file.name.clone(),
                    frames_done: done,
                    frames_total: expected,
                    fps: (fps * 100.0).round() / 100.0,
                    eta_seconds: (fps > 0.0 && expected >= done)
                        .then(|| ((expected - done) as f64 / fps) as u64),
                    projected_bytes: (done > 0 && size > 0)
                        .then_some((size as f64 * expected as f64 / done as f64) as u64),
                    paused: self.control.is_paused(),
                    chunk: Some((chunk, n as u32)),
                });
            }
        };
        tokio::select! {
            r = run => r,
            () = report => unreachable!("reports until the encodes end"),
        }
    }

    /// Whether a chunk marked done is still whole: the size its marker recorded and every
    /// frame. A marker can outlive its data (power loss, a full disk), and a damaged chunk
    /// that's trusted fails the job's final frame check on every retry.
    async fn chunk_intact(
        &self,
        work: &WorkDir,
        i: usize,
        file: &Path,
        frames: u64,
    ) -> Result<bool, JobError> {
        if !work.size_matches(i, file) {
            return Ok(false);
        }
        Ok(count_frames(&self.tools.ffprobe, file, &self.control).await? == frames)
    }

    /// Scene cuts (in encode frame numbers) and the frame rate, from the script's prep output.
    async fn scene_cuts(
        &self,
        p: &FilePlan,
        script_args: &[OsString],
        ep: &EpisodeLog<'_>,
    ) -> Result<(Vec<u64>, f64), JobError> {
        let prep = cmd::with_prep_mode(script_args);
        let (_, out, err) = run_capture(
            &self.tools.vspipe,
            &cmd::vspipe_info_args(&prep, &self.vpy),
            &self.control,
        )
        .await?;
        let fps = info_fps(&format!("{out}{err}"))
            .filter(|f| *f > 0.0)
            .unwrap_or(p.src.frame_rate.max(1.0));
        let group = ProcessGroup::new()?;
        let mut vspipe = command(&self.tools.vspipe, &cmd::vspipe_y4m_args(&prep, &self.vpy))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(ep.stdio()?)
            .spawn()?;
        group.add(&vspipe)?;
        let stdin: Stdio = vspipe.stdout.take().expect("piped").try_into()?;
        let ffmpeg = command(&self.tools.ffmpeg, &cmd::scdet_args())
            .stdin(stdin)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        group.add(&ffmpeg)?;
        let out = tokio::select! {
            out = ffmpeg.wait_with_output() => out?,
            _ = self.control.wait_cancelled() => { group.kill(); return Err(JobError::Cancelled) }
        };
        let _ = vspipe.wait().await;
        Ok((
            chunks::parse_scene_cuts(&String::from_utf8_lossy(&out.stderr), fps),
            fps,
        ))
    }

    /// How many frames more than asked HandBrake gives for `--stop-at frame:N` from `start`. Its
    /// versions differ by one, and so does starting at the very beginning; a wrong count would
    /// only show after a ten-minute piece.
    async fn handbrake_extra(
        &self,
        p: &FilePlan,
        work: &WorkDir,
        start: cmd::HbStart,
        ep: &EpisodeLog<'_>,
    ) -> Result<Option<i64>, JobError> {
        const TRIAL: u64 = 12;
        let mut quick = self.batch.resolved.settings.clone();
        (quick.preset, quick.svt_params) = (12, String::new());
        let out = work.0.join("trial.mkv");
        let hb = self.tools.handbrake.as_deref().expect("found before");
        let args = cmd::handbrake_args(&p.file.path, &out, &quick, p.crop, Some((start, TRIAL)));
        let code = run_logged(hb, &args, ep, &self.control).await?;
        let got = if code == Some(0) && out.is_file() {
            count_frames(&self.tools.ffprobe, &out, &self.control).await?
        } else {
            0
        };
        let _ = std::fs::remove_file(&out);
        Ok((got > 0).then(|| got as i64 - TRIAL as i64))
    }

    /// Chunked HandBrake encode (Live action, 4K encode-only): pieces of about ten minutes cut at
    /// the source's keyframes, each into its own MKV with an exact frame count and a done
    /// marker, then joined with mkvmerge into `video_out`. A restart continues with the first
    /// piece that isn't done.
    async fn chunked_handbrake(
        &self,
        p: &FilePlan,
        expected: u64,
        base: &str,
        video_out: &Path,
        ep: &EpisodeLog<'_>,
    ) -> Result<Result<(), Pieces>, JobError> {
        let s = &self.batch.resolved.settings;
        let hb = self
            .tools
            .handbrake
            .as_deref()
            .expect("HandBrakeCLI found before the encode");
        let args = cmd::handbrake_args(&p.file.path, Path::new("chunk.mkv"), s, p.crop, None);
        let joined: String = args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("\n");
        let key = chunks::fnv1a(&[
            b"handbrake",
            p.file.size.to_string().as_bytes(),
            p.file.mtime_ticks.to_string().as_bytes(),
            joined.as_bytes(),
            hb.to_string_lossy().as_bytes(),
            expected.to_string().as_bytes(),
        ]);
        let work = WorkDir::new(&self.temp_dir, base);
        let fps = source_rate(&p.src).max(1.0);
        let state = match work.load(&key) {
            Some(st) => {
                ep.info(&format!(
                    "  Resuming chunked encode at chunk {} of {}",
                    work.done_count(&st) + 1,
                    st.chunks.len()
                ));
                st
            }
            None => {
                self.stage(&p.file.name, Stage::Scenes);
                ep.info("  Finding the source's keyframes for chunked encoding ...");
                let (_, out, _) = run_capture(
                    &self.tools.ffprobe,
                    &cmd::keyframe_args(&p.file.path),
                    &self.control,
                )
                .await?;
                let cuts: Vec<u64> = cmd::parse_keyframes(&out, fps)
                    .into_iter()
                    .filter(|k| *k < expected)
                    .collect();
                // Only keyframes will do: HandBrake starts exactly there
                let ranges: Vec<(u64, u64)> =
                    chunks::plan_chunks_of(expected, fps, &cuts, chunks::HANDBRAKE_TARGET_SECS)
                        .iter()
                        .map(|r| (r.start, r.end))
                        .collect();
                if ranges.iter().any(|r| r.0 > 0 && !cuts.contains(&r.0)) {
                    return Ok(Err(Pieces::DontFit(
                        "The source has too few keyframes to cut at".into(),
                    )));
                }
                let st = ChunkState {
                    key,
                    chunks: ranges,
                };
                work.reset(&st)?;
                ep.info(&format!(
                    "  {} keyframes; {} chunk(s) of about 10 minutes",
                    cuts.len(),
                    st.chunks.len()
                ));
                st
            }
        };

        self.stage(&p.file.name, Stage::Video);
        ep.info("  Encoding with HandBrake ...");
        let n = state.chunks.len();
        let start_of =
            |a: u64| cmd::HbStart::Pts(if a == 0 { 0 } else { cmd::hb_start_pts(a, fps) });
        // The first piece starts at the beginning, the others part-way in
        let mut extra: [Option<i64>; 2] = [None, None];
        let (mut offset, mut size_offset) = (0u64, 0u64);
        for (i, &(a, b)) in state.chunks.iter().enumerate() {
            let piece = work.mkv(i);
            let len = b - a;
            let last = i + 1 == n;
            if work.is_done(i) {
                // The last piece runs to the film's own end, a frame or two from the count
                let whole = work.size_matches(i, &piece)
                    && (last || self.chunk_intact(&work, i, &piece, len).await?);
                if whole {
                    offset += len;
                    size_offset += std::fs::metadata(&piece).map(|m| m.len()).unwrap_or(0);
                    continue;
                }
                ep.warn(&format!(
                    "Chunk {}/{n} was marked done but is damaged; encoding it again.",
                    i + 1
                ));
                work.clear_done(i);
            }
            let _ = std::fs::remove_file(&piece);
            ep.info(&format!("  Chunk {}/{n}: frames {a}-{}", i + 1, b - 1));
            let span = Span {
                total: expected,
                offset,
                size_offset,
                chunk: Some((i as u32 + 1, n as u32)),
            };
            // Pieces start on keyframes, by timestamp so HandBrake seeks there instead of
            // decoding the film up to them
            let start = start_of(a);
            let ask = if last {
                // To the end, and well past it
                len + 1000
            } else {
                let known = &mut extra[(i > 0) as usize];
                if known.is_none() {
                    *known = self.handbrake_extra(p, &work, start, ep).await?;
                }
                match *known {
                    Some(e) if e.abs() <= 2 => len.saturating_add_signed(-e),
                    _ => {
                        return Ok(Err(Pieces::DontFit(
                            "HandBrake can't cut this source to the frame".into(),
                        )));
                    }
                }
            };
            let code = self
                .handbrake_video(p, &piece, Some((start, ask, len)), span, ep)
                .await?;
            if code != Some(0) || !piece.is_file() {
                return Ok(Err(Pieces::Failed(format!(
                    "HandBrake exited with {} in chunk {} (details in the episode log)",
                    code.map_or("no exit code".into(), |c| c.to_string()),
                    i + 1
                ))));
            }
            let got = count_frames(&self.tools.ffprobe, &piece, &self.control).await?;
            if got.abs_diff(len) > if last { 2 } else { 0 } {
                return Ok(Err(Pieces::DontFit(format!(
                    "Chunk {} has {got} frames instead of {len}",
                    i + 1
                ))));
            }
            let at = a as f64 / fps;
            if let Err(why) = self
                .check_picture(p, Reference::Source(at), &piece, got, fps, at, ep)
                .await?
            {
                return Ok(Err(Pieces::Failed(why)));
            }
            work.mark_done(i, &piece)?;
            offset += len;
            size_offset += std::fs::metadata(&piece).map(|m| m.len()).unwrap_or(0);
        }

        self.stage(&p.file.name, Stage::Joining);
        ep.info("  Joining chunks ...");
        let pieces: Vec<PathBuf> = (0..n).map(|i| work.mkv(i)).collect();
        let code = run_logged(
            &self.tools.mkvmerge,
            &cmd::join_args(video_out, &pieces),
            ep,
            &self.control,
        )
        .await?;
        if code.is_none_or(|c| c >= 2) {
            return Ok(Err(Pieces::Failed(format!(
                "joining the chunks failed (mkvmerge exit {})",
                code.map_or("?".into(), |c| c.to_string())
            ))));
        }
        Ok(Ok(()))
    }

    /// What the source says about its Dolby Vision and HDR10+, frame by frame, for an upscale of
    /// `expected` frames at `rate`. `None` when there is none, or it can't be carried over: the
    /// upscale is then plain HDR10 or HLG, which every such film also is.
    async fn dynamic_hdr(
        &self,
        p: &FilePlan,
        expected: u64,
        rate: &str,
        base: &str,
        ep: &EpisodeLog<'_>,
    ) -> Result<Option<Dynamic>, JobError> {
        if !p.upscale || (p.src.dv_profile.is_none() && !p.src.hdr10_plus) {
            return Ok(None);
        }
        ep.info("  Reading Dolby Vision / HDR10+ from the source ...");
        let dir = hdr_dir(&self.temp_dir, base);
        let _ = std::fs::remove_dir_all(&dir);
        match self.read_dynamic(p, expected, rate, &dir, ep).await {
            Ok(d) => {
                let kinds: Vec<&str> = [
                    d.dolby.is_some().then_some("Dolby Vision"),
                    d.plus.is_some().then_some("HDR10+"),
                ]
                .into_iter()
                .flatten()
                .collect();
                ep.info(&format!("  {} for every frame", kinds.join(" and ")));
                Ok(Some(d))
            }
            Err(JobError::Cancelled) => Err(JobError::Cancelled),
            Err(JobError::Io(e)) => {
                ep.warn(&format!(
                    "Dolby Vision / HDR10+ can't be kept in this upscale ({e}); it will be plain {}.",
                    p.color().label
                ));
                Ok(None)
            }
        }
    }

    async fn read_dynamic(
        &self,
        p: &FilePlan,
        expected: u64,
        rate: &str,
        dir: &Path,
        ep: &EpisodeLog<'_>,
    ) -> Result<Dynamic, JobError> {
        let fail = |why: String| JobError::Io(std::io::Error::other(why));
        let whole = self.batch.resolved.settings.frames == 0;
        let needed = if whole { 0 } else { p.start as u64 } + expected;
        let enough = |kind: &str, n: u64| {
            if n < needed || (whole && n != needed) {
                return Err(fail(format!("{kind} covers {n} of {needed} frames")));
            }
            Ok(n)
        };
        let run = async |exe: &Path, args: Vec<OsString>| -> Result<String, JobError> {
            let (code, out, err) = run_capture(exe, &args, &self.control).await?;
            if code != Some(0) {
                ep.raw(&format!("{out}{err}"));
                let name = exe.file_stem().unwrap_or_default().to_string_lossy();
                return Err(fail(format!("{name} failed, details in the episode log")));
            }
            Ok(out)
        };
        // The source's HEVC goes to both tools through a pipe: a copy would be as big as the film
        let read = async |exe: &Path, args: Vec<OsString>| -> Result<(), JobError> {
            let group = ProcessGroup::new()?;
            let mut source = command(&self.tools.ffmpeg, &cmd::hevc_args(&p.file.path))
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(ep.stdio()?)
                .spawn()?;
            group.add(&source)?;
            let input = source.stdout.take().expect("piped").try_into()?;
            let r = run_bytes(exe, &args, input, &self.control).await;
            group.kill();
            let _ = source.wait().await;
            let (code, out, err) = r?;
            if code != Some(0) {
                ep.raw(&format!("{}{err}", String::from_utf8_lossy(&out)));
                return Err(fail("the source's metadata can't be read".into()));
            }
            Ok(())
        };
        let install = |init: fn(&Installer) -> crate::Result<PathBuf>| {
            let _lock = crate::tools::private::INSTALL_LOCK
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            init(self.installer).map_err(|e| fail(e.to_string()))
        };
        std::fs::create_dir_all(dir)?;
        let file = |name: &str| dir.join(name);
        let mut found = Dynamic {
            rate: rate.into(),
            ..Dynamic::default()
        };
        // Tiny black videos carry both: the tools write into HEVC, one entry per frame
        let blank = async |frames: u64, to: &Path| {
            run(&self.tools.ffmpeg, cmd::stand_in_args(frames, to)).await
        };

        if p.src.hdr10_plus {
            let tool = install(crate::tools::private::init_hdr10plus)?;
            let (json, plain, full) = (file("plus.json"), file("plus-0.hevc"), file("plus-1.hevc"));
            read(&tool, os_args(&["extract", "-", "-o"], &[&json])).await?;
            let list: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&json)?).map_err(|e| fail(e.to_string()))?;
            let n = list["SceneInfo"].as_array().map_or(0, Vec::len) as u64;
            enough("HDR10+", n)?;
            blank(n, &plain).await?;
            let mut args = os_args(&["inject", "-i"], &[&plain]);
            args.extend(os_args(&["-j"], &[&json]));
            args.extend(os_args(&["-o"], &[&full]));
            run(&tool, args).await?;
            let blocks = crate::hdr::hdr10_plus_blocks(&std::fs::read(&full)?);
            enough("HDR10+", blocks.len() as u64)?;
            found.plus = Some(blocks);
        }
        if let Some(profile) = p.src.dv_profile {
            let tool = install(crate::tools::private::init_dovi)?;
            let (rpu, edited) = (file("dolby.rpu"), file("dolby-fit.rpu"));
            // Profile 7 (discs) has a second layer AV1 can't have: made 8.1, as HandBrake does
            let mode: &[&str] = if profile == 7 { &["-m", "2"] } else { &[] };
            let mut args = os_args(mode, &[]);
            args.extend(os_args(&["extract-rpu", "-", "-o"], &[&rpu]));
            read(&tool, args).await?;
            let info = run(&tool, os_args(&["info", "-s", "-i"], &[&rpu])).await?;
            let n = enough("Dolby Vision", crate::hdr::rpu_frames(&info).unwrap_or(0))?;
            // Its black bars are in the source's pixels
            let (bars, fit) = (file("bars.json"), file("bars-fit.json"));
            let mut out = OsString::from("level5=");
            out.push(&bars);
            let mut args = os_args(&["export", "-i"], &[&rpu]);
            args.extend(["-d".into(), out]);
            run(&tool, args).await?;
            let edits: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&bars)?).map_err(|e| fail(e.to_string()))?;
            let crop = p.crop.unwrap_or_default();
            let left = |size: u32, cut: u32| size.saturating_sub(cut).max(1) as f64;
            let scale = (
                p.out_w as f64 / left(p.src.width, crop.l + crop.r),
                p.out_h as f64 / left(p.src.height, crop.t + crop.b),
            );
            let edits = crate::hdr::fit_active_area(edits, crop, scale);
            std::fs::write(&fit, edits.to_string())?;
            let mut args = os_args(&["editor", "-i"], &[&rpu]);
            args.extend(os_args(&["-j"], &[&fit]));
            args.extend(os_args(&["-o"], &[&edited]));
            run(&tool, args).await?;
            let (plain, full, video) = (file("dv-0.hevc"), file("dv-1.hevc"), file("dolby.mkv"));
            blank(n, &plain).await?;
            let mut args = os_args(&["inject-rpu", "-i"], &[&plain]);
            args.extend(os_args(&["-r"], &[&edited]));
            args.extend(os_args(&["-o"], &[&full]));
            run(&tool, args).await?;
            let mut args = os_args(&["-q", "-o"], &[&video]);
            let fps = format!("0:{}p", crate::hdr::STAND_IN_FPS);
            args.extend(os_args(&["--default-duration", &fps], &[&full]));
            run(&self.tools.mkvmerge, args).await?;
            found.dolby = Some(video);
        }
        Ok(found)
    }

    /// Chunked upscale: encodes the chunks that aren't done yet, then joins them into
    /// `video_out`. `Ok(Err(reason))` is a failed job.
    #[allow(clippy::too_many_arguments)]
    async fn chunked_video(
        &self,
        p: &FilePlan,
        script_args: &[OsString],
        expected: u64,
        base: &str,
        video_out: &Path,
        ep: &EpisodeLog<'_>,
        dynamic: Option<&Dynamic>,
    ) -> Result<Result<(), String>, JobError> {
        let s = &self.batch.resolved.settings;
        let enc = &self.tools.encoder;
        let vc = p.color();
        let enc_args = match enc.kind {
            EncoderKind::SvtApp => cmd::svt_app_args(s, &vc, Path::new("chunk.ivf")),
            EncoderKind::Ffmpeg => cmd::ffmpeg_svt_args(s, &vc, None, Path::new("chunk.ivf")),
        };
        // Pieces with and without the scene-by-scene HDR don't mix
        let carried = match dynamic {
            Some(d) => format!("{} {}", d.dolby.is_some(), d.plus.is_some()),
            None => String::new(),
        };
        let joined = |a: &[OsString]| {
            a.iter()
                .map(|x| x.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("\n")
        };
        let key = chunks::fnv1a(&[
            p.file.size.to_string().as_bytes(),
            p.file.mtime_ticks.to_string().as_bytes(),
            joined(script_args).as_bytes(),
            joined(&enc_args).as_bytes(),
            enc.path.to_string_lossy().as_bytes(),
            enc.version.to_string().as_bytes(),
            expected.to_string().as_bytes(),
            carried.as_bytes(),
        ]);
        let work = WorkDir::new(&self.temp_dir, base);
        let state = match work.load(&key) {
            Some(st) => {
                let done = work.done_count(&st);
                ep.info(&format!(
                    "  Resuming chunked encode at chunk {} of {}",
                    done + 1,
                    st.chunks.len()
                ));
                st
            }
            None => {
                self.stage(&p.file.name, Stage::Scenes);
                ep.info("  Finding scene cuts for chunked encoding ...");
                let (cuts, fps) = self.scene_cuts(p, script_args, ep).await?;
                let ranges = chunks::plan_chunks(expected, fps, &cuts);
                let st = ChunkState {
                    key,
                    chunks: ranges.iter().map(|r| (r.start, r.end)).collect(),
                };
                work.reset(&st)?;
                ep.info(&format!(
                    "  {} scene cuts; {} chunk(s) of about 4 minutes",
                    cuts.len(),
                    st.chunks.len()
                ));
                st
            }
        };

        self.stage(&p.file.name, Stage::Video);
        let n = state.chunks.len();
        // Finished chunks are checked first; the rest are encoded
        let (mut offset, mut size_offset) = (0u64, 0u64);
        let mut pending = Vec::new();
        for (i, &(a, b)) in state.chunks.iter().enumerate() {
            let ivf = work.ivf(i);
            let len = b - a;
            if work.is_done(i) {
                if self.chunk_intact(&work, i, &ivf, len).await? {
                    offset += len;
                    size_offset += std::fs::metadata(&ivf).map(|m| m.len()).unwrap_or(0);
                    continue;
                }
                ep.warn(&format!(
                    "Chunk {}/{n} was marked done but is damaged; encoding it again.",
                    i + 1
                ));
                work.clear_done(i);
            }
            pending.push((i, a, b));
        }

        let at_once = self.chunks_at_once(p) as usize;
        if (at_once > 1 || s.use_topaz()) && pending.len() > 1 {
            if at_once > 1 {
                ep.info(&format!("  Encoding {at_once} chunks at a time"));
            }
            if let Err(why) = self
                .parallel_chunks(
                    p,
                    script_args,
                    expected,
                    &work,
                    &pending,
                    offset,
                    at_once,
                    ep,
                    dynamic,
                )
                .await?
            {
                return Ok(Err(why));
            }
        } else {
            for &(i, a, b) in &pending {
                let span = Span {
                    total: expected,
                    offset,
                    size_offset,
                    chunk: Some((i as u32 + 1, n as u32)),
                };
                if let Err(why) = self
                    .encode_chunk(p, script_args, &work, (i, a, b), n, span, ep, None, dynamic)
                    .await?
                {
                    return Ok(Err(why));
                }
                offset += b - a;
                size_offset += std::fs::metadata(work.ivf(i)).map(|m| m.len()).unwrap_or(0);
            }
        }

        self.stage(&p.file.name, Stage::Joining);
        ep.info("  Joining chunks ...");
        let ivfs: Vec<PathBuf> = (0..n).map(|i| work.ivf(i)).collect();
        let code = run_logged(
            &self.tools.mkvmerge,
            &cmd::join_args(video_out, &ivfs),
            ep,
            &self.control,
        )
        .await?;
        if code.is_none_or(|c| c >= 2) {
            return Ok(Err(format!(
                "joining the chunks failed (mkvmerge exit {})",
                code.map_or("?".into(), |c| c.to_string())
            )));
        }
        Ok(Ok(()))
    }

    async fn save_comparisons(
        &self,
        p: &FilePlan,
        mkv: &Path,
        base: &str,
        ep: &EpisodeLog<'_>,
    ) -> Result<(), JobError> {
        let s = &self.batch.resolved.settings;
        if s.screenshots == 0 {
            return Ok(());
        }
        let dir = self.batch.out_dir.join("compare");
        std::fs::create_dir_all(&dir)?;
        let probe: Vec<OsString> = [
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=r_frame_rate:format=duration",
            "-of",
            "json",
        ]
        .map(OsString::from)
        .into_iter()
        .chain([mkv.as_os_str().to_owned()])
        .collect();
        let (_, json, _) = run_capture(&self.tools.ffprobe, &probe, &self.control).await?;
        let o: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
        let out_dur: f64 = o
            .pointer("/format/duration")
            .and_then(|d| d.as_str()?.parse().ok())
            .unwrap_or(0.0);
        let out_fps = o
            .pointer("/streams/0/r_frame_rate")
            .and_then(|r| parse_rational(r.as_str()?))
            .unwrap_or(0.0);
        // Where the encoded clip starts in the source (test clips start part-way in)
        let offset = if s.frames > 0 && out_fps > 0.0 {
            p.start as f64 / out_fps
        } else {
            0.0
        };
        let mut saved = 0;
        let color = p.color();
        for i in 1..=s.screenshots {
            let t = out_dur * i as f64 / (s.screenshots + 1) as f64;
            let png = dir.join(format!("{base}_{i:02}.png"));
            let args = cmd::compare_args(
                &p.file.path,
                offset + t,
                mkv,
                t,
                p.crop,
                p.src.width,
                p.src.height,
                p.out_w,
                p.out_h,
                (color.label != "SDR").then_some(color.trc_name.as_str()),
                &png,
            );
            // ffmpeg exits 0 without writing when the time is past the end of a file
            let _ = std::fs::remove_file(&png);
            if run_logged(&self.tools.ffmpeg, &args, ep, &self.control).await? == Some(0)
                && png.is_file()
            {
                saved += 1;
            }
        }
        if saved < s.screenshots {
            ep.warn(&format!(
                "Only {saved} of {} comparison images could be made.",
                s.screenshots
            ));
        }
        if saved > 0 {
            ep.info(&format!(
                "  Saved {saved} comparison image(s) to {} (left: source scaled, right: final)",
                dir.display()
            ));
        }
        Ok(())
    }

    /// Runs mkvmerge to `out`, again after a wait when it fails (exit 2 or killed). Returns the
    /// last attempt's exit code.
    async fn mux_retrying(
        &self,
        args: &[OsString],
        out: &Path,
        ep: &EpisodeLog<'_>,
    ) -> Result<Option<i32>, JobError> {
        let mut waits = MUX_RETRY_WAITS.iter();
        loop {
            let exit = run_logged(&self.tools.mkvmerge, args, ep, &self.control).await?;
            // mkvmerge exit 1 = warnings
            if exit.is_some_and(|c| c < 2) {
                return Ok(exit);
            }
            let Some(&wait) = waits.next() else {
                return Ok(exit);
            };
            let _ = std::fs::remove_file(out);
            ep.warn(&format!(
                "mkvmerge failed (exit {}); trying again in {}.",
                exit.map_or("?".into(), |c| c.to_string()),
                hms(wait)
            ));
            if transfer::sleep_or_cancel(wait, &self.control)
                .await
                .is_err()
            {
                return Err(JobError::Cancelled);
            }
            ep.info("  Muxing again ...");
        }
    }

    async fn run_file(
        &mut self,
        p: &FilePlan,
        ep: &EpisodeLog<'_>,
        base: &str,
        partial: &Path,
        mkv: &Path,
        video_out: &Path,
    ) -> Result<Outcome, JobError> {
        let b = self.batch;
        let s = &b.resolved.settings;
        let src = &p.src;
        let passthrough = p.route == Route::Handbrake;
        let tracks_only = p.route == Route::Tracks;
        // A test clip of a copied video would be the whole file: Tracks only does whole files
        let test_mode = s.frames > 0 && !tracks_only;
        let fail = |why: String| Ok(Outcome::Failed(why));

        // What the picture check compares with, for an encode in one piece (chunks have had theirs)
        let mut whole: Option<Vec<OsString>> = None;
        let mut in_chunks = false;
        let (expected, enc_exit) = if tracks_only {
            ep.info(&format!(
                "  Tracks only: the video ({}) is copied as it is; audio and subtitles are redone.",
                p.note
            ));
            (0, Some(0))
        } else if passthrough {
            // ── 4K: HandBrake encode, carries HDR10, HDR10+ and Dolby Vision ──
            ep.info(&format!(
                "  Source is {}: encoding with HandBrake, no upscaling.",
                p.note
            ));
            ep.info(&format!("  Crop: {}", p.crop_label()));
            if !s.tune.is_empty() {
                ep.info(&format!("  HandBrake encoder tune: {}", s.tune));
            }
            match src.dv_profile {
                Some(5) => ep.warn("Dolby Vision profile 5 has no HDR10 fallback: it becomes AV1 profile 10.0 and needs a player that supports Dolby Vision in AV1."),
                Some(7) => ep.warn("Dolby Vision profile 7: the enhancement layer is dropped and the RPU converted to profile 8.1 (AV1 profile 10.1)."),
                _ => {}
            }
            if self.tools.handbrake.is_none() {
                let links: Vec<PathBuf> = crate::tools::winget_links()
                    .map(|d| d.join(crate::tools::exe("HandBrakeCLI")))
                    .into_iter()
                    .collect();
                let hb = self
                    .installer
                    .system_tool(crate::tools::install::HANDBRAKE, "HandBrakeCLI", &links)
                    .map_err(|e| JobError::Io(std::io::Error::other(e.to_string())))?;
                let version = self
                    .runner
                    .output(&hb, &[OsString::from("--version")])
                    .ok()
                    .and_then(|o| {
                        o.stdout
                            .lines()
                            .chain(o.stderr.lines())
                            .find(|l| l.contains("HandBrake"))
                            .map(|l| l.trim().to_string())
                    });
                ep.info(&format!(
                    "  Using {}",
                    version.unwrap_or_else(|| "HandBrakeCLI".into())
                ));
                self.tools.handbrake = Some(hb);
            }
            let expected = if test_mode {
                s.frames
            } else {
                self.source_frames(p, ep).await?
            };
            ep.info(&format!("  Expected frames: {expected}"));
            if uses_chunks(s, p) {
                match self
                    .chunked_handbrake(p, expected, base, video_out, ep)
                    .await?
                {
                    Ok(()) => in_chunks = true,
                    Err(Pieces::Failed(why)) => return fail(why),
                    // Not every film can be cut to the frame: those are encoded as before
                    Err(Pieces::DontFit(why)) => {
                        ep.warn(&format!(
                            "{why}. Encoding this film in one piece instead (it can't be resumed)."
                        ));
                        WorkDir::new(&self.temp_dir, base).remove();
                    }
                }
            }
            if in_chunks {
                (expected, Some(0))
            } else {
                self.stage(&p.file.name, Stage::Video);
                (
                    expected,
                    self.handbrake_video(p, video_out, None, Span::whole(expected), ep)
                        .await?,
                )
            }
        } else {
            // ── upscale settings for this file (all decided in the plan) ──
            let deband_on = s.deband && self.tools.deband;
            let nat = &p.native;
            ep.info(&format!(
                "  Source: {}x{} {}, {} fps, SAR {}, matrix {}, field order {}, IVTC {}",
                src.width,
                src.height,
                src.codec,
                fmt_n(src.frame_rate, 3),
                p.sar,
                p.matrix_in,
                src.field_order.as_deref().unwrap_or("unknown"),
                p.ivtc_mode
            ));
            ep.info(&format!("  IVTC: {}  [{}]", p.ivtc_mode, p.ivtc_note));
            ep.info(&format!("  Crop: {}", p.crop_label()));
            if !p.upscale {
                ep.info(&format!(
                    "  Upscale: none, encoding at {}x{}",
                    p.out_w, p.out_h
                ));
            } else if s.use_topaz() {
                ep.info(&format!(
                    "  Upscale: {} -> {}x{}",
                    b.model_label, p.out_w, p.out_h
                ));
            } else {
                let native = if nat.height > 0 {
                    format!("{}p {}", nat.height, nat.name)
                } else {
                    "none".into()
                };
                ep.info(&format!("  Native: {native}  [{}]", p.native_note));
                if b.model == crate::settings::Model::Cugan {
                    ep.info(&format!(
                        "  Denoise: {}  [{}]",
                        noise_label(p.noise),
                        p.noise_note
                    ));
                }
                ep.info(&format!(
                    "  Upscale: {} -> {}x{} | deband: {} | temporal: {}",
                    b.model_label,
                    p.out_w,
                    p.out_h,
                    if deband_on { "on" } else { "off" },
                    if s.temporal { "on" } else { "off" }
                ));
            }

            // ── 1. expected frame count ──
            let mlrt = self.tools.mlrt.clone().unwrap_or_default();
            let script_args = cmd::vpy_args(b, p, &mlrt, &self.tools.mlrt_root, deband_on);
            ep.info("  Reading source (first run of a file builds an index) ...");
            self.stage(&p.file.name, Stage::Reading);
            let (code, out, err) = run_capture(
                &self.tools.vspipe,
                &cmd::vspipe_info_args(&script_args, &self.vpy),
                &self.control,
            )
            .await?;
            let info = format!("{out}{err}");
            let Some(expected) = info_frames(&info).filter(|_| code == Some(0)) else {
                ep.raw(&info);
                return fail("upscale script failed to load (details in the episode log)".into());
            };
            ep.info(&format!("  Expected frames: {expected}"));

            let rate = crate::tools::vapoursynth::info_rate(&info).unwrap_or("24");
            let dynamic = self.dynamic_hdr(p, expected, rate, base, ep).await?;

            // ── 2. upscale + AV1 encode ──
            if uses_chunks(s, p) {
                if let Err(why) = self
                    .chunked_video(
                        p,
                        &script_args,
                        expected,
                        base,
                        video_out,
                        ep,
                        dynamic.as_ref(),
                    )
                    .await?
                {
                    return fail(why);
                }
                in_chunks = true;
                (expected, Some(0))
            } else {
                self.stage(&p.file.name, Stage::Video);
                let code = self
                    .upscale_video(
                        p,
                        &script_args,
                        video_out,
                        Span::whole(expected),
                        ep,
                        None,
                        dynamic
                            .as_ref()
                            .map(|d| (d, if s.frames > 0 { p.start as u64 } else { 0 })),
                    )
                    .await?;
                whole = Some(script_args);
                (expected, code)
            }
        };

        if !tracks_only && (enc_exit != Some(0) || !video_out.is_file()) {
            return fail(format!(
                "encoder exited with {} (details in the episode log)",
                enc_exit.map_or("no exit code".into(), |c| c.to_string())
            ));
        }

        // ── 3. verify every frame made it (a copied video is the source's own) ──
        if !tracks_only {
            self.stage(&p.file.name, Stage::Verify);
            let actual = count_frames(&self.tools.ffprobe, video_out, &self.control).await?;
            // The upscale path must match exactly; HandBrake can legitimately differ by a frame or two
            let tolerance = if passthrough {
                2u64.max((expected as f64 * 0.001).ceil() as u64)
            } else {
                0
            };
            if expected == 0 {
                ep.warn(&format!(
                    "Couldn't count source frames; skipping the frame check ({actual} encoded)."
                ));
            } else if actual.abs_diff(expected) > tolerance {
                return fail(format!(
                    "frame count mismatch: expected {expected}, got {actual} (encode likely crashed; video file kept)"
                ));
            } else {
                ep.info(&format!("  Encoded frames verified: {actual}"));
            }
            // HandBrake reads timestamps itself. With IVTC the rate can legitimately change, and
            // a mixed soft-telecine source has no single rate to compare with.
            if !passthrough && p.ivtc_mode == "off" {
                let source = source_rate(src);
                let seconds =
                    format_duration(&self.tools.ffprobe, video_out, &self.control).await?;
                if let Some(rate) = wrong_rate(actual, seconds, source) {
                    return fail(format!(
                        "wrong frame rate: the video runs at {rate:.3} fps, the source at {source:.3} (video file kept)"
                    ));
                }
            }
            if s.picture_check && !in_chunks {
                let (reference, fps) = match &whole {
                    Some(args) => (
                        Reference::Script(args),
                        video_rate(&self.tools.ffprobe, video_out, &self.control).await?,
                    ),
                    None => (Reference::Source(handbrake_start(s, p)), source_rate(src)),
                };
                if let Err(why) = self
                    .check_picture(p, reference, video_out, actual, fps, 0.0, ep)
                    .await?
                {
                    return fail(why);
                }
            }
            if s.picture_check {
                ep.info("  Picture checked against the source");
            }
        }

        let mut vc = if passthrough || tracks_only {
            video_color(src, false)
        } else {
            p.color()
        };
        if let Some((w, h)) = p.display_dimensions() {
            // Non-square pixels kept (no upscale): tell players the display size
            vc.mkv_opts
                .extend(["--display-dimensions".to_string(), format!("0:{w}x{h}")]);
        }
        // A finished file for another folder (often a network share) is built next to the video
        // first and copied over with retries, so a share that drops for a moment costs a wait
        // instead of the job
        let staged = mux_staging(video_out, base, partial);
        let mux_to = staged.as_deref().unwrap_or(partial);
        let mut temp_files = Vec::new();
        // The finished file is named after the source (rips are renamed before they're encoded)
        let title = p.file.stem();
        let (video_in, from) = if tracks_only {
            let id = p.tracks.as_ref().map_or(0, |t| t.video_id);
            (p.file.path.as_path(), cmd::VideoFrom::Source(id))
        } else if passthrough {
            (video_out, cmd::VideoFrom::HandBrake)
        } else {
            (video_out, cmd::VideoFrom::Encoded)
        };
        let mux_args = if test_mode {
            // Test clips are video-only: source audio/subs would be the wrong length
            ep.info("  Test clip: muxing video only.");
            cmd::mkvmerge_args(mux_to, video_in, from, &vc, &p.file.path, &title, None).0
        } else {
            // ── 4. tracks to keep (decided in the plan) ──
            let tp = p
                .tracks
                .as_ref()
                .expect("tracks planned for non-skip routes");
            if tp.audio_fallback {
                ep.warn(&format!(
                    "No {} audio found; keeping all audio rather than producing a silent file.",
                    s.keep_languages.join("/")
                ));
            }
            for t in &tp.audio_tracks {
                let keep = tp.keep_audio.contains(&t.id);
                let was = t
                    .track_name
                    .as_deref()
                    .filter(|n| !n.is_empty())
                    .map(|n| format!(" '{n}'"))
                    .unwrap_or_default();
                let to = if keep {
                    format!(" -> '{}'", t.new_name.as_deref().unwrap_or(""))
                } else if tp.lossless_dropped.contains(&t.id) {
                    " (lossless; the DD+ track stands in for it)".to_string()
                } else if tp.duplicates_dropped.contains(&t.id) {
                    " (lossy copy of the lossless track)".to_string()
                } else if tp.dd_plus_replaced.contains(&t.id) {
                    " (made again from the lossless track)".to_string()
                } else {
                    String::new()
                };
                ep.info(&format!(
                    "  Audio #{} {} [{}]{was} -- {}{to}",
                    t.id,
                    t.codec,
                    t.iso,
                    if keep { "keep" } else { "drop" }
                ));
            }
            for t in &tp.sub_tracks {
                let keep = tp.keep_subs.contains(&t.id);
                ep.info(&format!(
                    "  Subs  #{} {} [{}] {} -- {}",
                    t.id,
                    t.codec,
                    t.iso,
                    t.track_name.as_deref().unwrap_or(""),
                    if keep { "keep" } else { "drop" }
                ));
            }
            for (id, name) in &tp.images_dropped {
                ep.info(&format!("  Attachment #{id} {name} -- drop (cover art)"));
            }

            // ── 5. EAC3 companion tracks ──
            self.stage(&p.file.name, Stage::Audio);
            let mut new_tracks = Vec::new();
            for e in &tp.eac3 {
                let _ = std::fs::create_dir_all(&self.temp_dir);
                let temp = self.temp_dir.join(format!(
                    "{}_stream{}.eac3",
                    NOT_SAFE.replace_all(base, "_"),
                    e.stream_index
                ));
                ep.info(&format!(
                    "  Stream #{} | {} | {} ch | lang={} -> EAC3 {}",
                    e.stream_index, e.codec, e.channels, e.lang_code, e.bitrate
                ));
                if run_logged(
                    &self.tools.ffmpeg,
                    &cmd::eac3_args(&p.file.path, e, &temp),
                    ep,
                    &self.control,
                )
                .await?
                    != Some(0)
                {
                    ep.warn(&format!(
                        "ffmpeg failed for stream #{}; skipping this track.",
                        e.stream_index
                    ));
                    continue;
                }
                temp_files.push(temp.clone());
                new_tracks.push(NewTrack {
                    path: temp,
                    name: e.name.clone(),
                    lang: e.lang_code.clone(),
                });
            }

            // ── 6. default tracks ──
            let langs: Vec<&str> = new_tracks.iter().map(|t| t.lang.as_str()).collect();
            let d = default_tracks(
                tp,
                &langs,
                &s.default_audio_language,
                &s.default_subtitle_language,
            );
            let (args, notes) = cmd::mkvmerge_args(
                mux_to,
                video_in,
                from,
                &vc,
                &p.file.path,
                &title,
                Some((tp, &new_tracks, &d)),
            );
            for n in notes {
                match n {
                    cmd::DefaultsNote::Audio(label) => {
                        ep.info(&format!("  Default audio: {label}"))
                    }
                    cmd::DefaultsNote::NoAudioInLanguage => ep.warn(&format!(
                        "No {} audio; keeping the source's default audio flags.",
                        d.audio_lang
                    )),
                    cmd::DefaultsNote::Subtitles(label) => {
                        ep.info(&format!("  Default subtitles: {label}"))
                    }
                    cmd::DefaultsNote::SubtitlesNone(why) => ep.info(&format!(
                        "  Default subtitles: none{}",
                        why.map(|w| format!(" ({w})")).unwrap_or_default()
                    )),
                    cmd::DefaultsNote::NoSubtitlesInLanguage => ep.warn(&format!(
                        "No {} subtitles; keeping the source's default subtitle flags.",
                        s.default_subtitle_language
                    )),
                }
            }
            args
        };

        // ── 7. mux to .partial.mkv (or the staging file), then rename ──
        self.stage(&p.file.name, Stage::Muxing);
        ep.info("  Muxing ...");
        let mux_exit = self.mux_retrying(&mux_args, mux_to, ep).await;
        for t in &temp_files {
            let _ = std::fs::remove_file(t);
        }
        let mux_exit = mux_exit?;
        // mkvmerge exit 1 = warnings
        if mux_exit.is_none_or(|c| c >= 2) {
            let _ = std::fs::remove_file(mux_to);
            return fail(format!(
                "mkvmerge failed (exit {}); video file kept",
                mux_exit.map_or("?".into(), |c| c.to_string())
            ));
        }
        if let Some(staged) = &staged {
            let dir = partial.parent().unwrap_or(partial);
            ep.info(&format!(
                "  Copying the finished file to {} ...",
                dir.display()
            ));
            let started = Instant::now();
            let copied = transfer::copy_retrying(
                staged,
                partial,
                &self.control,
                &transfer::OUTPUT_RETRY_WAITS,
                |e, wait| {
                    ep.warn(&format!(
                        "Couldn't write to {} ({e}); trying again in {}.",
                        dir.display(),
                        hms(wait)
                    ))
                },
            )
            .await;
            if copied.is_err() && self.control.is_cancelled() {
                return Err(JobError::Cancelled);
            }
            if let Err(e) = copied {
                let _ = std::fs::remove_file(staged);
                return fail(format!(
                    "couldn't copy the finished file to {} ({e}); video file kept",
                    dir.display()
                ));
            }
            ep.info(&format!("  Copied in {}", hms(started.elapsed())));
            let _ = std::fs::remove_file(staged);
        }
        let renamed = transfer::with_retries(
            &transfer::OUTPUT_RETRY_WAITS,
            &self.control,
            |e, wait| {
                ep.warn(&format!(
                    "Couldn't rename {} ({e}); trying again in {}.",
                    partial.display(),
                    hms(wait)
                ))
            },
            || async { std::fs::rename(partial, mkv) },
        )
        .await;
        if renamed.is_err() && self.control.is_cancelled() {
            return Err(JobError::Cancelled);
        }
        renamed?;
        if !self.keep_ivf {
            let _ = std::fs::remove_file(video_out);
        }
        // The chunks are in the finished file now
        WorkDir::new(&self.temp_dir, base).remove();
        let _ = std::fs::remove_dir_all(hdr_dir(&self.temp_dir, base));

        // ── 8. comparison screenshots (upscaled files) ──
        if !passthrough && !tracks_only {
            self.stage(&p.file.name, Stage::Compare);
            match self.save_comparisons(p, mkv, base, ep).await {
                Err(JobError::Cancelled) => return Err(JobError::Cancelled),
                Err(JobError::Io(e)) => ep.warn(&format!("Comparison images failed: {e}")),
                Ok(()) => {}
            }
        }

        // ── 8b. VMAF, when asked for, on encode-only jobs (it also needs the source) ──
        if s.vmaf {
            match self.measure_quality(p, mkv, ep).await {
                Err(JobError::Cancelled) => return Err(JobError::Cancelled),
                Err(JobError::Io(e)) => ep.warn(&format!("VMAF couldn't be measured: {e}")),
                Ok(()) => {}
            }
        }

        // ── 9. DeleteSource / ReplaceSource: the comparisons were the last use of the source ──
        let dynamic = p.src.dv_profile.is_some() || p.src.hdr10_plus;
        let lost = if dynamic && p.route != Route::Tracks {
            let made = crate::probe::probe_source(self.runner, &self.tools.ffprobe, mkv)
                .unwrap_or_default();
            lost_hdr(&p.src, &made)
        } else {
            None
        };
        if let Some(lost) = lost {
            let mut note = format!("The new file has no {lost}, which the source has");
            if p.route == Route::Handbrake {
                note.push_str(": this HandBrake was built without it");
            }
            if s.delete_source || s.replace_source {
                note.push_str(". The original was kept");
            }
            ep.warn(&format!("{note}."));
            return Ok(Outcome::Done(mkv.to_path_buf(), Some(note)));
        }
        if (s.delete_source || s.replace_source)
            && let Some(replaced) = self.remove_source(p, mkv, ep).await?
        {
            return Ok(Outcome::Done(replaced, None));
        }
        Ok(Outcome::Done(mkv.to_path_buf(), None))
    }

    /// VMAF of the finished file against its source, logged and sent as [`Event::Quality`].
    /// Only an encode that keeps the source's frames can be compared frame by frame: no
    /// upscale, no inverse telecine, and not a test clip.
    async fn measure_quality(
        &self,
        p: &FilePlan,
        mkv: &Path,
        ep: &EpisodeLog<'_>,
    ) -> Result<(), JobError> {
        let s = &self.batch.resolved.settings;
        let passthrough = p.route == Route::Handbrake;
        let why_not = if p.route == Route::Tracks {
            Some("Tracks only copies the video as it is")
        } else if s.frames > 0 {
            Some("test clips aren't measured")
        } else if !passthrough && p.upscale {
            Some("an upscale has no source of the same size to compare with")
        } else if !passthrough && p.ivtc_mode != "off" {
            Some("inverse telecine changed the frames")
        } else {
            None
        };
        if let Some(why) = why_not {
            ep.info(&format!("  VMAF: not measured ({why})."));
            return Ok(());
        }
        self.stage(&p.file.name, Stage::Quality);
        ep.info("  Measuring VMAF (every 5th frame) ...");
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
        let args = cmd::vmaf_args(
            mkv,
            &p.file.path,
            p.crop,
            p.src.width,
            p.src.height,
            threads,
        );
        let (_, _, log) = run_capture(&self.tools.ffmpeg, &args, &self.control).await?;
        match cmd::parse_vmaf(&log) {
            Some(vmaf) => {
                ep.info(&format!("  VMAF: {vmaf:.2}"));
                let _ = self.events.send(Event::Quality {
                    job_id: p.file.name.clone(),
                    vmaf,
                });
            }
            None => {
                let last = log
                    .lines()
                    .rev()
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or("");
                ep.warn(&format!("VMAF couldn't be measured ({})", last.trim()));
            }
        }
        Ok(())
    }

    /// Moves the source to the Recycle Bin (Trash) when the finished file lasts as long as it
    /// does. Test clips, a duration that doesn't match or a failed delete keep the source.
    /// With ReplaceSource the finished file first moves next to the source and takes its name
    /// once the source is gone; returns where it ended up.
    async fn remove_source(
        &self,
        p: &FilePlan,
        mkv: &Path,
        ep: &EpisodeLog<'_>,
    ) -> Result<Option<PathBuf>, JobError> {
        let source = &p.file.path;
        let replace = self.batch.resolved.settings.replace_source;
        if self.batch.resolved.settings.frames > 0 {
            ep.info("  Test clip: source kept (DeleteSource applies to whole episodes).");
            return Ok(None);
        }
        let out_dur = format_duration(&self.tools.ffprobe, mkv, &self.control).await?;
        let src_dur = p.src.duration;
        // The frame check already passed; this catches a mux that lost part of the file
        let tolerance = 1f64.max(src_dur * 0.001);
        if src_dur <= 0.0 || (out_dur - src_dur).abs() > tolerance {
            ep.warn(&format!(
                "Source kept: the output lasts {out_dur:.1} s, the source {src_dur:.1} s ({}).",
                source.display()
            ));
            return Ok(None);
        }
        // The new file waits next to the source, so the source is only deleted once its
        // replacement is already in that folder
        let dest = source.with_extension("mkv");
        let staged = source.with_extension("upscale.partial.mkv");
        if replace {
            if dest != *source && dest.exists() {
                ep.warn(&format!("Source kept: {} already exists.", dest.display()));
                return Ok(None);
            }
            ep.info(&format!(
                "  Moving the new file to {} ...",
                staged.display()
            ));
            if let Err(e) = move_file(mkv, &staged).await {
                let _ = std::fs::remove_file(&staged);
                ep.warn(&format!(
                    "Source kept: couldn't move the new file next to it ({e})."
                ));
                return Ok(None);
            }
        }
        let removed = if self.batch.resolved.settings.source_is_rip {
            std::fs::remove_file(source)
        } else {
            crate::platform::move_to_trash(source)
        };
        if let Err(e) = removed {
            ep.warn(&format!(
                "Source kept: couldn't delete {} ({e}).",
                source.display()
            ));
            if replace && move_file(&staged, mkv).await.is_err() {
                ep.warn(&format!("The new file is at {}.", staged.display()));
                return Ok(Some(staged));
            }
            return Ok(None);
        }
        ep.info(&format!(
            "  {}: {}",
            if self.batch.resolved.settings.source_is_rip {
                "Raw rip deleted"
            } else {
                "Source moved to the trash"
            },
            source.display()
        ));
        if !replace {
            return Ok(None);
        }
        match std::fs::rename(&staged, &dest) {
            Ok(()) => {
                ep.info(&format!("  New file in place: {}", dest.display()));
                Ok(Some(dest))
            }
            Err(e) => {
                ep.warn(&format!(
                    "Couldn't rename {} to {} ({e}).",
                    staged.display(),
                    dest.display()
                ));
                Ok(Some(staged))
            }
        }
    }

    async fn run_job(&mut self, p: &FilePlan) -> (Outcome, Duration) {
        let b = self.batch;
        let s = &b.resolved.settings;
        let base = output_base(b, p);
        let dir = final_dir(b, &b.out_dir);
        let mkv = dir.join(format!("{base}.mkv"));
        let partial = dir.join(format!("{base}.partial.mkv"));
        let start = Instant::now();

        if p.route == Route::Skip {
            self.log
                .info(&format!("Skipping {} ({})", p.file.name, p.note));
            return (Outcome::Skipped(p.note.clone()), Duration::ZERO);
        }
        if mkv.exists() {
            self.log
                .info(&format!("Skipping {} (output exists)", p.file.name));
            return (Outcome::Skipped("output exists".into()), Duration::ZERO);
        }
        if let Err(e) = std::fs::create_dir_all(&dir) {
            let why = format!("can't create {} ({e})", dir.display());
            return (Outcome::Failed(why), Duration::ZERO);
        }
        // Another machine writing to the same output folder may be on this episode: claim it
        // before touching its partial files (claim.rs)
        let host = host_name();
        let _claim = match Claim::acquire(&b.out_dir, &base, &host) {
            Ok(Ok(mut claim)) => {
                claim.keep_fresh();
                Some(claim)
            }
            Ok(Err(holder)) => {
                let why = format!("{BUSY_PREFIX}{}", holder.label(&host));
                self.log.info(&format!("Skipping {} ({why})", p.file.name));
                return (Outcome::Skipped(why), Duration::ZERO);
            }
            Err(e) => {
                self.log.warn(&format!(
                    "Couldn't claim {} in the output folder ({e}); encoding without a claim.",
                    p.file.name
                ));
                None
            }
        };
        // It may have finished elsewhere between the check above and the claim
        if mkv.exists() {
            self.log
                .info(&format!("Skipping {} (output exists)", p.file.name));
            return (Outcome::Skipped("output exists".into()), Duration::ZERO);
        }
        let _ = std::fs::remove_file(&partial);
        let staged = |video_out: &Path| mux_staging(video_out, &base, &partial);

        // Free space: stop the batch rather than fail hours into an encode, on the output
        // drive and the temp drive (chunks and temporary audio). On one drive they add up.
        let need = space_needed(p.file.size, p.route);
        let temp_need = temp_needed(p, uses_chunks(s, p));
        let mut checks = vec![(b.out_dir.as_path(), need, "output")];
        if crate::platform::same_volume(&self.temp_dir, &b.out_dir) {
            checks[0].1 += temp_need;
        } else {
            checks.push((self.temp_dir.as_path(), temp_need, "temp"));
        }
        for (dir, need, drive) in checks {
            if let Some(free) = free_space(dir).filter(|f| *f < need) {
                self.log.warn(&format!(
                    "Not enough disk space for {}: about {} GB needed, {} GB free on the {drive} drive. Stopping the batch.",
                    p.file.name,
                    fmt_n(need as f64 / GB as f64, 0),
                    fmt_n(free as f64 / GB as f64, 0)
                ));
                return (
                    Outcome::StopBatch("not enough disk space (batch stopped)".into()),
                    Duration::ZERO,
                );
            }
        }

        let log_path = b.out_dir.join("logs").join(format!("{base}.log"));
        // A restarted job keeps its log, so the earlier attempt stays readable
        if !self.restart {
            let _ = std::fs::remove_file(&log_path);
        }
        let file = match OpenOptions::new().create(true).append(true).open(&log_path) {
            Ok(f) => f,
            Err(e) => {
                return (
                    Outcome::Failed(format!("can't write {}: {e}", log_path.display())),
                    Duration::ZERO,
                );
            }
        };
        let ep = EpisodeLog {
            batch: self.log,
            file: Mutex::new(file),
            path: log_path,
            job_id: p.file.name.clone(),
            events: self.events.clone(),
        };
        let _ = self.events.send(Event::JobStarted {
            job_id: p.file.name.clone(),
            file: p.file.path.clone(),
        });

        let rule = "==============================================";
        ep.info("");
        ep.info(rule);
        ep.info(&format!("  {}", p.file.name));
        if p.route == Route::Tracks {
            ep.info("  Tracks only: no video encode");
        } else {
            ep.info(&format!(
                "  CRF {}, preset {} | {}",
                s.crf, s.preset, s.svt_params
            ));
        }
        ep.info(rule);
        if self.restart {
            let note = chunks::resume_note(&self.temp_dir, &base)
                .map(|n| format!(" ({n})"))
                .unwrap_or_default();
            ep.info(&format!("=== Restarted after an interruption{note} ==="));
        }

        let chunked = uses_chunks(s, p);
        let video_out = if p.route == Route::Handbrake || chunked {
            b.out_dir.join(format!("{base}.video.mkv"))
        } else {
            b.out_dir.join(format!("{base}.ivf"))
        };
        // Left over from an attempt that stopped while copying
        if let Some(f) = staged(&video_out) {
            let _ = std::fs::remove_file(f);
        }
        let outcome = match self
            .run_file(p, &ep, &base, &partial, &mkv, &video_out)
            .await
        {
            Ok(o) => o,
            Err(JobError::Cancelled) => {
                let _ = std::fs::remove_dir_all(hdr_dir(&self.temp_dir, &base));
                // Partial outputs of a cancelled job are deleted, chunks included. Killed
                // processes release their files a moment later on Windows, so retry for a few seconds.
                for _ in 0..50 {
                    let work = WorkDir::new(&self.temp_dir, &base);
                    work.remove();
                    if !work.exists() {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                let staged = staged(&video_out);
                for f in [Some(&video_out), Some(&partial), staged.as_ref()]
                    .into_iter()
                    .flatten()
                {
                    for _ in 0..50 {
                        if !f.exists() || std::fs::remove_file(f).is_ok() {
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                }
                ep.warn("Cancelled; partial files deleted.");
                Outcome::Cancelled
            }
            Err(JobError::Io(e)) => Outcome::Failed(e.to_string()),
        };
        match &outcome {
            Outcome::Failed(why) => ep.warn(&format!("{}: {why}", p.file.name)),
            Outcome::Done(out, _) => ep.info(&format!(
                "  Done in {} -> {}",
                hms(start.elapsed()),
                out.display()
            )),
            _ => {}
        }
        (outcome, start.elapsed())
    }

    /// Runs every planned file in order. Returns the summary rows.
    pub async fn run_batch(&mut self) -> Vec<JobResult> {
        let mut results = Vec::new();
        let (mut done, mut failed, mut skipped, mut cancelled) = (0, 0, 0, false);
        for p in &self.batch.plans {
            if self.control.is_cancelled() {
                cancelled = true;
                break;
            }
            let (outcome, took) = self.run_job(p).await;
            let id = p.file.name.clone();
            let time = if took.is_zero() {
                String::new()
            } else {
                hms(took)
            };
            let (result, event) = match outcome {
                Outcome::Done(output, note) => {
                    done += 1;
                    (
                        "done".to_string(),
                        Event::JobDone {
                            job_id: id,
                            output,
                            seconds: took.as_secs(),
                            note,
                        },
                    )
                }
                Outcome::Skipped(why) => {
                    skipped += 1;
                    let r = if why == "output exists" {
                        "skipped".to_string()
                    } else {
                        format!("skipped ({why})")
                    };
                    (
                        r,
                        Event::JobSkipped {
                            job_id: id,
                            reason: why,
                        },
                    )
                }
                Outcome::Failed(why) | Outcome::StopBatch(why) => {
                    failed += 1;
                    (
                        format!("FAILED: {why}"),
                        Event::JobFailed {
                            job_id: id,
                            reason: why,
                        },
                    )
                }
                Outcome::Cancelled => {
                    cancelled = true;
                    (
                        "cancelled".to_string(),
                        Event::JobFailed {
                            job_id: id,
                            reason: "cancelled".into(),
                        },
                    )
                }
            };
            let stop = result.ends_with("(batch stopped)") || cancelled;
            let _ = self.events.send(event);
            results.push(JobResult {
                file: p.file.name.clone(),
                result,
                time,
            });
            if stop {
                break;
            }
            if self.control.stopping() {
                self.log.info("Stopping after the current file, as asked.");
                break;
            }
        }

        self.log.info("");
        self.log.info("Summary");
        for r in &results {
            self.log
                .info(&format!("  {:<8} {}  {}", r.time, r.file, r.result));
        }
        let logs = self.batch.out_dir.join("logs");
        let mut line = format!(
            "Output: {}   Logs: {}",
            self.batch.out_dir.display(),
            logs.display()
        );
        if self.batch.resolved.settings.screenshots > 0 {
            line.push_str(&format!(
                "   Comparisons: {}",
                self.batch.out_dir.join("compare").display()
            ));
        }
        self.log.info(&line);
        let _ = self.events.send(Event::BatchDone {
            done,
            failed,
            skipped,
            cancelled,
        });
        results
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lost_dolby_vision_and_hdr10_plus_are_noticed() {
        let info = |dv_profile, hdr10_plus| crate::probe::SourceInfo {
            dv_profile,
            hdr10_plus,
            ..Default::default()
        };
        let both = info(Some(8), true);
        // AV1 has a profile of its own
        assert_eq!(lost_hdr(&both, &info(Some(10), true)), None);
        assert_eq!(lost_hdr(&info(None, false), &info(None, false)), None);
        assert_eq!(
            lost_hdr(&both, &info(None, true)).as_deref(),
            Some("Dolby Vision")
        );
        assert_eq!(
            lost_hdr(&both, &info(None, false)).as_deref(),
            Some("Dolby Vision or HDR10+")
        );
    }

    #[test]
    fn the_next_chunk_starts_as_one_ends() {
        // Side by side, without overlap
        assert!(may_start(&[], 1, None) && !may_start(&[0], 1, None));
        assert!(may_start(&[900], 2, None) && !may_start(&[900, 0], 2, None));
        // Topaz: one at a time, and one more near its end
        assert!(may_start(&[], 1, Some(20)));
        assert!(!may_start(&[900], 1, Some(20)) && may_start(&[20], 1, Some(20)));
        assert!(!may_start(&[0, 0], 1, Some(20)), "never three pipelines");
        assert!(!may_start(&[900, 800], 2, Some(20)) && may_start(&[900, 3], 2, Some(20)));
    }

    #[test]
    fn frame_rate_check() {
        // Sample Film (2009): every frame present, stretched to 10.9 fps
        let film = 24000.0 / 1001.0;
        let rate = wrong_rate(114_228, 10_477.6, film).unwrap();
        assert!((rate - 10.902).abs() < 0.001);
        assert_eq!(wrong_rate(114_228, 4_764.259, film), None);
        // Nothing to compare: not a failure
        assert_eq!(wrong_rate(114_228, 0.0, film), None);
        assert_eq!(wrong_rate(0, 100.0, film), None);
        assert_eq!(wrong_rate(114_228, 4_764.259, 0.0), None);
    }

    #[test]
    fn a_stall_is_no_progress_for_too_long_while_not_paused() {
        let t0 = Instant::now();
        let at = |secs: u64| t0 + Duration::from_secs(secs);
        let mut s = Stall::new(t0);
        // Before the first frame there's longer to wait (engine builds, model downloads)
        assert!(!s.stalled(0, false, at(STALL_AFTER.as_secs() + 1)));
        assert!(s.stalled(0, false, at(STALL_BEFORE_FIRST.as_secs() + 1)));
        // Frames arriving reset the clock
        let mut s = Stall::new(t0);
        assert!(!s.stalled(10, false, at(60)));
        assert!(!s.stalled(10, false, at(60 + STALL_AFTER.as_secs())));
        assert!(s.stalled(10, false, at(61 + STALL_AFTER.as_secs())));
        assert!(!s.stalled(11, false, at(62 + STALL_AFTER.as_secs())));
        // A paused job isn't stalled, however long it waits, and gets the full time after
        let mut s = Stall::new(t0);
        assert!(!s.stalled(5, false, at(1)));
        assert!(!s.stalled(5, true, at(100_000)));
        assert!(!s.stalled(5, false, at(100_000 + STALL_AFTER.as_secs())));
        assert!(s.stalled(5, false, at(100_001 + STALL_AFTER.as_secs())));
    }

    #[test]
    fn a_tagged_frame_count_must_match_the_length() {
        let film = 24000.0 / 1001.0;
        assert!(plausible_frames(171_432, 7150.143, film));
        assert!(
            plausible_frames(171_430, 7150.143, film),
            "a frame or two off"
        );
        // The tags of a longer file this one was cut from
        assert!(!plausible_frames(171_432, 3600.0, film));
        assert!(!plausible_frames(0, 7150.143, film));
        assert!(!plausible_frames(171_432, 0.0, film));
        assert!(!plausible_frames(171_432, 7150.143, 0.0));
    }

    #[test]
    fn durations() {
        assert_eq!(hms(Duration::from_secs(3 * 3600 + 7 * 60 + 9)), "03:07:09");
    }

    #[test]
    fn handbrake_progress_lines() {
        let c = HB_PROGRESS
            .captures("Encoding: task 1 of 1, 12.34 % (45.67 fps, avg 44.00 fps, ETA 00h12m34s)")
            .unwrap();
        assert_eq!(
            (&c[1], c.get(2).map(|m| m.as_str())),
            ("12.34", Some("45.67"))
        );
        assert!(
            HB_PROGRESS
                .captures("Encoding: task 1 of 1, 0.10 %")
                .is_some()
        );
    }

    #[test]
    fn safe_names() {
        assert_eq!(
            NOT_SAFE.replace_all("Sample Long Film (2003) [BD]", "_"),
            "Sample_Long_Film__2003___BD_"
        );
        assert_eq!(NON_WORD.replace_all("Real-CUGAN", "_"), "Real_CUGAN");
    }

    #[test]
    fn a_file_for_another_folder_is_built_next_to_the_video() {
        let video = Path::new("C:/Upscaled/Show S01E01.video.mkv");
        let nas = Path::new("Z:/Media/Show/Season 1/Show S01E01.partial.mkv");
        assert_eq!(
            mux_staging(video, "Show S01E01", nas),
            Some(PathBuf::from("C:/Upscaled/Show S01E01.mux.mkv"))
        );
        let same = Path::new("C:/Upscaled/Show S01E01.partial.mkv");
        assert_eq!(mux_staging(video, "Show S01E01", same), None);
    }
}
