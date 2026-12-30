import { describe, expect, it } from "vitest";
import { buildOptions, DEFAULT_SVT_PARAMS, formFromOptions, LIVE_SVT_PARAMS, withoutGrain } from "./options";

describe("editing a job's options", () => {
  it("the form built from options gives the same options back", () => {
    const cases: Record<string, unknown>[] = [
      { Content: "anime-topaz" },
      { Content: "anime", Crf: 18, Preset: 4, Noise: 0, NativeHeight: 0 },
      { Content: "cg", TopazFilter: "model=prob-4:scale=0", DefaultAudioLanguage: "jpn", DefaultSubtitleLanguage: "eng" },
      { Content: "anime-av1", SvtParams: withoutGrain(DEFAULT_SVT_PARAMS), ResumableEncoding: false, ReplaceSource: true },
      { Content: "live", SvtParams: withoutGrain(LIVE_SVT_PARAMS), DeleteSource: true, Vmaf: true },
      { Content: "anime-topaz", Frames: 720, Start: -1 },
      { Content: "anime-topaz", TopazModel: "iris", Height: 1080 },
      { Content: "cg", TopazModel: "iris", TopazFilter: "model=iris-3:scale=0" },
      { Content: "anime-topaz", TopazModel: "proteus" },
      { Content: "cg", TopazModel: "proteus" },
      { Content: "live", TracksOnly: true, ReplaceSource: true, DefaultSubtitleLanguage: "eng" },
      { Content: "live", TracksOnly: true, DropLossless: true },
      { Content: "anime-topaz", TracksOnly: true, RebuildDdPlus: true },
      // No field for these: they travel through Advanced
      { Content: "anime", Temporal: true, SvtParams: "film-grain=8", Noise: 2, Frames: 240 },
    ];
    for (const options of cases) {
      expect(buildOptions(formFromOptions(options, "anime-topaz")), JSON.stringify(options)).toEqual(options);
    }
  });

  it("fills the fields the Add sheet has", () => {
    const f = formFromOptions({ Content: "anime", Crf: 18, Noise: 3, ReplaceSource: true, Temporal: true }, "cg");
    expect(f).toMatchObject({ profile: "anime", crf: "18", denoise: "strong", original: "replace", advanced: '{"Temporal":true}' });
    // Without a Content option a settings file decides the profile: the fallback is shown
    expect(formFromOptions({}, "cg").profile).toBe("cg");
    expect(buildOptions(formFromOptions({ Content: "nonsense" }, "cg"))).toEqual({ Content: "nonsense" });
  });

  it("tracks only leaves out the video settings", () => {
    const f = { ...formFromOptions({ Content: "anime-av1", Crf: 20, Vmaf: true }, "cg"), tracksOnly: true, testClip: true, filmGrain: false };
    expect(buildOptions(f)).toEqual({ Content: "anime-av1", TracksOnly: true });
    // Rebuilding DD+ goes with Tracks only
    expect(buildOptions({ ...f, rebuildDdPlus: true })).toEqual({ Content: "anime-av1", TracksOnly: true, RebuildDdPlus: true });
    expect(buildOptions({ ...f, tracksOnly: false, rebuildDdPlus: true })).not.toHaveProperty("RebuildDdPlus");
  });

  it("leaves a ripped title's own settings to the engine", () => {
    const rip = { Content: "anime-topaz", OutputDir: "D:\\\\h2tj\\\\Show\\\\Season 1", DeleteSource: true, SourceIsRip: true, Crf: 15 };
    const f = formFromOptions(rip, "anime-topaz");
    expect(f).toMatchObject({ original: "keep", advanced: "", crf: "15" });
    expect(buildOptions(f)).toEqual({ Content: "anime-topaz", Crf: 15 });
  });

  it("round-trips the SD anime choices: model, blend, output size, audio titles", () => {
    const sd = { Content: "anime", Model: "esrgan", Blend: 0.3, Height: 1080, KeepAudioTitles: true };
    const f = formFromOptions(sd, "anime-topaz");
    expect(f).toMatchObject({ model: "esrgan-blend", height: "1080", keepAudioTitles: true, advanced: "" });
    expect(buildOptions(f)).toEqual(sd);
    // Plain ESRGAN, and Real-CUGAN's denoise only goes with Real-CUGAN
    expect(buildOptions({ ...f, model: "esrgan" })).toEqual({ Content: "anime", Model: "esrgan", Height: 1080, KeepAudioTitles: true });
    expect(buildOptions({ ...f, model: "esrgan", denoise: "strong" })).not.toHaveProperty("Noise");
    // An unusual blend stays in Advanced
    expect(formFromOptions({ Content: "anime", Model: "esrgan", Blend: 0.5 }, "anime")).toMatchObject({ model: "esrgan", advanced: '{"Blend":0.5}' });
    // Auto output size is the default and sets nothing; 4K can be chosen for any source
    expect(formFromOptions({ Content: "anime" }, "anime").height).toBe("auto");
    expect(buildOptions({ ...f, height: "auto" })).not.toHaveProperty("Height");
    expect(buildOptions(formFromOptions({ Content: "anime", Height: 2160 }, "anime"))).toEqual({ Content: "anime", Height: 2160 });
    // The engine's per-show pick is dropped when a job is edited, so the show is looked at again
    expect(buildOptions(formFromOptions({ Content: "anime-topaz", Picked: "iris", PickNote: "low bitrate" }, "anime"))).toEqual({ Content: "anime-topaz" });
    // Topaz always means Proteus here; another model only through Advanced
    expect(formFromOptions({ Content: "anime-topaz", TopazModel: "iris" }, "anime").advanced).toBe('{"TopazModel":"iris"}');
    // No output size for encode-only profiles
    expect(buildOptions({ ...formFromOptions({ Content: "anime-av1" }, "anime"), height: "1080" })).not.toHaveProperty("Height");
  });
});
