import type { SpeedReport } from "../lib/api";

/** The AV1 preset without a choice (core/src/settings.rs). */
export const USUAL = 5;

/** What the numbers mean, in a sentence. */
export function verdict(r: SpeedReport): string {
  const av1 = r.av1.find((a) => a.preset === USUAL)?.fps ?? 0;
  if (r.proteus == null) return "Topaz isn't set up, so only AV1 was timed.";
  if (r.suggested == null) return "";
  const slow = r.proteus < av1 ? "The graphics card sets the pace here" : "The processor sets the pace here";
  if (r.suggested < USUAL) return `${slow}, so the better preset ${r.suggested} costs next to nothing.`;
  if (r.suggested > USUAL) return `${slow}: preset ${r.suggested} is clearly faster, for slightly bigger files.`;
  return `${slow}. Preset ${USUAL} suits this computer.`;
}
