// Proteus settings: the sliders' values to and from a `tvai_up` filter, and presets saved by
// name. The filter text stays the one source of truth (`TopazFilter`); blank means Upscale's own.

import type { ProteusPreset } from "../lib/api";

/** Mirrors `DEFAULT_TOPAZ_FILTER` in core/src/settings.rs. */
export const DEFAULT_FILTER =
  "model=prob-4:scale=0:preblur=0.25:noise=0.75:details=0.75:halo=0.15:blur=0.5:compression=0.5:estimate=8:blend=0.75:device=0:vram=1:instances=1";

export interface Slider {
  key: string;
  label: string;
  min: number;
  help: string;
}

/** The names Topaz Video AI's own window uses, in its order. */
export const SLIDERS: Slider[] = [
  { key: "compression", label: "Fix compression", min: -1, help: "Removes blocks and smears left by heavy compression. Raise it for low-bitrate sources; too much softens clean ones." },
  { key: "details", label: "Improve detail", min: -1, help: "Brings out fine lines and texture. Too much makes line art look harsh." },
  { key: "blur", label: "Sharpen", min: -1, help: "Sharpens a soft picture. Leave it lower for sources that are already crisp." },
  { key: "noise", label: "Reduce noise", min: -1, help: "Removes grain and noise. Too much flattens painted backgrounds." },
  { key: "halo", label: "Dehalo", min: -1, help: "Removes the bright outlines old DVD masters have around lines." },
  { key: "preblur", label: "Anti-alias / deblur", min: -1, help: "Below 0 smooths jagged, stair-stepped lines. Above 0 corrects a blurry picture." },
  { key: "blend", label: "Recover original detail", min: 0, help: "Mixes the source back in, which keeps its texture and stops a plastic look." },
];

type Values = [string, string][];

function parse(filter: string): Values {
  return filter
    .trim()
    .replace(/^tvai_up=/, "")
    .split(":")
    .filter(Boolean)
    .map((kv) => {
      const at = kv.indexOf("=");
      return at < 0 ? [kv, ""] : [kv.slice(0, at), kv.slice(at + 1)];
    });
}

const effective = (filter: string) => filter.trim() || DEFAULT_FILTER;

/** Whether the sliders fit this filter: Proteus with plain numbers. */
export function isProteus(filter: string): boolean {
  const v = new Map(parse(effective(filter)));
  return /^prob-\d+$/.test(v.get("model") ?? "") && SLIDERS.every((s) => !v.has(s.key) || Number.isFinite(Number(v.get(s.key))));
}

export function sliderValue(filter: string, key: string): number {
  return Number(new Map(parse(effective(filter))).get(key) ?? 0);
}

/** `filter` with one value changed; "" when that makes it Upscale's own again. */
export function withValue(filter: string, key: string, value: number): string {
  const values = parse(effective(filter));
  const text = String(Math.round(value * 100) / 100);
  const at = values.findIndex(([k]) => k === key);
  if (at < 0) values.push([key, text]);
  else values[at] = [key, text];
  return normal(values.map(([k, v]) => `${k}=${v}`).join(":"));
}

/** Whether Topaz first measures the picture, and the sliders adjust what it found. */
export const estimates = (filter: string) => sliderValue(filter, "estimate") > 0;
export const withEstimate = (filter: string, on: boolean) => withValue(filter, "estimate", on ? 8 : 0);

/** "" for Upscale's own settings, however they are written. */
export function normal(filter: string): string {
  const key = (f: string) =>
    parse(f)
      .map(([k, v]) => `${k}=${v !== "" && Number.isFinite(Number(v)) ? Number(v) : v}`)
      .sort()
      .join(":");
  const f = filter.trim();
  return f === "" || key(f) === key(DEFAULT_FILTER) ? "" : f;
}

export const filterText = effective;

/** The show a file or folder belongs to: the name before "S01E02", or the folder above "Season 1". */
export function showName(path: string): string {
  const parts = path.split(/[\\/]/).filter(Boolean);
  let name = parts.pop() ?? "";
  const generic = /^(season|series|specials?|disc|volume|vol)\b[\s._-]*\d*$/i;
  while (generic.test(name) && parts.length > 0) name = parts.pop() ?? "";
  return name
    .replace(/\.(mkv|mp4|m4v|avi|ts|m2ts|mov|webm|vob|mpg|mpeg|wmv)$/i, "")
    .replace(/^\[[^\]]*\]\s*/, "")
    .replace(/[\s._-]*\b(S\d{1,2}[\s._-]*E\d{1,3}|\d{1,2}x\d{2,3}|(Season|Series)[\s._-]*\d+|S\d{1,2})\b.*$/i, "")
    .replace(/\s+-\s+\d{1,4}(v\d)?\b.*$/i, "")
    .replace(/[._]+/g, " ")
    .trim();
}

const same = (a: string, b: string) => a.trim().toLowerCase() === b.trim().toLowerCase();

export const presetNamed = (presets: ProteusPreset[], show: string) => presets.find((p) => same(p.name, show));

/** The preset saved for the show these paths belong to, when they all belong to one. */
export function presetFor(presets: ProteusPreset[], paths: string[]): ProteusPreset | undefined {
  const shows = paths.map(showName);
  if (shows.length === 0 || shows.some((s) => !same(s, shows[0]))) return undefined;
  return presetNamed(presets, shows[0]);
}

/** `presets` with this one added, or replacing the one with its name. */
export function savePreset(presets: ProteusPreset[], preset: ProteusPreset): ProteusPreset[] {
  const kept = presets.filter((p) => !same(p.name, preset.name));
  return [...kept, { ...preset, name: preset.name.trim() }].sort((a, b) => a.name.localeCompare(b.name));
}
