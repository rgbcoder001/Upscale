import { describe, expect, it } from "vitest";
import type { Job } from "../lib/api";
import { applyMove } from "./reorder";
import { blocks, episodeName, foldedGroupOf, groupPlaceIndex, groupSummary, snapToBlocks, visibleIds, type Group } from "./groups";

const ep = (id: string, show: string, season: number, episode: number, extra: Partial<Job> = {}): Job =>
  ({
    id,
    name: `${show} S0${season}E0${episode}.mkv`,
    state: "queued",
    series: { key: `${show.toLowerCase()}|${season}`, show, season, episode },
    ...extra,
  }) as Job;
const film = (id: string): Job => ({ id, name: `${id}.mkv`, state: "queued" }) as Job;

const ids = (jobs: Job[]) => jobs.map((j) => j.id);

describe("seasons in the queue", () => {
  const jobs = [film("f"), ep("a1", "Loki", 1, 1), ep("a2", "Loki", 1, 2), ep("b1", "Loki", 2, 1), ep("b2", "Loki", 2, 2), ep("c1", "Lantern", 1, 1), film("g")];

  it("groups runs of one season, named by season only when the show has several", () => {
    const all = blocks(jobs);
    expect(all.map((b) => (b.kind === "group" ? `${b.label} [${b.start}-${b.end}]` : b.job.id))).toEqual([
      "f",
      "Loki · Season 1 [1-2]",
      "Loki · Season 2 [3-4]",
      "c1", // one episode alone is a plain row
      "g",
    ]);
    expect((blocks(jobs.slice(0, 3))[1] as Group).label).toBe("Loki");
  });

  it("moves a whole season over its neighbours", () => {
    const all = blocks(jobs);
    const order = ids(jobs);
    const move = (key: string, place: "top" | "up" | "down" | "bottom") => {
      const g = all.find((b): b is Group => b.kind === "group" && b.key === key)!;
      const i = groupPlaceIndex(all, key, place, jobs.length);
      return i === null ? null : applyMove(order, ids(g.jobs), i);
    };
    expect(move("loki|2", "up")).toEqual(["f", "b1", "b2", "a1", "a2", "c1", "g"]);
    expect(move("loki|1", "down")).toEqual(["f", "b1", "b2", "a1", "a2", "c1", "g"]);
    expect(move("loki|2", "top")).toEqual(["b1", "b2", "f", "a1", "a2", "c1", "g"]);
    expect(move("loki|1", "bottom")).toEqual(["f", "b1", "b2", "c1", "g", "a1", "a2"]);
    expect(move("loki|2", "down")).toEqual(["f", "a1", "a2", "c1", "b1", "b2", "g"]);
    const first = blocks(jobs.slice(1));
    expect(groupPlaceIndex(first, "loki|1", "top", 6)).toBeNull();
    expect(groupPlaceIndex(first, "loki|1", "up", 6)).toBeNull();
  });

  it("never drops a season inside another", () => {
    const all = blocks(jobs);
    expect(snapToBlocks(all, 2)).toBe(1); // inside season 1 (rows 1-2): halfway goes to its top
    const long = blocks([ep("a1", "Loki", 1, 1), ep("a2", "Loki", 1, 2), ep("a3", "Loki", 1, 3), ep("a4", "Loki", 1, 4)]);
    expect(snapToBlocks(long, 1)).toBe(0); // nearer the top
    expect(snapToBlocks(long, 3)).toBe(4); // nearer the bottom
    expect(snapToBlocks(all, 3)).toBe(3); // between two seasons
    expect(snapToBlocks(all, 7)).toBe(7);
  });

  it("sums up a season and hides folded episodes", () => {
    expect(groupSummary([ep("x", "S", 1, 1, { state: "done" }), ep("y", "S", 1, 2, { state: "failed" }), ep("z", "S", 1, 3)])).toBe(
      "1 of 3 done · 1 failed",
    );
    const all = blocks(jobs);
    expect(visibleIds(all, ["loki|1"])).toEqual(["f", "b1", "b2", "c1", "g"]);
    expect(foldedGroupOf(all, ["loki|1"], "a2")).toBe("loki|1");
    expect(foldedGroupOf(all, ["loki|1"], "b2")).toBeNull();
  });

  it("names an episode without its show under the header", () => {
    expect(episodeName("Tales of the Teenage Mutant Ninja Turtles S02E01 - Mutant Battle Arena.mkv")).toBe("S02E01 - Mutant Battle Arena.mkv");
    expect(episodeName("Strike the Blood - S01E05.mkv")).toBe("S01E05.mkv");
    expect(episodeName("Interstellar (2014).mkv")).toBe("Interstellar (2014).mkv");
  });
});
