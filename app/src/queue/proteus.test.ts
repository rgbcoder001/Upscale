/// <reference types="node" />
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import {
  DEFAULT_FILTER,
  estimates,
  isProteus,
  normal,
  presetFor,
  savePreset,
  showName,
  SLIDERS,
  sliderValue,
  withEstimate,
  withValue,
} from "./proteus";

describe("Proteus filter", () => {
  it("has the engine's own settings", () => {
    const rust = readFileSync("../core/src/settings.rs", "utf8");
    expect(rust).toContain(`DEFAULT_TOPAZ_FILTER: &str = "${DEFAULT_FILTER}"`);
  });

  it("reads and changes one value, and is blank again when nothing differs", () => {
    expect(sliderValue("", "noise")).toBe(0.75);
    const less = withValue("", "noise", 0.2);
    expect(less).toBe(DEFAULT_FILTER.replace("noise=0.75", "noise=0.2"));
    expect(sliderValue(less, "noise")).toBe(0.2);
    expect(withValue(less, "noise", 0.75)).toBe("");
    expect(withValue("model=prob-4", "halo", 0.1 + 0.2)).toBe("model=prob-4:halo=0.3");
    expect(normal(`tvai_up=${DEFAULT_FILTER.replace("vram=1", "vram=1.0")}`)).toBe("");
  });

  it("turns the estimate off and on", () => {
    expect(estimates("")).toBe(true);
    const manual = withEstimate("", false);
    expect(estimates(manual)).toBe(false);
    expect(withEstimate(manual, true)).toBe("");
  });

  it("only has sliders for Proteus", () => {
    expect(isProteus("")).toBe(true);
    expect(isProteus("model=iris-3:noise=0")).toBe(false);
    expect(isProteus("model=prob-4:noise=lots")).toBe(false);
    for (const s of SLIDERS) expect(DEFAULT_FILTER).toContain(`${s.key}=`);
  });
});

describe("presets", () => {
  it("finds the show in a path", () => {
    expect(showName("/tv/Harbor Street/Season 1/Harbor Street - S01E03.mkv")).toBe("Harbor Street");
    expect(showName("D:\\TV\\Harbor Street\\Season 01")).toBe("Harbor Street");
    expect(showName("/tv/[Group] Harbor Street - 07 [1080p].mkv")).toBe("Harbor Street");
    expect(showName("/tv/Harbor.Street.S02E01.1080p.mkv")).toBe("Harbor Street");
    expect(showName("/tv/Room 104/Season 1")).toBe("Room 104");
    expect(showName("/movies/Night Train (1999).mkv")).toBe("Night Train (1999)");
  });

  it("picks the one named like the show, only when every path is that show", () => {
    const p = [{ name: "harbor street", filter: "model=prob-4:noise=0" }];
    expect(presetFor(p, ["/tv/Harbor Street - S01E01.mkv", "/tv/Harbor Street - S01E02.mkv"])).toBe(p[0]);
    expect(presetFor(p, ["/tv/Harbor Street - S01E01.mkv", "/tv/Other - S01E02.mkv"])).toBeUndefined();
    expect(presetFor(p, [])).toBeUndefined();
  });

  it("replaces a preset saved again", () => {
    const one = savePreset([], { name: " B ", filter: "x" });
    const two = savePreset(one, { name: "a", filter: "y" });
    expect(two.map((p) => p.name)).toEqual(["a", "B"]);
    expect(savePreset(two, { name: "b", filter: "z" })).toEqual([
      { name: "a", filter: "y" },
      { name: "b", filter: "z" },
    ]);
  });
});
