// The Add sheet's options, turned into job options (the script's setting names, see
// core/src/settings.rs). Anything left on "Auto" or blank is not set, so folder settings
// files and automatic analysis still decide it.

import { type OriginalFile, PROFILE_LABELS, type ProfileId } from "../lib/api";

/** Mirrors `DEFAULT_SVT_PARAMS` in core/src/settings.rs. */
export const DEFAULT_SVT_PARAMS =
  "enable-qm=1:qm-min=0:chroma-qm-min=4:enable-variance-boost=1:variance-boost-strength=3:adaptive-film-grain=1:film-grain=2";
/** Mirrors `LIVE_SVT_PARAMS` in core/src/settings.rs. */
export const LIVE_SVT_PARAMS =
  "enable-qm=1:qm-min=2:chroma-qm-min=8:qp-scale-compress-strength=1:variance-boost-strength=2:adaptive-film-grain=1:film-grain=4";

/** Profiles that upscale with Topaz (and take a `tvai_up` filter). */
export const usesTopaz = (p: ProfileId) => p === "anime-topaz" || p === "cg";
/** Profiles whose defaults are English audio and no subtitles. */
export const englishDefaults = (p: ProfileId) => p === "cg" || p === "live";
export const defaultCrf = (p: ProfileId) => (p === "live" ? 14 : 16);

/** The original-file choices, in the order the Add sheet and Settings show them. */
export const ORIGINAL_LABELS: Record<OriginalFile, string> = {
  keep: "Keep",
  delete: "Delete (Recycle Bin)",
  replace: "Replace with the new file",
};

/** The lossless-audio choices, as the Add sheet, Rip sheet and Settings show them. */
export const LOSSLESS_LABELS = { keep: "Keep", drop: "Drop once the DD+ track is made" } as const;
export const LOSSLESS_HINT =
  "DTS, DTS-HD, FLAC and PCM tracks are dropped once their DD+ track is made (or already in the file). TrueHD and Atmos are always kept.";

export interface AddForm {
  profile: ProfileId;
  /** Tracks only: audio and subtitles redone, the video copied as it is (no encode). */
  tracksOnly: boolean;
  /** With Tracks only: make the DD+ track again from the lossless one, replacing the old DD+. */
  rebuildDdPlus: boolean;
  crf: string;
  preset: string;
  /** Anime (vs-mlrt) model: Real-CUGAN, or Real-ESRGAN AnimeVideo v3 alone or with waifu2x mixed in. */
  model: "cugan" | "esrgan" | "esrgan-blend";
  /** Upscaled output height. Auto: 1080p for SD and 720p sources, 4K for the rest (the engine's default). */
  height: "auto" | "2160" | "1080";
  /**
   * Topaz model: Proteus or Iris (noisy, tape and low-bitrate SD). Auto: Anime (Topaz) picks per
   * show (Real-ESRGAN + waifu2x for clean SD, Iris for poor SD, Proteus for 720p and up); CG uses Proteus.
   */
  topazModel: "auto" | "proteus" | "iris";
  denoise: "auto" | "none" | "light" | "strong";
  native: "auto" | "off";
  topazFilter: string;
  filmGrain: boolean;
  defaultAudio: string;
  defaultSubtitles: string;
  testClip: boolean;
  /** Chunked encoding that survives closing the app. */
  resumable: boolean;
  /** After a checked encode: keep the source, delete it, or put the new file in its place. */
  original: OriginalFile;
  /** Drop DTS, FLAC and PCM audio once its DD+ track exists (TrueHD stays). */
  dropLossless: boolean;
  /** Audio names keep the source's title (which dub, which score). */
  keepAudioTitles: boolean;
  /** Measure VMAF after the encode (encode-only jobs). */
  vmaf: boolean;
  /** Extra settings as a JSON object, for power users. */
  advanced: string;
}

export function defaultForm(profile: ProfileId, original: OriginalFile = "keep", dropLossless = false): AddForm {
  return {
    profile,
    tracksOnly: false,
    rebuildDdPlus: false,
    crf: "",
    preset: "",
    model: "cugan",
    height: "auto",
    topazModel: "auto",
    denoise: "auto",
    native: "auto",
    topazFilter: "",
    filmGrain: true,
    defaultAudio: "",
    defaultSubtitles: "",
    testClip: false,
    resumable: true,
    original,
    dropLossless,
    keepAudioTitles: false,
    vmaf: false,
    advanced: "",
  };
}

/** SVT params without film-grain synthesis (what the script's -CompareGrain used). */
export function withoutGrain(params: string): string {
  const kept = params.split(":").filter((kv) => kv && !/^(adaptive-)?film-grain(-denoise)?=/.test(kv));
  return [...kept, "film-grain=0"].join(":");
}

const noise = { none: -1, light: 0, strong: 3 } as const;
/** Blend for "esrgan-blend": the share of waifu2x that kept grain and painted backgrounds on DVD tests. */
export const SD_BLEND = 0.3;
/** Profiles that upscale (and so take an output height). */
export const upscales = (p: ProfileId) => p !== "anime-av1" && p !== "live";

/** Set by the engine on a ripped title; it keeps them when the job is edited. */
const RIP_KEYS = ["OutputDir", "DeleteSource", "SourceIsRip"];
/** Stored by the engine once it has picked an upscaler for a show (AutoPick). */
const PICK_KEYS = ["Picked", "PickNote"];

/**
 * The form for a job's existing options (editing a queued job): the reverse of
 * `buildOptions`. Whatever the form has no field for goes to Advanced, so nothing is lost.
 * `fallback` is the profile when the options name none (a settings file decides it).
 */
export function formFromOptions(options: Record<string, unknown>, fallback: ProfileId): AddForm {
  const o = { ...options };
  if (o.SourceIsRip === true) for (const k of RIP_KEYS) delete o[k];
  // The engine's per-show pick: an edited job is looked at again
  for (const k of PICK_KEYS) delete o[k];
  const take = (k: string) => {
    const v = o[k];
    delete o[k];
    return v;
  };
  const content = o.Content;
  const profile = typeof content === "string" && content in PROFILE_LABELS ? (take("Content") as ProfileId) : fallback;
  const f = defaultForm(profile);
  if (o.TracksOnly === true) {
    f.tracksOnly = true;
    delete o.TracksOnly;
    if (o.RebuildDdPlus === true) {
      f.rebuildDdPlus = true;
      delete o.RebuildDdPlus;
    }
  }
  if (Number.isInteger(o.Crf)) f.crf = String(take("Crf"));
  if (Number.isInteger(o.Preset)) f.preset = String(take("Preset"));
  if (upscales(profile) && (o.Height === 1080 || o.Height === 2160)) {
    f.height = String(take("Height")) as AddForm["height"];
  }
  if (profile === "anime" && o.Model === "esrgan") {
    f.model = o.Blend === SD_BLEND ? "esrgan-blend" : "esrgan";
    delete o.Model;
    if (f.model === "esrgan-blend") delete o.Blend;
  }
  if (profile === "anime") {
    const level = (Object.keys(noise) as (keyof typeof noise)[]).find((k) => noise[k] === o.Noise);
    if (level) {
      f.denoise = level;
      delete o.Noise;
    }
    if (o.NativeHeight === 0) {
      f.native = "off";
      delete o.NativeHeight;
    }
  } else if (usesTopaz(profile)) {
    const model = typeof o.TopazModel === "string" ? o.TopazModel.toLowerCase() : "";
    // Proteus is CG's own default, so there it stays in Advanced
    if (model === "iris" || (model === "proteus" && profile === "anime-topaz")) {
      f.topazModel = model;
      delete o.TopazModel;
    }
    if (typeof o.TopazFilter === "string") f.topazFilter = take("TopazFilter") as string;
  }
  if (o.SvtParams === withoutGrain(profile === "live" ? LIVE_SVT_PARAMS : DEFAULT_SVT_PARAMS)) {
    f.filmGrain = false;
    delete o.SvtParams;
  }
  if (typeof o.DefaultAudioLanguage === "string") f.defaultAudio = take("DefaultAudioLanguage") as string;
  if (typeof o.DefaultSubtitleLanguage === "string") f.defaultSubtitles = take("DefaultSubtitleLanguage") as string;
  if (o.ResumableEncoding === false) {
    f.resumable = false;
    delete o.ResumableEncoding;
  }
  if (o.ReplaceSource === true) {
    f.original = "replace";
    delete o.ReplaceSource;
  } else if (o.DeleteSource === true) {
    f.original = "delete";
    delete o.DeleteSource;
  }
  if (o.DropLossless === true) {
    f.dropLossless = true;
    delete o.DropLossless;
  }
  if (o.KeepAudioTitles === true) {
    f.keepAudioTitles = true;
    delete o.KeepAudioTitles;
  }
  if (o.Vmaf === true) {
    f.vmaf = true;
    delete o.Vmaf;
  }
  if (o.Frames === 720 && o.Start === -1) {
    f.testClip = true;
    delete o.Frames;
    delete o.Start;
  }
  if (Object.keys(o).length > 0) f.advanced = JSON.stringify(o);
  return f;
}

/** Throws with a readable message when the advanced JSON is invalid. */
export function buildOptions(f: AddForm): Record<string, unknown> {
  const o: Record<string, unknown> = { Content: f.profile };
  const int = (v: string, name: string) => {
    const n = Number(v);
    if (!Number.isInteger(n)) throw new Error(`${name} must be a whole number`);
    return n;
  };
  // The profile still picks the default-track rules; the video settings don't apply
  const video = !f.tracksOnly;
  if (f.tracksOnly) o.TracksOnly = true;
  if (f.tracksOnly && f.rebuildDdPlus) o.RebuildDdPlus = true;
  if (video && f.crf.trim()) o.Crf = int(f.crf, "CRF");
  if (video && f.preset.trim()) o.Preset = int(f.preset, "Preset");
  if (!video) {
    // nothing else about the video
  } else if (f.profile === "anime") {
    if (f.model !== "cugan") o.Model = "esrgan";
    if (f.model === "esrgan-blend") o.Blend = SD_BLEND;
    // Denoise is Real-CUGAN's own setting
    if (f.model === "cugan" && f.denoise !== "auto") o.Noise = noise[f.denoise];
    if (f.native === "off") o.NativeHeight = 0;
  } else if (usesTopaz(f.profile)) {
    if (f.topazModel === "iris" || (f.topazModel === "proteus" && f.profile === "anime-topaz")) o.TopazModel = f.topazModel;
    if (f.topazFilter.trim()) o.TopazFilter = f.topazFilter.trim();
  }
  if (video && upscales(f.profile) && f.height !== "auto") o.Height = Number(f.height);
  if (video && !f.filmGrain) o.SvtParams = withoutGrain(f.profile === "live" ? LIVE_SVT_PARAMS : DEFAULT_SVT_PARAMS);
  if (f.defaultAudio.trim()) o.DefaultAudioLanguage = f.defaultAudio.trim().toLowerCase();
  if (f.defaultSubtitles.trim()) o.DefaultSubtitleLanguage = f.defaultSubtitles.trim().toLowerCase();
  // On by default (core/src/settings.rs); only opting out is a job option
  if (video && !f.resumable) o.ResumableEncoding = false;
  if (f.original === "delete") o.DeleteSource = true;
  if (f.original === "replace") o.ReplaceSource = true;
  if (f.dropLossless) o.DropLossless = true;
  if (f.keepAudioTitles) o.KeepAudioTitles = true;
  if (video && f.vmaf) o.Vmaf = true;
  if (video && f.testClip) {
    o.Frames = 720;
    o.Start = -1;
  }
  if (f.advanced.trim()) {
    let extra: unknown;
    try {
      extra = JSON.parse(f.advanced);
    } catch {
      throw new Error("Advanced settings must be a JSON object");
    }
    if (typeof extra !== "object" || extra === null || Array.isArray(extra)) {
      throw new Error("Advanced settings must be a JSON object");
    }
    Object.assign(o, extra);
  }
  return o;
}
