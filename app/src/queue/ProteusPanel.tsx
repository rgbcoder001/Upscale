import { convertFileSrc, isTauri } from "@tauri-apps/api/core";
import { useMemo, useState } from "react";
import { api, type Look, type ProteusPreset } from "../lib/api";
import { ADD_HELP } from "../lib/help";
import { InfoMark, Tip } from "../lib/Tip";
import { ClipPlayer } from "./ClipPlayer";
import { estimates, filterText, isProteus, normal, savePreset, SLIDERS, sliderValue, withEstimate, withValue } from "./proteus";
import { useQueue } from "./store";

const input =
  "w-full rounded border border-neutral-300 bg-white px-2 py-1 text-sm dark:border-neutral-600 dark:bg-neutral-800";
const button = "rounded border border-neutral-300 px-2 py-1 text-sm hover:bg-neutral-100 disabled:opacity-40 dark:border-neutral-600 dark:hover:bg-neutral-800";
const errorText = (e: unknown) => String(e instanceof Error ? e.message : e);

/** Proteus's sliders, saved presets, and the button that tries settings on a frame. */
export function ProteusPanel({
  filter,
  onChange,
  presets,
  onPresets,
  show,
  path,
  options,
}: {
  /** The `tvai_up` filter; "" = Upscale's own. */
  filter: string;
  onChange: (filter: string) => void;
  presets: ProteusPreset[];
  onPresets: (presets: ProteusPreset[]) => void;
  /** The show being added: what a new preset is called. */
  show: string;
  /** The file (or folder) to try settings on. */
  path?: string;
  /** The job's other options, so a trial is cropped and sized like the real encode. */
  options: () => Record<string, unknown>;
}) {
  const [name, setName] = useState(show);
  const [error, setError] = useState<string | null>(null);
  const [comparing, setComparing] = useState(false);
  const current = normal(filter);
  const used = presets.find((p) => normal(p.filter) === current);

  const store = async (next: ProteusPreset[]) => {
    setError(null);
    try {
      const s = await api.settings();
      if (s) await api.setSettings({ ...s, proteusPresets: next });
      onPresets(next);
    } catch (e) {
      setError(errorText(e));
    }
  };

  return (
    <fieldset className="col-span-2 rounded border border-neutral-200 p-3 dark:border-neutral-700">
      <legend className="px-1 text-sm text-neutral-600 dark:text-neutral-300">Proteus</legend>
      <div className="flex items-end gap-2">
        <Tip text={ADD_HELP.proteusPreset} className="flex-1">
          <label className="block text-sm">
            <span className="mb-1 block text-neutral-600 dark:text-neutral-300">
              Settings
              <InfoMark />
            </span>
            <select
              className={input}
              value={used ? `p:${used.name}` : current === "" ? "default" : "custom"}
              onChange={(e) => {
                const v = e.target.value;
                const p = presets.find((q) => `p:${q.name}` === v);
                if (p) {
                  onChange(normal(p.filter));
                  setName(p.name);
                } else if (v === "default") onChange("");
              }}
            >
              <option value="default">Upscale's own</option>
              {presets.map((p) => (
                <option key={p.name} value={`p:${p.name}`}>
                  {p.name}
                </option>
              ))}
              {!used && current !== "" && <option value="custom">Changed</option>}
            </select>
          </label>
        </Tip>
        <Tip text={ADD_HELP.proteusCompare} as="span" className="inline-block">
          <button type="button" className={button} disabled={!path} onClick={() => setComparing(true)}>
            Compare settings ...
          </button>
        </Tip>
      </div>

      {isProteus(filter) && (
        <div className="mt-3 space-y-1.5">
          <Tip text={ADD_HELP.proteusEstimate}>
            <label className="flex items-center gap-2 text-sm">
              <input type="checkbox" checked={estimates(filter)} onChange={(e) => onChange(withEstimate(filter, e.target.checked))} />
              <span>
                Measure the picture first, then adjust by the sliders
                <InfoMark />
              </span>
            </label>
          </Tip>
          {SLIDERS.map((s) => {
            const value = sliderValue(filter, s.key);
            return (
              <Tip key={s.key} text={s.help}>
                <label className="flex items-center gap-2 text-sm">
                  <span className="w-40 shrink-0 text-neutral-600 dark:text-neutral-300">{s.label}</span>
                  <input
                    type="range"
                    className="min-w-0 flex-1"
                    min={s.min * 100}
                    max={100}
                    step={5}
                    value={Math.round(value * 100)}
                    onChange={(e) => onChange(withValue(filter, s.key, Number(e.target.value) / 100))}
                  />
                  <span className="w-9 text-right tabular-nums">{Math.round(value * 100)}</span>
                </label>
              </Tip>
            );
          })}
        </div>
      )}

      <div className="mt-3 flex items-end gap-2">
        <label className="block flex-1 text-sm">
          <span className="mb-1 block text-neutral-600 dark:text-neutral-300">Save as</span>
          <input className={input} value={name} placeholder="Show name" onChange={(e) => setName(e.target.value)} />
        </label>
        <button
          type="button"
          className={button}
          disabled={!name.trim()}
          onClick={() => store(savePreset(presets, { name, filter: filterText(filter) }))}
        >
          Save preset
        </button>
        {used && (
          <button type="button" className={button} onClick={() => store(presets.filter((p) => p !== used))}>
            Delete preset
          </button>
        )}
      </div>
      <p className="mt-0.5 text-xs text-neutral-500">A preset named like a show is picked by itself when you add that show.</p>
      {error && <p className="mt-1 text-xs text-red-600">{error}</p>}

      <details className="mt-2 text-sm">
        <summary className="cursor-pointer text-xs text-neutral-500">As tvai_up text</summary>
        <Tip text={ADD_HELP.topaz}>
          <input
            className={`${input} mt-1 font-mono text-xs`}
            aria-label="Topaz tvai_up settings"
            placeholder="Blank = Upscale's own"
            value={filter}
            onChange={(e) => onChange(e.target.value)}
          />
        </Tip>
      </details>

      {comparing && path && (
        <CompareSettings
          path={path}
          options={options}
          choices={choices(filter, presets, show)}
          onUse={(f) => {
            onChange(normal(f));
            setComparing(false);
          }}
          onClose={() => setComparing(false)}
        />
      )}
    </fieldset>
  );
}

interface Choice {
  label: string;
  filter: string;
}

/** What there is to compare: the settings in the sheet, Upscale's own, and the presets. */
function choices(filter: string, presets: ProteusPreset[], show: string): Choice[] {
  const all: Choice[] = [
    { label: "These settings", filter },
    { label: "Upscale's own", filter: "" },
    ...[...presets]
      .sort((a, b) => Number(b.name.toLowerCase() === show.toLowerCase()) - Number(a.name.toLowerCase() === show.toLowerCase()))
      .map((p) => ({ label: p.name, filter: p.filter })),
    { label: "Gentler", filter: gentler(filter) },
  ];
  return all.filter((c, i) => all.findIndex((d) => normal(d.filter) === normal(c.filter)) === i);
}

/** Half the noise removal, detail and sharpening: the usual next thing to try. */
function gentler(filter: string): string {
  if (!isProteus(filter)) return filter;
  return ["noise", "details", "blur"].reduce((f, k) => withValue(f, k, sliderValue(f, k) / 2), filter);
}

const MAX_CHOICES = 3;

/** The parts of the picture a moving comparison can show. */
const PARTS: { label: string; x: number; y: number }[] = [
  { label: "Middle", x: 0.5, y: 0.5 },
  { label: "Top left", x: 0, y: 0 },
  { label: "Top right", x: 1, y: 0 },
  { label: "Bottom left", x: 0, y: 1 },
  { label: "Bottom right", x: 1, y: 1 },
];

/** One frame or moment with up to three settings, switched in place so differences stand out. */
function CompareSettings({
  path,
  options,
  choices,
  onUse,
  onClose,
}: {
  path: string;
  options: () => Record<string, unknown>;
  choices: Choice[];
  onUse: (filter: string) => void;
  onClose: () => void;
}) {
  const [ticked, setTicked] = useState<number[]>(() => choices.map((_, i) => i).slice(0, MAX_CHOICES));
  const [at, setAt] = useState(50);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [moving, setMoving] = useState(false);
  const [part, setPart] = useState(0);
  const [made, setMade] = useState<{ files: string[]; choice: Choice | null }[]>([]);
  const [fps, setFps] = useState(24);
  const [shown, setShown] = useState(0);
  const [full, setFull] = useState(false);
  const status = useQueue((s) => s.snapshot.status);

  const run = async () => {
    setBusy(true);
    setError(null);
    try {
      const picked = ticked.map((i) => choices[i]);
      const look: Look = moving ? { kind: "clip", x: PARTS[part].x, y: PARTS[part].y } : { kind: "frame" };
      const { pictures, fps } = await api.proteusCompare(
        path,
        options(),
        picked.map((c) => filterText(c.filter)),
        at / 100,
        look,
      );
      setMade(pictures.map((files, i) => ({ files, choice: i === 0 ? null : picked[i - 1] })));
      setFps(fps);
      setShown(Math.min(1, pictures.length - 1));
    } catch (e) {
      setError(errorText(e));
    }
    setBusy(false);
  };
  const close = () => {
    if (busy) api.trialCancel();
    onClose();
  };
  const now = made[shown];
  const clips = useMemo(() => made.map((m) => m.files), [made]);
  const isClip = clips.some((c) => c.length > 1);

  return (
    <div className="fixed inset-0 z-20 flex flex-col gap-3 bg-white p-4 dark:bg-neutral-900" role="dialog" aria-label="Compare Proteus settings">
      <div className="flex flex-wrap items-center gap-4 text-sm">
        <h2 className="text-base font-semibold">Compare settings</h2>
        {choices.map((c, i) => (
          <label key={c.label} className="flex items-center gap-1.5">
            <input
              type="checkbox"
              checked={ticked.includes(i)}
              disabled={busy || (!ticked.includes(i) && ticked.length >= MAX_CHOICES)}
              onChange={(e) => setTicked(e.target.checked ? [...ticked, i].sort() : ticked.filter((t) => t !== i))}
            />
            {c.label}
          </label>
        ))}
        <label className="flex items-center gap-2">
          Where in the video
          <input type="range" min={5} max={95} value={at} disabled={busy} onChange={(e) => setAt(Number(e.target.value))} />
          <span className="w-9 tabular-nums">{at}%</span>
        </label>
        <label className="flex items-center gap-2">
          Show
          <select
            className="rounded border border-neutral-300 bg-white px-2 py-1 dark:border-neutral-600 dark:bg-neutral-800"
            value={moving ? part : "frame"}
            disabled={busy}
            onChange={(e) => {
              setMoving(e.target.value !== "frame");
              if (e.target.value !== "frame") setPart(Number(e.target.value));
            }}
          >
            <option value="frame">One whole frame</option>
            {PARTS.map((p, i) => (
              <option key={p.label} value={i}>
                Movement: {p.label.toLowerCase()}
              </option>
            ))}
          </select>
        </label>
        <button type="button" className="rounded bg-blue-600 px-3 py-1 font-medium text-white disabled:opacity-40" disabled={busy || ticked.length === 0} onClick={run}>
          {busy ? "Working ..." : made.length > 0 ? "Make again" : "Make pictures"}
        </button>
        <div className="flex-1" />
        <button type="button" className={button} onClick={close}>
          {busy ? "Stop" : "Close"}
        </button>
      </div>
      {error && <p className="text-sm text-red-600">{error}</p>}
      {busy && <p className="text-sm text-neutral-500">{status || "Starting ..."}</p>}
      {!busy && made.length === 0 && !error && (
        <p className="text-sm text-neutral-500">
          Upscales the same {moving ? "second and a half" : "frame"} with each ticked setting, about{" "}
          {moving ? "20" : "10"} seconds each. Then switch between them in place.
        </p>
      )}
      {now && (
        <>
          <div className="flex items-center gap-1" role="tablist" aria-label="Settings shown">
            {made.map((m, i) => (
              <button
                key={m.files[0]}
                type="button"
                role="tab"
                aria-selected={i === shown}
                className={`rounded px-3 py-1 text-sm ${i === shown ? "bg-blue-600 text-white" : "bg-neutral-200 dark:bg-neutral-700"}`}
                onClick={() => setShown(i)}
              >
                {m.choice?.label ?? "Source (scaled)"}
              </button>
            ))}
            {!isClip && (
              <label className="ml-3 flex items-center gap-1.5 text-sm">
                <input type="checkbox" checked={full} onChange={(e) => setFull(e.target.checked)} />
                Full size
              </label>
            )}
            <div className="flex-1" />
            {now.choice && (
              <button type="button" className={button} onClick={() => now.choice && onUse(now.choice.filter)}>
                Use {now.choice.label === "These settings" ? "these settings" : `"${now.choice.label}"`}
              </button>
            )}
          </div>
          {isClip ? (
            <ClipPlayer key={clips[0][0]} clips={clips} shown={shown} fps={fps} label={now.choice?.label ?? "Source"} />
          ) : (
            <div className="min-h-0 flex-1 overflow-auto rounded bg-black">
              {/* All stay loaded, so switching is instant and keeps the scroll position */}
              {made.map((m, i) => (
                <img
                  key={m.files[0]}
                  src={isTauri() ? convertFileSrc(m.files[0]) : m.files[0]}
                  alt={m.choice?.label ?? "Source"}
                  className={`${i === shown ? "" : "hidden"} ${full ? "max-w-none" : "mx-auto h-full object-contain"}`}
                />
              ))}
            </div>
          )}
        </>
      )}
    </div>
  );
}
