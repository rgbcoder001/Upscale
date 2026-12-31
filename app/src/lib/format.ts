import type { Job, JobState, Stage } from "./api";

/** `1:02:03` or `4:05`. */
export function duration(seconds: number | null | undefined): string {
  if (seconds == null || !Number.isFinite(seconds)) return "";
  const s = Math.max(0, Math.round(seconds));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = String(s % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${sec}` : `${m}:${sec}`;
}

/** `3 h 20 min`, `12 min`: rounded, for estimates. */
export function roughly(seconds: number): string {
  const min = Math.max(1, Math.round(seconds / 60));
  if (min < 60) return `${min} min`;
  // Past an hour, to 5 minutes; past ten, to the hour
  const m = min < 600 ? Math.round(min / 5) * 5 : Math.round(min / 60) * 60;
  return `${Math.floor(m / 60)} h${m % 60 ? ` ${m % 60} min` : ""}`;
}

/**
 * Seconds until the queue is done, as far as known: what the running job has left and the
 * waiting jobs' estimates. `missing`: waiting jobs without one.
 */
export function timeLeft(jobs: Job[]): { seconds: number; missing: number } {
  let seconds = 0;
  let missing = 0;
  for (const j of jobs) {
    if (j.state === "running") seconds += j.progress?.etaSeconds ?? 0;
    else if (j.state === "queued" || j.state === "interrupted") {
      if (j.estimate?.seconds == null) missing += 1;
      else seconds += j.estimate.seconds;
    } else if (j.state === "analysing") missing += 1;
  }
  return { seconds, missing };
}

/** `1.4 GB`, `820 MB`. */
export function bytes(n: number | null | undefined): string {
  if (n == null || n <= 0) return "";
  const gb = n / 2 ** 30;
  if (gb >= 1) return `${gb.toFixed(1)} GB`;
  return `${Math.round(n / 2 ** 20)} MB`;
}

/** `-68%`: the change from `before` to `after`. */
export function percentChange(before: number | null | undefined, after: number | null | undefined): string {
  if (!before || !after) return "";
  const pct = Math.round(((after - before) / before) * 100);
  return `${pct > 0 ? "+" : pct < 0 ? "−" : ""}${Math.abs(pct)}%`;
}

/** The size column: the source, then the output (or the running encode's estimate, `~`). */
export function sizeSummary(job: Job): { text: string; title: string } {
  const src = job.sourceBytes;
  if (!src) return { text: "", title: "" };
  const done = job.state === "done" ? job.outputBytes : null;
  const projected = job.state === "running" ? job.progress?.projectedBytes : job.estimate?.bytes;
  const out = done ?? projected;
  if (!out) return { text: bytes(src), title: "Original size" };
  const est = done ? "" : "~";
  return {
    text: `${bytes(src)} → ${est}${bytes(out)} (${percentChange(src, out)})`,
    title: done ? "Original → new size" : "Original → estimated new size",
  };
}

/** `1.2 GB saved` when the files shrank, `47 MB larger` when they grew, nothing when equal. */
export function savedText(before: number, after: number): { text: string; grew: boolean } {
  if (after > before) return { text: `${bytes(after - before)} larger`, grew: true };
  if (after < before) return { text: `${bytes(before - after)} saved`, grew: false };
  return { text: "", grew: false };
}

/** Totals over the finished jobs that have both sizes. */
export function savings(jobs: Job[]): { done: number; before: number; after: number } {
  let done = 0;
  let before = 0;
  let after = 0;
  for (const j of jobs) {
    if (j.state === "done" && j.sourceBytes && j.outputBytes) {
      done += 1;
      before += j.sourceBytes;
      after += j.outputBytes;
    }
  }
  return { done, before, after };
}

/** Failed or cancelled: can be retried. */
export function hasFailed(job: Job): boolean {
  return job.state === "failed" || job.state === "cancelled";
}

/** Waiting (or stopped) jobs can get new options; running, ripping and finished ones can't. */
export function canEdit(job: Job): boolean {
  return job.state === "queued" || job.state === "interrupted" || job.state === "skipped" || hasFailed(job);
}

/** Anything but the running job can be removed; a job still being analysed is dropped. */
export function canRemove(job: Job): boolean {
  return job.state !== "running";
}

/** 0–1 progress of a job's current video stage, or null when unknown. */
export function fraction(job: Job): number | null {
  const p = job.progress;
  if (!p || p.framesTotal <= 0) return null;
  return Math.min(1, p.framesDone / p.framesTotal);
}

const stageLabels: Record<Stage, string> = {
  target: "Finding the CRF",
  reading: "Reading source",
  scenes: "Finding scene cuts",
  video: "Upscaling + encoding",
  joining: "Joining chunks",
  verify: "Verifying",
  audio: "Audio",
  muxing: "Muxing",
  compare: "Screenshots",
  quality: "Measuring quality",
};

const stateLabels: Record<JobState, string> = {
  analysing: "Analysing",
  queued: "Queued",
  running: "Running",
  done: "Done",
  failed: "Failed",
  skipped: "Skipped",
  cancelled: "Cancelled",
  interrupted: "Interrupted",
  waitingToRip: "Waiting to rip",
  ripping: "Ripping",
};

/** 0–1 of a disc title's rip, or null when it isn't ripping. */
export function ripFraction(job: Job): number | null {
  const r = job.rip;
  if (job.state !== "ripping" || !r || r.bytesTotal <= 0) return null;
  return Math.min(1, r.bytesDone / r.bytesTotal);
}

/** `12.3 of 29.9 GB · 20 MB/s · 14 min left` for a ripping title. */
export function ripText(job: Job): string {
  const r = job.rip;
  if (!r) return "";
  const gb = (n: number) => (n / 2 ** 30).toFixed(1);
  const parts = [`${gb(r.bytesDone)} of ${gb(r.bytesTotal)} GB`];
  if (r.mbPerS > 0) parts.push(`${r.mbPerS.toFixed(0)} MB/s`);
  if (r.etaSeconds != null) parts.push(`${duration(r.etaSeconds)} left`);
  return parts.join(" · ");
}

/** What the row shows as the job's status. */
export function statusLabel(job: Job): string {
  if (job.state === "running") {
    if (job.progress?.paused) return "Paused";
    // Encode-only routes (Live action, Anime AV1) don't upscale
    if (job.stage === "video" && !job.route?.startsWith("Upscale")) return "Encoding";
    return job.stage ? stageLabels[job.stage] : "Starting";
  }
  if (job.state === "done" && job.vmaf != null) return `Done · VMAF ${job.vmaf.toFixed(1)}`;
  if (job.state === "queued" && job.estimate?.seconds != null) return `Queued · ~${roughly(job.estimate.seconds)}`;
  return stateLabels[job.state];
}

/** Progress over the whole queue: finished jobs plus the running one's fraction. */
export function overall(jobs: Job[]): number | null {
  const counted = jobs.filter((j) => j.state !== "skipped" && j.state !== "failed" && j.state !== "cancelled");
  if (counted.length === 0) return null;
  let done = 0;
  for (const j of counted) {
    if (j.state === "done") done += 1;
    else if (j.state === "running") done += fraction(j) ?? 0;
  }
  return done / counted.length;
}
