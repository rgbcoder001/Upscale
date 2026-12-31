import { open } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import { type AppSettings, api, type SpeedReport } from "../lib/api";
import { SETTINGS_HELP } from "../lib/help";
import { Tip } from "../lib/Tip";
import { useQueue } from "../queue/store";
import { suggestion, verdict } from "./speed";

const button = "rounded px-3 py-1.5 text-sm hover:bg-neutral-200 disabled:opacity-40 dark:hover:bg-neutral-800";
/** Settings → Speed: times this computer, and the AV1 preset upscales start with. */
export function SpeedTest({ settings, onChange }: { settings: AppSettings; onChange: (s: AppSettings) => void }) {
  const [busy, setBusy] = useState(false);
  const [report, setReport] = useState<SpeedReport | null>(null);
  const [error, setError] = useState<string | null>(null);
  const status = useQueue((s) => s.snapshot.status);

  const run = async (source: string | null) => {
    setBusy(true);
    setError(null);
    setReport(null);
    try {
      setReport(await api.speedTest(source));
    } catch (e) {
      setError(String(e instanceof Error ? e.message : e));
    }
    setBusy(false);
  };
  const choose = async () => {
    const file = await open({ multiple: false });
    if (typeof file === "string") run(file);
  };
  const row = (label: string, fps: number, strong = false) => (
    <tr key={label} className={strong ? "font-medium" : ""}>
      <td className="py-0.5 pr-6">{label}</td>
      <td className="py-0.5 text-right tabular-nums">{fps.toFixed(1)} fps</td>
    </tr>
  );

  const better = report && suggestion(report, settings);

  return (
    <>
      <h2 className="pt-4 text-base font-semibold">Speed</h2>
      <Tip text={SETTINGS_HELP.defaultPreset}>
        <label className="block text-sm text-neutral-600 dark:text-neutral-300" htmlFor="default-preset">
          AV1 preset for Topaz upscales
        </label>
        <select
          id="default-preset"
          className="mt-1 w-full max-w-xs rounded border border-neutral-300 bg-white px-2 py-1 text-sm dark:border-neutral-600 dark:bg-neutral-800"
          value={settings.defaultPreset ?? ""}
          onChange={(e) => onChange({ ...settings, defaultPreset: e.target.value === "" ? null : Number(e.target.value) })}
        >
          <option value="">5 (the usual)</option>
          <option value={4}>4 (slower, better)</option>
          <option value={6}>6 (faster)</option>
          <option value={8}>8 (much faster)</option>
        </select>
        <p className="mt-0.5 text-xs text-neutral-500">For this computer. A preset typed in the Add sheet still wins.</p>
      </Tip>
      <Tip text={SETTINGS_HELP.proteusAtOnce}>
        <label className="block text-sm text-neutral-600 dark:text-neutral-300" htmlFor="proteus-at-once">
          Proteus at once
        </label>
        <select
          id="proteus-at-once"
          className="mt-1 w-full max-w-xs rounded border border-neutral-300 bg-white px-2 py-1 text-sm dark:border-neutral-600 dark:bg-neutral-800"
          value={settings.proteusAtOnce ?? 1}
          onChange={(e) => onChange({ ...settings, proteusAtOnce: Number(e.target.value) })}
        >
          <option value={1}>1 (right for most graphics cards)</option>
          <option value={2}>2</option>
        </select>
      </Tip>
      <div className="flex items-center gap-2">
        <Tip text={SETTINGS_HELP.speedTest} as="span" className="inline-block">
          <button type="button" className={button} disabled={busy} onClick={() => run(null)}>
            Run speed test
          </button>
        </Tip>
        <button type="button" className={button} disabled={busy} onClick={choose}>
          Test with a video ...
        </button>
        {busy && (
          <button type="button" className={button} onClick={() => api.trialCancel()}>
            Stop
          </button>
        )}
        {busy && <span className="text-sm text-neutral-500">{status || "Starting ..."}</span>}
      </div>
      {error && <p className="text-sm text-red-600">{error}</p>}
      {report && (
        <div className="text-sm" data-testid="speed-report">
          <p className="text-neutral-500">From 1080p to 4K:</p>
          <table className="mt-1">
            <tbody>
              {report.proteus != null && row("Proteus alone", report.proteus)}
              {report.proteusTwo != null && row("Two Proteus at once", report.proteusTwo, report.atOnce === 2)}
              {report.av1.map((a) => row(`AV1 alone, preset ${a.preset}`, a.fps))}
              {report.both.map((a) => row(`Both, preset ${a.preset}`, a.fps, a.preset === report.suggested))}
            </tbody>
          </table>
          <p className="mt-1">{verdict(report)}</p>
          {better && (
            <button
              type="button"
              className="mt-1 rounded bg-blue-600 px-3 py-1 text-sm font-medium text-white"
              onClick={() => onChange({ ...settings, ...better.change })}
            >
              {better.label} (then Save)
            </button>
          )}
        </div>
      )}
    </>
  );
}
