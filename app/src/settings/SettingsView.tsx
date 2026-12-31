import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useState } from "react";
import {
  api,
  folderLabel,
  type AppSettings,
  type LibraryKind,
  type MakemkvStatus,
  type OriginalFile,
  PROFILE_LABELS,
  type ProfileId,
  type ToolStatus,
} from "../lib/api";
import { SETTINGS_HELP } from "../lib/help";
import { InfoMark, Tip } from "../lib/Tip";
import { LOSSLESS_HINT, LOSSLESS_LABELS, ORIGINAL_LABELS } from "../queue/options";
import { SpeedTest } from "./SpeedTest";
import { TopazSetup } from "./TopazSetup";
import { UpdatesSection } from "./Updates";

const input =
  "min-w-0 flex-1 rounded border border-neutral-300 bg-white px-2 py-1 text-sm dark:border-neutral-600 dark:bg-neutral-800";
const button = "rounded px-3 py-1.5 text-sm hover:bg-neutral-200 disabled:opacity-40 dark:hover:bg-neutral-800";

function FolderField({
  label,
  value,
  onChange,
  hint,
  help,
}: {
  label: string;
  value: string;
  onChange: (v: string) => void;
  hint: string;
  help: string;
}) {
  const browse = async () => {
    const dir = await open({ directory: true, defaultPath: value || undefined });
    if (typeof dir === "string") onChange(dir);
  };
  return (
    <Tip text={help}>
      <label className="block text-sm text-neutral-600 dark:text-neutral-300">
        {label}
        <InfoMark />
      </label>
      <div className="mt-1 flex gap-2">
        <input className={input} value={value} onChange={(e) => onChange(e.target.value)} aria-label={label} />
        <button type="button" className={button} onClick={browse}>
          Browse
        </button>
      </div>
      <p className="mt-0.5 text-xs text-neutral-500">{hint}</p>
    </Tip>
  );
}

export function SettingsView() {
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [saved, setSaved] = useState(false);
  const [tools, setTools] = useState<ToolStatus[] | null>(null);
  const [busy, setBusy] = useState<string | null>("Checking tools ...");
  const [updateLog, setUpdateLog] = useState<string[]>([]);
  const [linux, setLinux] = useState(false);

  const loadTools = () =>
    api.toolsStatus().then((t) => {
      setTools(t);
      setBusy(null);
    });
  const refresh = () => {
    setBusy("Checking tools ...");
    loadTools();
  };
  useEffect(() => {
    api.settings().then(setSettings);
    api.appInfo().then((i) => setLinux(i?.os === "linux"));
    loadTools();
  }, []);

  const save = async () => {
    if (!settings) return;
    await api.setSettings(settings);
    setSaved(true);
    setTimeout(() => setSaved(false), 1500);
  };
  const update = async () => {
    setBusy("Updating tools (this can take a while: vs-mlrt is several GB) ...");
    setUpdateLog(await api.toolsUpdate());
    refresh();
  };

  return (
    <div className="h-full overflow-auto p-6">
      <section className="max-w-3xl space-y-4">
        <h2 className="text-base font-semibold">Folders</h2>
        {settings && (
          <>
            <FolderField
              label="Output folder"
              value={settings.outputDir}
              onChange={(outputDir) => setSettings({ ...settings, outputDir })}
              help={SETTINGS_HELP.outputDir}
              hint="One folder for every profile: finished files, logs, analysis cache and comparison images."
            />
            <FolderField
              label="Tools folder"
              value={settings.toolsDir}
              onChange={(toolsDir) => setSettings({ ...settings, toolsDir })}
              help={SETTINGS_HELP.toolsDir}
              hint="Python with VapourSynth, FFmpeg, MKVToolNix and, on Windows, vs-mlrt and HandBrakeCLI are downloaded here (about 4–5 GB on Windows, 1 GB on Linux, checked against SHA-256). Point it at an existing tools folder to reuse its vs-mlrt and FFmpeg."
            />
            <FolderField
              label="Temp folder"
              value={settings.tempDir ?? ""}
              onChange={(tempDir) => setSettings({ ...settings, tempDir: tempDir || null })}
              help={SETTINGS_HELP.tempDir}
              hint="Chunks of resumable encodes and temporary audio. Empty = a work folder in this computer's local app data, so it's never shared with another machine."
            />
            <Tip text={SETTINGS_HELP.systemTools}>
              <label className="flex items-center gap-2 text-sm">
                <input
                  type="checkbox"
                  checked={settings.useSystemTools ?? false}
                  onChange={(e) => setSettings({ ...settings, useSystemTools: e.target.checked })}
                />
                <span>
                  Use system tools (PATH, your own Python) instead of the tools folder
                  <InfoMark />
                </span>
              </label>
            </Tip>
            <h2 className="pt-4 text-base font-semibold">New jobs</h2>
            <Tip text={SETTINGS_HELP.original}>
              <label className="block text-sm text-neutral-600 dark:text-neutral-300" htmlFor="original-file">
                Original file
                <InfoMark />
              </label>
              <select
                id="original-file"
                className={`${input} mt-1 w-full max-w-xs`}
                value={settings.originalFile ?? "keep"}
                onChange={(e) => setSettings({ ...settings, originalFile: e.target.value as OriginalFile })}
              >
                {(Object.keys(ORIGINAL_LABELS) as OriginalFile[]).map((o) => (
                  <option key={o} value={o}>
                    {ORIGINAL_LABELS[o]}
                  </option>
                ))}
              </select>
              <p className="mt-0.5 text-xs text-neutral-500">
                What the Add sheet starts with. You can still change it for each folder or file you add.
              </p>
            </Tip>
            <Tip text={SETTINGS_HELP.lossless}>
              <label className="block text-sm text-neutral-600 dark:text-neutral-300" htmlFor="lossless-audio">
                Lossless audio
                <InfoMark />
              </label>
              <select
                id="lossless-audio"
                className={`${input} mt-1 w-full max-w-xs`}
                value={settings.dropLossless ? "drop" : "keep"}
                onChange={(e) => setSettings({ ...settings, dropLossless: e.target.value === "drop" })}
              >
                <option value="keep">{LOSSLESS_LABELS.keep}</option>
                <option value="drop">{LOSSLESS_LABELS.drop}</option>
              </select>
              <p className="mt-0.5 text-xs text-neutral-500">
                {LOSSLESS_HINT} What the Add and Rip sheets start with; you can change it for each add or rip.
              </p>
            </Tip>
            <WatchSettings settings={settings} onChange={setSettings} />
            <h2 className="pt-4 text-base font-semibold">Encoding</h2>
            <Tip text={SETTINGS_HELP.parallelChunks}>
              <label className="block text-sm text-neutral-600 dark:text-neutral-300" htmlFor="parallel-chunks">
                Chunks at once (Anime AV1)
                <InfoMark />
              </label>
              <select
                id="parallel-chunks"
                className={`${input} mt-1 w-full max-w-xs`}
                value={settings.parallelChunks ?? 1}
                onChange={(e) => setSettings({ ...settings, parallelChunks: Number(e.target.value) })}
              >
                <option value={1}>1 (one after another)</option>
                <option value={2}>2</option>
                <option value={3}>3</option>
              </select>
              <p className="mt-0.5 text-xs text-neutral-500">
                Encodes several chunks of an Anime AV1 job side by side on this computer. It can finish sooner on a CPU
                with many cores; compare the fps with 1 before keeping it. Topaz upscales have their own setting
                below.
              </p>
            </Tip>
            <SpeedTest settings={settings} onChange={setSettings} />
            {linux && <TopazSetup status={tools?.find((t) => t.name === "Topaz Video AI")} onDone={refresh} />}
            <RipSettings
              settings={settings}
              onChange={setSettings}
              makemkv={tools?.find((t) => t.name === "MakeMKV")}
              onMakemkvInstalled={() => {
                // The core saved the approval; keep this copy in step so Save doesn't undo it
                setSettings((s) => (s ? { ...s, makemkvApproved: true } : s));
                refresh();
              }}
            />
            <div className="flex items-center gap-3">
              <Tip text={SETTINGS_HELP.save} as="span" className="inline-block">
                <button type="button" className="rounded bg-blue-600 px-3 py-1.5 text-sm font-medium text-white" onClick={save}>
                  Save
                </button>
              </Tip>
              {saved && <span className="text-sm text-green-700">Saved</span>}
            </div>
          </>
        )}
      </section>

      <section className="mt-8 max-w-5xl">
        <div className="flex items-center gap-2">
          <h2 className="text-base font-semibold">Tools</h2>
          <div className="flex-1" />
          {busy && <span className="text-sm text-neutral-500">{busy}</span>}
          <Tip text={SETTINGS_HELP.refreshTools} as="span" className="inline-block">
            <button type="button" className={button} disabled={busy != null} onClick={refresh}>
              Refresh
            </button>
          </Tip>
          <Tip text={SETTINGS_HELP.updateTools} as="span" className="inline-block">
            <button type="button" className={button} disabled={busy != null} onClick={update}>
              Update tools
            </button>
          </Tip>
        </div>
        <p className="mt-1 text-xs text-neutral-500">
          Each Upscale version uses tested versions of its tools. Missing tools, and tools a new Upscale version
          moves to, are installed when a batch starts; Update tools does it now and runs the self-tests.
        </p>
        <table className="mt-3 w-full text-left text-sm">
          <thead className="text-xs text-neutral-500">
            <tr>
              <th className="py-1 pr-2" />
              <th className="py-1 pr-4">Tool</th>
              <th className="py-1 pr-4">Version</th>
              <th className="py-1">Path / note</th>
            </tr>
          </thead>
          <tbody>
            {(tools ?? []).map((t) => (
              <tr key={t.name} className="border-t border-neutral-200 align-top dark:border-neutral-800">
                <td className={`py-1 pr-2 ${t.ok ? "text-green-600" : "text-amber-600"}`}>{t.ok ? "✓" : "–"}</td>
                <td className="py-1 pr-4 whitespace-nowrap">{t.name}</td>
                <td className="py-1 pr-4 whitespace-nowrap">{t.version ?? ""}</td>
                <td className="py-1 break-all text-neutral-600 dark:text-neutral-400">
                  {t.path}
                  {t.note && <span className="block text-xs text-neutral-500">{t.note}</span>}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
        {updateLog.length > 0 && (
          <pre className="mt-4 max-h-64 overflow-auto rounded bg-neutral-100 p-3 font-mono text-xs dark:bg-neutral-800">{updateLog.join("\n")}</pre>
        )}
      </section>

      <UpdatesSection />
    </div>
  );
}

/** Settings → Watch folder: where new videos are queued from, and how. */
function WatchSettings({ settings, onChange }: { settings: AppSettings; onChange: (s: AppSettings) => void }) {
  const on = !!settings.watchFolder;
  return (
    <>
      <h2 className="pt-4 text-base font-semibold">Watch folder</h2>
      <FolderField
        label="Queue new videos from"
        value={settings.watchFolder ?? ""}
        onChange={(dir) => onChange({ ...settings, watchFolder: dir || null })}
        help={SETTINGS_HELP.watchFolder}
        hint="They get the Proteus settings saved under their show's name, and the choices above. Empty = off."
      />
      <Tip text={SETTINGS_HELP.watchProfile}>
        <label className="block text-sm text-neutral-600 dark:text-neutral-300" htmlFor="watch-profile">
          Profile for new videos
          <InfoMark />
        </label>
        <select
          id="watch-profile"
          className={`${input} mt-1 w-full max-w-xs disabled:opacity-40`}
          disabled={!on}
          value={settings.watchProfile ?? "anime-topaz"}
          onChange={(e) => onChange({ ...settings, watchProfile: e.target.value as ProfileId })}
        >
          {(Object.keys(PROFILE_LABELS) as ProfileId[]).map((p) => (
            <option key={p} value={p}>
              {PROFILE_LABELS[p]}
            </option>
          ))}
        </select>
      </Tip>
      <Tip text={SETTINGS_HELP.watchStart}>
        <label className={`flex items-center gap-2 text-sm ${on ? "" : "opacity-40"}`}>
          <input
            type="checkbox"
            disabled={!on}
            checked={settings.watchStart ?? false}
            onChange={(e) => onChange({ ...settings, watchStart: e.target.checked })}
          />
          <span>
            Start the queue when a new video is found
            <InfoMark />
          </span>
        </label>
      </Tip>
    </>
  );
}

/** Settings → Ripping: library folders, the TMDB token and the default languages. */
function RipSettings({
  settings,
  onChange,
  makemkv,
  onMakemkvInstalled,
}: {
  settings: AppSettings;
  onChange: (s: AppSettings) => void;
  makemkv?: ToolStatus;
  onMakemkvInstalled: () => void;
}) {
  const folders = settings.libraryFolders ?? [];
  const setFolders = (libraryFolders: typeof folders) => onChange({ ...settings, libraryFolders });
  const add = async () => {
    const dir = await open({ directory: true });
    if (typeof dir === "string" && !folders.some((f) => f.path === dir)) {
      const added = { path: dir, kind: (/movie/i.test(dir) ? "movies" : "shows") as LibraryKind };
      setFolders([...folders, { ...added, name: folderLabel(added) }]);
    }
  };
  return (
    <>
      <h2 className="pt-4 text-base font-semibold">Ripping</h2>
      <MakemkvSetting status={makemkv} onInstalled={onMakemkvInstalled} />
      <div>
        <span className="block text-sm text-neutral-600 dark:text-neutral-300">Library folders</span>
        <ul className="mt-1 space-y-1" aria-label="Library folders">
          {folders.map((f, i) => (
            <li key={f.path} className="flex items-center gap-2">
              <Tip text={SETTINGS_HELP.libraryName} as="span" className="inline-block">
                <input
                  aria-label={`Name of ${f.path}`}
                  className="w-40 rounded border border-neutral-300 bg-white px-2 py-1 text-sm dark:border-neutral-600 dark:bg-neutral-800"
                  value={f.name ?? ""}
                  placeholder={folderLabel({ ...f, name: "" })}
                  onChange={(e) => setFolders(folders.map((g, j) => (j === i ? { ...g, name: e.target.value } : g)))}
                />
              </Tip>
              <span className="min-w-0 flex-1 truncate text-sm text-neutral-500" title={f.path}>
                {f.path}
              </span>
              <Tip text={SETTINGS_HELP.libraryKind} as="span" className="inline-block">
                <select
                  aria-label={`Kind of ${f.path}`}
                  className="rounded border border-neutral-300 bg-white px-2 py-1 text-sm dark:border-neutral-600 dark:bg-neutral-800"
                  value={f.kind}
                  onChange={(e) => setFolders(folders.map((g, j) => (j === i ? { ...g, kind: e.target.value as LibraryKind } : g)))}
                >
                  <option value="movies">Movies</option>
                  <option value="shows">Shows</option>
                </select>
              </Tip>
              <Tip text={SETTINGS_HELP.libraryRemove} as="span" className="inline-block">
                <button type="button" className={button} onClick={() => setFolders(folders.filter((_, j) => j !== i))}>
                  Remove
                </button>
              </Tip>
            </li>
          ))}
        </ul>
        <Tip text={SETTINGS_HELP.libraryAdd} as="span" className="mt-1 inline-block">
          <button type="button" className={button} onClick={add}>
            Add library folder
          </button>
        </Tip>
        <p className="mt-0.5 text-xs text-neutral-500">
          Categories for ripped discs, e.g. Anime Shows, TV Shows, Anime Movies, Movies: a name, a folder, and whether it
          holds movies or shows. A new file follows the style already in the folder.
        </p>
      </div>
      <FolderField
        label="Rip folder"
        value={settings.ripDir ?? ""}
        onChange={(ripDir) => onChange({ ...settings, ripDir: ripDir || null })}
        help={SETTINGS_HELP.ripDir}
        hint="Where MakeMKV writes each title (a movie can be 30 GB or more) before it's encoded into the library; the raw rip is deleted after a checked encode. Empty = a rips folder in the Temp folder, or in this computer's local work folder."
      />
      <Tip text={SETTINGS_HELP.tmdbToken}>
        <label className="block text-sm text-neutral-600 dark:text-neutral-300" htmlFor="tmdb-token">
          TMDB API Read Access Token
          <InfoMark />
        </label>
        <input
          id="tmdb-token"
          type="password"
          autoComplete="off"
          className={`${input} mt-1 w-full`}
          value={settings.tmdbToken ?? ""}
          onChange={(e) => onChange({ ...settings, tmdbToken: e.target.value.trim() })}
        />
        <p className="mt-0.5 text-xs text-neutral-500">
          For name suggestions: themoviedb.org → Settings → API. Without it, names are typed by hand.
        </p>
      </Tip>
      <Tip text={SETTINGS_HELP.keepLanguages}>
        <label className="block text-sm text-neutral-600 dark:text-neutral-300" htmlFor="keep-languages">
          Languages to keep
          <InfoMark />
        </label>
        <input
          id="keep-languages"
          className={`${input} mt-1 w-full max-w-xs`}
          defaultValue={(settings.keepLanguages ?? ["eng", "jpn", "spa"]).join(", ")}
          onBlur={(e) =>
            onChange({
              ...settings,
              keepLanguages: e.target.value
                .split(/[\s,]+/)
                .map((l) => l.trim().toLowerCase())
                .filter(Boolean),
            })
          }
        />
        <p className="mt-0.5 text-xs text-neutral-500">
          ISO 639-2 codes the Rip sheet starts with (eng, jpn, spa, chi, kor, …). Each disc can add or drop any.
        </p>
      </Tip>
    </>
  );
}

/** Settings → Ripping → MakeMKV: its status, and a one-time, confirmed install. */
function MakemkvSetting({ status, onInstalled }: { status?: ToolStatus; onInstalled: () => void }) {
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  const [log, setLog] = useState<string[]>([]);
  const install = async () => {
    setConfirming(false);
    setBusy(true);
    const lines = await api.makemkvInstall().catch((e) => [`ERROR: ${e}`]);
    setLog(lines);
    setBusy(false);
    onInstalled();
  };
  return (
    <div>
      <span className="block text-sm text-neutral-600 dark:text-neutral-300">MakeMKV</span>
      <div className="mt-1 flex items-center gap-3 text-sm">
        <span>
          {status === undefined
            ? "Checking ..."
            : status.ok
              ? `MakeMKV ${status.version ?? ""} is installed`
              : "Not installed: needed to rip discs"}
        </span>
        {status && !status.ok && !confirming && (
          <Tip text={SETTINGS_HELP.makemkvInstall} as="span" className="inline-block">
            <button type="button" className="rounded bg-blue-600 px-3 py-1 text-sm font-medium text-white disabled:opacity-40" disabled={busy} onClick={() => setConfirming(true)}>
              {busy ? "Installing ..." : "Install MakeMKV"}
            </button>
          </Tip>
        )}
      </div>
      {confirming && (
        <div role="alertdialog" aria-label="Install MakeMKV?" className="mt-2 max-w-xl rounded border border-amber-400 bg-amber-50 p-3 text-sm dark:border-amber-700 dark:bg-amber-950">
          <p className="font-semibold">Install MakeMKV?</p>
          <p className="mt-1">
            Upscale downloads the latest MakeMKV from makemkv.com and keeps it updated. MakeMKV isn&apos;t notarized by Apple, so
            macOS won&apos;t check it; Upscale checks every download against MakeMKV&apos;s PGP-signed hashes instead, and
            installs nothing that doesn&apos;t match. You only approve this once.
          </p>
          <div className="mt-2 flex gap-2">
            <button type="button" className="rounded bg-blue-600 px-3 py-1 text-sm font-medium text-white" onClick={install}>
              Install
            </button>
            <button type="button" className={button} onClick={() => setConfirming(false)}>
              Cancel
            </button>
          </div>
        </div>
      )}
      {log.length > 0 && <pre className="mt-2 max-h-40 overflow-auto rounded bg-neutral-100 p-2 font-mono text-xs dark:bg-neutral-800">{log.join("\n")}</pre>}
      {status?.ok && <MakemkvRegistration />}
      <p className="mt-0.5 text-xs text-neutral-500">MakeMKV reads Blu-rays and DVDs.</p>
    </div>
  );
}

/** `2026-11-03` → `Nov 3, 2026`, in the user's locale. */
function formatDate(iso: string): string {
  const [y, m, d] = iso.split("-").map(Number);
  return new Date(y, m - 1, d).toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric" });
}

const STATUS_COLOR: Record<MakemkvStatus["state"], string> = {
  registered: "font-medium text-green-700 dark:text-green-400",
  trial: "text-amber-700 dark:text-amber-400",
  expired: "font-medium text-red-600",
  unknown: "",
};

function statusText(s: MakemkvStatus): string {
  switch (s.state) {
    case "trial":
      return `Trial: ${s.daysLeft} of ${s.days} days left`;
    case "registered":
      return s.since ? `✓ Registered since ${formatDate(s.since)}` : "✓ Registered";
    case "expired":
      return `Expired: ${s.message}`;
    default:
      return "Not checked yet: insert a disc and click Check now";
  }
}

/** MakeMKV's trial or registration, and a field for the user's own key. */
function MakemkvRegistration() {
  const [status, setStatus] = useState<MakemkvStatus>({ state: "unknown" });
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const [result, setResult] = useState<{ ok: boolean; lines: string[] } | null>(null);
  useEffect(() => {
    api.makemkvStatus().then(setStatus);
  }, []);
  const check = async () => {
    setBusy("Reading the disc ...");
    setResult(null);
    await api
      .makemkvCheck()
      .then(setStatus)
      .catch((e) => setResult({ ok: false, lines: [String(e)] }));
    setBusy(null);
  };
  const register = async () => {
    setBusy("Registering ...");
    setResult(null);
    await api
      .makemkvRegister(key)
      .then((lines) => {
        setKey("");
        setStatus({ state: "registered", since: new Date().toLocaleDateString("sv-SE") });
        setResult({ ok: true, lines: lines.length ? lines : ["MakeMKV accepted the key."] });
      })
      .catch((e) => setResult({ ok: false, lines: [String(e)] }));
    setBusy(null);
  };
  return (
    <div className="mt-2 space-y-2">
      <div className="flex items-center gap-3 text-sm">
        <span className={STATUS_COLOR[status.state]} data-testid="makemkv-status">
          {statusText(status)}
        </span>
        <Tip text={SETTINGS_HELP.makemkvCheck} as="span" className="inline-block">
          <button type="button" className={button} disabled={busy !== null} onClick={check}>
            Check now
          </button>
        </Tip>
      </div>
      <Tip text={SETTINGS_HELP.makemkvKey} className="flex max-w-xl items-center gap-2">
        <input
          type="password"
          autoComplete="off"
          aria-label="MakeMKV key"
          placeholder="Paste your MakeMKV key"
          className={input}
          value={key}
          onChange={(e) => setKey(e.target.value)}
        />
        <button
          type="button"
          className="rounded bg-blue-600 px-3 py-1 text-sm font-medium text-white disabled:opacity-40"
          disabled={busy !== null || !key.trim()}
          onClick={register}
        >
          Register
        </button>
      </Tip>
      {busy && <p className="text-xs text-neutral-500">{busy}</p>}
      {result && (
        <p className={`text-xs ${result.ok ? "text-green-700" : "text-red-600"}`}>{result.lines.join(" ")}</p>
      )}
      {status.state === "registered" && (
        <p className="text-xs text-neutral-500">
          MakeMKV doesn&apos;t report when a key expires. Purchased keys don&apos;t; beta keys do. If yours expires, this turns red
          the next time a disc is read.
        </p>
      )}
      <p className="text-xs text-neutral-500">
        The key goes straight to MakeMKV; Upscale doesn&apos;t keep it. Ripping works while MakeMKV is registered or in its trial.
      </p>
    </div>
  );
}
