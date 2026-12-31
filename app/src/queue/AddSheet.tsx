import { useEffect, useState } from "react";
import { api, type OriginalFile, PROFILE_LABELS, type ProfileId, type ProteusPreset } from "../lib/api";
import { ADD_HELP, PROFILE_HELP, PROFILE_NOTE, PROFILE_SUMMARY } from "../lib/help";
import { ProfileLabel } from "../lib/ProfileLabel";
import { InfoMark, Tip } from "../lib/Tip";
import {
  type AddForm,
  buildOptions,
  defaultCrf,
  defaultForm,
  englishDefaults,
  formFromOptions,
  LOSSLESS_HINT,
  LOSSLESS_LABELS,
  ORIGINAL_LABELS,
  usesTopaz,
  upscales,
} from "./options";
import { normal, presetFor, showName } from "./proteus";
import { ProteusPanel } from "./ProteusPanel";
import { type EditTarget, useQueue } from "./store";

const input =
  "w-full rounded border border-neutral-300 bg-white px-2 py-1 text-sm dark:border-neutral-600 dark:bg-neutral-800";

function Field({ label, hint, help, children }: { label: string; hint?: string; help: string; children: React.ReactNode }) {
  return (
    <Tip text={help}>
      <label className="block text-sm">
        <span className="mb-1 block text-neutral-600 dark:text-neutral-300">
          {label}
          <InfoMark />
        </span>
        {children}
        {hint && <span className="mt-0.5 block text-xs text-neutral-500">{hint}</span>}
      </label>
    </Tip>
  );
}

/** A checkbox option with its explanation on hover. */
function Check({
  checked,
  onChange,
  help,
  children,
}: {
  checked: boolean;
  onChange: (v: boolean) => void;
  help: string;
  children: React.ReactNode;
}) {
  return (
    <Tip text={help} className="col-span-2">
      <label className="flex items-center gap-2 text-sm">
        <input type="checkbox" checked={checked} onChange={(e) => onChange(e.target.checked)} />
        <span>
          {children}
          <InfoMark />
        </span>
      </label>
    </Tip>
  );
}

/** What the sheet starts with: the profile picked last time and the Settings default. */
export interface AddDefaults {
  profile: ProfileId;
  original: OriginalFile;
  /** Settings' choice for lossless audio. */
  dropLossless?: boolean;
  /** Settings' AV1 preset for Topaz upscales; null = the engine's. */
  preset?: number | null;
  proteusPresets?: ProteusPreset[];
}

/**
 * The sheet for new files, and with `edit` for jobs already in the queue: it then starts from
 * their options, and saving plans them again.
 */
export function AddSheet({ paths, defaults, edit }: { paths: string[]; defaults: AddDefaults; edit?: EditTarget }) {
  const close = () => (edit ? useQueue.getState().setPendingEdit(null) : useQueue.getState().setPendingAdd(null));
  const [presets, setPresets] = useState(defaults.proteusPresets ?? []);
  useEffect(() => {
    // An edited job's sheet opens without the Settings; the presets follow
    if (edit) api.settings().then((s) => setPresets(s?.proteusPresets ?? []));
  }, [edit]);
  // The files this is about: the ones being added, or the first of the jobs being edited
  const editedFile = useQueue((s) => (edit ? s.snapshot.jobs.find((j) => j.id === edit.ids[0])?.file : undefined));
  const files = edit ? (editedFile ? [editedFile] : []) : paths;
  const [form, setForm] = useState<AddForm>(() =>
    edit
      ? formFromOptions(edit.options, defaults.profile)
      : {
          ...defaultForm(defaults.profile, defaults.original, defaults.dropLossless ?? false),
          topazFilter: normal(presetFor(presets, paths)?.filter ?? ""),
        },
  );
  const usedPreset = form.topazFilter ? presets.find((p) => normal(p.filter) === normal(form.topazFilter)) : undefined;
  // This computer's own preset, for new upscales that don't name one
  const ownPreset = usesTopaz(form.profile) ? defaults.preset : null;
  const [showOptions, setShowOptions] = useState(edit != null);
  const title = edit ? "Edit options" : "Add to queue";
  const [error, setError] = useState<string | null>(null);
  const set = <K extends keyof AddForm>(k: K, v: AddForm[K]) => setForm((f) => ({ ...f, [k]: v }));

  const add = async () => {
    try {
      const options = buildOptions(form);
      if (edit) await api.setOptions(edit.ids, options);
      else {
        if (ownPreset != null && !form.tracksOnly && options.Preset === undefined) options.Preset = ownPreset;
        await api.add(paths, options);
      }
      close();
    } catch (e) {
      setError(String(e instanceof Error ? e.message : e));
    }
  };

  return (
    <div className="fixed inset-0 z-10 flex items-center justify-center bg-black/40" role="dialog" aria-label={title}>
      <div className="max-h-[90vh] w-[30rem] overflow-auto rounded-lg bg-white p-5 shadow-xl dark:bg-neutral-900">
        <h2 className="text-base font-semibold">{title}</h2>
        <p className="mt-1 truncate text-sm text-neutral-500" title={edit ? edit.label : paths.join("\n")}>
          {edit ? edit.label : paths.length === 1 ? paths[0] : `${paths.length} items`}
        </p>
        {edit && <p className="mt-1 text-xs text-neutral-500">Saving analyses the file again with these options.</p>}

        <div className="mt-4 grid grid-cols-3 gap-2" role="radiogroup" aria-label="Profile">
          {(Object.keys(PROFILE_LABELS) as ProfileId[]).map((p) => (
            <Tip key={p} text={PROFILE_HELP[p]}>
              <button
                type="button"
                role="radio"
                aria-checked={form.profile === p}
                onClick={() => set("profile", p)}
                className={`h-full w-full rounded border px-2 py-2 text-sm leading-tight font-medium ${
                  form.profile === p
                    ? "border-blue-600 bg-blue-50 text-blue-700 dark:bg-blue-950 dark:text-blue-200"
                    : "border-neutral-300 dark:border-neutral-600"
                }`}
              >
                <ProfileLabel id={p} />
              </button>
            </Tip>
          ))}
        </div>
        <p className="mt-2 text-sm text-neutral-700 dark:text-neutral-200" aria-live="polite">
          {PROFILE_SUMMARY[form.profile]}
        </p>
        <p className="mt-0.5 text-xs text-neutral-500">{PROFILE_NOTE}</p>
        <p className="mt-1 text-xs text-neutral-500">
          An upscale-settings.json in the folder (or above it) still applies, e.g. {'{ "Content": "cg" }'}.
        </p>

        {usesTopaz(form.profile) && !form.tracksOnly && usedPreset && (
          <p className="mt-2 text-sm">
            Proteus preset: <span className="font-medium">{usedPreset.name}</span>
          </p>
        )}

        <Tip text={ADD_HELP.tracksOnly} className="mt-3 block">
        <label className="flex items-start gap-2 text-sm">
          <input type="checkbox" className="mt-0.5" checked={form.tracksOnly} onChange={(e) => set("tracksOnly", e.target.checked)} />
          <span>
            Tracks only, no video encode
            <InfoMark />
            <span className="block text-xs text-neutral-500">
              The audio and subtitles get the same treatment as an encode: languages kept, DD+ added where needed,
              tracks renamed, defaults set and the default audio first. The video is copied as it is. The profile
              picks the default-track rules, so choose the one the other files used.
            </span>
          </span>
        </label>
        </Tip>
        {form.tracksOnly && (
          <Tip text={ADD_HELP.rebuildDdPlus} className="ml-6 mt-2 block">
            <label className="flex items-start gap-2 text-sm">
              <input
                type="checkbox"
                className="mt-0.5"
                checked={form.rebuildDdPlus}
                onChange={(e) => set("rebuildDdPlus", e.target.checked)}
              />
              <span>
                Rebuild DD+ from the lossless track
                <InfoMark />
                <span className="block text-xs text-neutral-500">
                  Replaces a DD+ track an older version made with a new one, where the file still has the lossless
                  track it came from.
                </span>
              </span>
            </label>
          </Tip>
        )}

        <div className="mt-4">
          <Field
            label="Original file"
            help={ADD_HELP.original}
            hint={`After the new file passes its ${form.tracksOnly ? "length check" : "frame and duration checks"}. Network drives have no Recycle Bin: deleted for good. Test clips never delete. The default is in Settings.`}
          >
            <select className={input} value={form.original} onChange={(e) => set("original", e.target.value as OriginalFile)}>
              {(Object.keys(ORIGINAL_LABELS) as OriginalFile[]).map((o) => (
                <option key={o} value={o}>
                  {ORIGINAL_LABELS[o]}
                </option>
              ))}
            </select>
          </Field>
        </div>
        <div className="mt-3">
          <Field label="Lossless audio" help={ADD_HELP.lossless} hint={`${LOSSLESS_HINT} The default is in Settings.`}>
            <select
              className={input}
              value={form.dropLossless ? "drop" : "keep"}
              onChange={(e) => set("dropLossless", e.target.value === "drop")}
            >
              <option value="keep">{LOSSLESS_LABELS.keep}</option>
              <option value="drop">{LOSSLESS_LABELS.drop}</option>
            </select>
          </Field>
        </div>
        <div className="mt-3">
          <Check checked={form.keepAudioTitles} onChange={(v) => set("keepAudioTitles", v)} help={ADD_HELP.keepAudioTitles}>
            Keep the source's audio titles (which dub, which score)
          </Check>
        </div>

        <button
          type="button"
          className="mt-4 text-sm text-blue-700 hover:underline dark:text-blue-300"
          aria-expanded={showOptions}
          onClick={() => setShowOptions((s) => !s)}
        >
          {showOptions ? "▾" : "▸"} Options
        </button>
        {showOptions && (
          <div className="mt-2 grid grid-cols-2 gap-3">
            {!form.tracksOnly && (
              <>
                <Field label="CRF" help={ADD_HELP.crf} hint={`Default ${defaultCrf(form.profile)}`}>
                  <input className={input} inputMode="numeric" value={form.crf} onChange={(e) => set("crf", e.target.value)} />
                </Field>
                <Field label="Quality target" help={ADD_HELP.target} hint="VMAF, e.g. 97. Blank uses the CRF">
                  <input className={input} inputMode="decimal" value={form.target} onChange={(e) => set("target", e.target.value)} />
                </Field>
                <Field label="Preset" help={ADD_HELP.preset} hint={`Default ${ownPreset ?? 5}`}>
                  <input className={input} inputMode="numeric" value={form.preset} onChange={(e) => set("preset", e.target.value)} />
                </Field>
                {upscales(form.profile) && (
                  <Field label="Output size" help={ADD_HELP.height}>
                    <select className={input} value={form.height} onChange={(e) => set("height", e.target.value as AddForm["height"])}>
                      <option value="auto">Auto (1080p for SD and 720p, else 4K)</option>
                      <option value="2160">4K (2160p)</option>
                      <option value="1080">1080p</option>
                    </select>
                  </Field>
                )}
                {form.profile === "anime" ? (
                  <>
                    <Field label="Model" help={ADD_HELP.model}>
                      <select className={input} value={form.model} onChange={(e) => set("model", e.target.value as AddForm["model"])}>
                        <option value="cugan">Real-CUGAN</option>
                        <option value="esrgan">Real-ESRGAN</option>
                        <option value="esrgan-blend">Real-ESRGAN + waifu2x (grainy SD/DVD)</option>
                      </select>
                    </Field>
                    {form.model === "cugan" && (
                      <Field label="Denoise" help={ADD_HELP.denoise}>
                        <select className={input} value={form.denoise} onChange={(e) => set("denoise", e.target.value as AddForm["denoise"])}>
                          <option value="auto">Auto</option>
                          <option value="none">None</option>
                          <option value="light">Light</option>
                          <option value="strong">Strong</option>
                        </select>
                      </Field>
                    )}
                    <Field label="Native resolution" help={ADD_HELP.native}>
                      <select className={input} value={form.native} onChange={(e) => set("native", e.target.value as AddForm["native"])}>
                        <option value="auto">Auto</option>
                        <option value="off">Off</option>
                      </select>
                    </Field>
                  </>
                ) : usesTopaz(form.profile) ? (
                  <ProteusPanel
                    filter={form.topazFilter}
                    onChange={(f) => set("topazFilter", f)}
                    presets={presets}
                    onPresets={setPresets}
                    show={files.length > 0 ? showName(files[0]) : ""}
                    path={files[0]}
                    options={() => buildOptions(form)}
                  />
                ) : null}
              </>
            )}
            <Field label="Default audio" help={ADD_HELP.defaultAudio} hint={englishDefaults(form.profile) ? "Default eng" : "Default auto: eng if more channels, else jpn"}>
              <input className={input} value={form.defaultAudio} onChange={(e) => set("defaultAudio", e.target.value)} />
            </Field>
            <Field
              label="Default subtitles"
              help={ADD_HELP.defaultSubtitles}
              hint={englishDefaults(form.profile) ? "Default none" : "Default auto: full subs for jpn, signs for eng"}
            >
              <input className={input} value={form.defaultSubtitles} onChange={(e) => set("defaultSubtitles", e.target.value)} />
            </Field>
            {!form.tracksOnly && (
              <>
                <Check checked={form.filmGrain} onChange={(v) => set("filmGrain", v)} help={ADD_HELP.filmGrain}>
                  Film grain synthesis
                </Check>
                <Check checked={form.resumable} onChange={(v) => set("resumable", v)} help={ADD_HELP.resumable}>
                  Resumable encoding (survives closing the app)
                </Check>
                <Check checked={form.vmaf} onChange={(v) => set("vmaf", v)} help={ADD_HELP.vmaf}>
                  Measure quality (VMAF, encode-only files)
                </Check>
                <Check checked={form.testClip} onChange={(v) => set("testClip", v)} help={ADD_HELP.testClip}>
                  Test clip (30 s from the middle, video only)
                </Check>
              </>
            )}
            <div className="col-span-2">
              <Field label="Advanced (JSON)" help={ADD_HELP.advanced} hint='Any script setting, e.g. {"Temporal": true}'>
                <textarea
                  className={`${input} h-16 font-mono text-xs`}
                  value={form.advanced}
                  onChange={(e) => set("advanced", e.target.value)}
                />
              </Field>
            </div>
          </div>
        )}

        {error && <p className="mt-3 text-sm text-red-600">{error}</p>}
        <div className="mt-5 flex justify-end gap-2">
          <button type="button" className="rounded px-3 py-1.5 text-sm hover:bg-neutral-100 dark:hover:bg-neutral-800" onClick={close}>
            Cancel
          </button>
          <button type="button" className="rounded bg-blue-600 px-3 py-1.5 text-sm font-medium text-white" onClick={add}>
            {edit ? "Save" : "Add"}
          </button>
        </div>
      </div>
    </div>
  );
}
