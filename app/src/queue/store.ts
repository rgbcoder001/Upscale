import { create } from "zustand";
import { emptySnapshot, type Disc, type EngineEvent, type QueueSnapshot } from "../lib/api";
import { type ClickMode, clickSelection, pruneSelection } from "./selection";

/** Jobs whose options are being edited (the Add sheet, started from their options). */
export interface EditTarget {
  ids: string[];
  options: Record<string, unknown>;
  /** What the sheet says is being edited: a file name, or "3 files". */
  label: string;
}

export type View = "queue" | "settings";

const FOLDED_KEY = "upscale.foldedGroups";

/** Folded season groups, remembered between sessions (best effort: storage can be off). */
function loadFolded(): string[] {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(FOLDED_KEY) ?? "[]");
    return Array.isArray(v) ? v.filter((k): k is string => typeof k === "string") : [];
  } catch {
    return [];
  }
}

function saveFolded(keys: string[]) {
  try {
    localStorage.setItem(FOLDED_KEY, JSON.stringify(keys));
  } catch {
    // Not remembered; the groups still fold for this session
  }
}

interface QueueStore {
  snapshot: QueueSnapshot;
  selectedId: string | null;
  /** Every selected row (Ctrl/Shift-click); the actions on several jobs use these. */
  checked: string[];
  /** Jobs waiting for the Edit options sheet. */
  pendingEdit: EditTarget | null;
  view: View;
  /** Paths waiting for the Add sheet. */
  pendingAdd: string[] | null;
  /** A disc waiting for the Rip sheet. */
  pendingDisc: Disc | null;
  /** The disc in the drive (the queue's Rip disc button reopens its sheet). */
  currentDisc: Disc | null;
  apply: (e: EngineEvent) => void;
  setSnapshot: (s: QueueSnapshot) => void;
  select: (id: string | null) => void;
  /** A click on a queue row: plain, Ctrl/Cmd (toggle) or Shift (range). */
  clickRow: (id: string, mode: ClickMode) => void;
  setPendingEdit: (edit: EditTarget | null) => void;
  setView: (v: View) => void;
  setPendingAdd: (paths: string[] | null) => void;
  setPendingDisc: (disc: Disc | null) => void;
  /** A row to scroll into view once the queue next changes (after a move). */
  reveal: string | null;
  setReveal: (id: string | null) => void;
  /** Selects every row (Ctrl/Cmd-A). */
  selectAll: () => void;
  /** Selects these rows (a group's episodes), the first one's panel open. */
  selectMany: (ids: string[]) => void;
  /** Season groups that are folded (their `series.key`). */
  folded: string[];
  setFolded: (key: string, folded: boolean) => void;
}

export const useQueue = create<QueueStore>((set) => ({
  snapshot: emptySnapshot,
  selectedId: null,
  checked: [],
  pendingEdit: null,
  view: "queue",
  pendingAdd: null,
  pendingDisc: null,
  currentDisc: null,
  reveal: null,
  folded: loadFolded(),
  apply: (e) =>
    set((s) => {
      switch (e.type) {
        case "queue": {
          // Rows that left the queue leave the selection
          const kept = pruneSelection(
            e.snapshot.jobs.map((j) => j.id),
            { primary: s.selectedId, checked: s.checked },
          );
          return { snapshot: e.snapshot, selectedId: kept.primary, checked: kept.checked };
        }
        case "status":
          return { snapshot: { ...s.snapshot, status: e.status } };
        case "job":
          return {
            snapshot: { ...s.snapshot, jobs: s.snapshot.jobs.map((j) => (j.id === e.job.id ? e.job : j)) },
          };
        case "disc":
          // A new disc opens the Rip sheet
          return { currentDisc: e.disc, pendingDisc: e.disc };
        case "discRemoved":
          return { currentDisc: null, pendingDisc: s.pendingDisc === s.currentDisc ? null : s.pendingDisc };
        default:
          return {};
      }
    }),
  setSnapshot: (snapshot) => set({ snapshot }),
  select: (selectedId) => set({ selectedId, checked: selectedId ? [selectedId] : [] }),
  clickRow: (id, mode) =>
    set((s) => {
      const next = clickSelection(
        s.snapshot.jobs.map((j) => j.id),
        { primary: s.selectedId, checked: s.checked },
        id,
        mode,
      );
      return { selectedId: next.primary, checked: next.checked };
    }),
  setPendingEdit: (pendingEdit) => set({ pendingEdit }),
  setView: (view) => set({ view }),
  setPendingAdd: (pendingAdd) => set({ pendingAdd }),
  setPendingDisc: (pendingDisc) => set({ pendingDisc }),
  setReveal: (reveal) => set({ reveal }),
  selectAll: () =>
    set((s) => {
      const ids = s.snapshot.jobs.map((j) => j.id);
      if (ids.length === 0) return {};
      return { checked: ids, selectedId: s.selectedId && ids.includes(s.selectedId) ? s.selectedId : ids[0] };
    }),
  selectMany: (ids) => set(ids.length === 0 ? {} : { checked: ids, selectedId: ids[0] }),
  setFolded: (key, folded) =>
    set((s) => {
      const next = folded ? (s.folded.includes(key) ? s.folded : [...s.folded, key]) : s.folded.filter((k) => k !== key);
      saveFolded(next);
      return { folded: next };
    }),
}));
