// Seasons in the queue: the engine keeps a season's episodes together and in order (each job's
// `series`); here they're shown under one header that folds, and move as one.

import type { Job } from "../lib/api";
import type { Place } from "./reorder";

/** A run of episodes of one season (two or more, next to each other in the queue). */
export interface Group {
  kind: "group";
  key: string;
  /** "Show" or, when the queue has more than one season of the show, "Show · Season 2". */
  label: string;
  jobs: Job[];
  /** Queue index of the first and last episode. */
  start: number;
  end: number;
}

export interface Single {
  kind: "job";
  job: Job;
  index: number;
}

export type Block = Group | Single;

/** The queue as groups and single rows, in queue order. */
export function blocks(jobs: Job[]): Block[] {
  const seasons = new Map<string, Set<number>>();
  for (const j of jobs) {
    if (!j.series) continue;
    const show = j.series.show.toLowerCase();
    if (!seasons.has(show)) seasons.set(show, new Set());
    seasons.get(show)!.add(j.series.season);
  }
  const out: Block[] = [];
  let i = 0;
  while (i < jobs.length) {
    const s = jobs[i].series;
    let end = i;
    while (s && end + 1 < jobs.length && jobs[end + 1].series?.key === s.key) end++;
    if (s && end > i) {
      const several = (seasons.get(s.show.toLowerCase())?.size ?? 1) > 1;
      out.push({
        kind: "group",
        key: s.key,
        label: several ? `${s.show} · Season ${s.season}` : s.show,
        jobs: jobs.slice(i, end + 1),
        start: i,
        end,
      });
    } else {
      out.push({ kind: "job", job: jobs[i], index: i });
    }
    i = end + 1;
  }
  return out;
}

function span(b: Block): [number, number] {
  return b.kind === "group" ? [b.start, b.end] : [b.index, b.index];
}

/**
 * Where a group lands (an index among the jobs that stay in place, as `moveJobsTo` takes) for
 * Move to top / up / down / bottom. Up and down step over a whole neighbouring group.
 */
export function groupPlaceIndex(all: Block[], key: string, place: Place, count: number): number | null {
  const at = all.findIndex((b) => b.kind === "group" && b.key === key);
  if (at < 0) return null;
  const [start, end] = span(all[at]);
  const size = end - start + 1;
  switch (place) {
    case "top":
      return at === 0 ? null : 0;
    case "bottom":
      return at === all.length - 1 ? null : count - size;
    case "up":
      return at === 0 ? null : span(all[at - 1])[0];
    case "down":
      return at === all.length - 1 ? null : span(all[at + 1])[1] + 1 - size;
  }
}

/**
 * A drop point for a dragged group: insertion points inside another group snap to its nearer
 * edge, so a group never lands in the middle of another season.
 */
export function snapToBlocks(all: Block[], over: number): number {
  for (const b of all) {
    if (b.kind !== "group") continue;
    if (over > b.start && over <= b.end) return over - b.start <= b.end + 1 - over ? b.start : b.end + 1;
  }
  return over;
}

/** Progress of a group, for its header: "3 of 12 done · 1 failed". */
export function groupSummary(jobs: Job[]): string {
  const done = jobs.filter((j) => j.state === "done" || j.state === "skipped").length;
  const failed = jobs.filter((j) => j.state === "failed" || j.state === "cancelled").length;
  const parts = [`${done} of ${jobs.length} done`];
  if (failed > 0) parts.push(`${failed} failed`);
  return parts.join(" · ");
}

/** The ids of rows that show: a folded group's episodes are hidden. */
export function visibleIds(all: Block[], folded: string[]): string[] {
  return all.flatMap((b) =>
    b.kind === "job" ? [b.job.id] : folded.includes(b.key) ? [] : b.jobs.map((j) => j.id),
  );
}

/** The folded group that holds job `id`, if it's hidden in one. */
export function foldedGroupOf(all: Block[], folded: string[], id: string): string | null {
  for (const b of all) if (b.kind === "group" && folded.includes(b.key) && b.jobs.some((j) => j.id === id)) return b.key;
  return null;
}

/** Under a season's header the show is already named: `Show S01E02 Title.mkv` shows as `S01E02 Title.mkv`. */
export function episodeName(name: string): string {
  const at = name.search(/\bS\d{1,2}[\s._-]?E\d{1,3}/i);
  return at > 0 ? name.slice(at) : name;
}
