import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { api } from "../lib/api";
import { SETTINGS_HELP } from "../lib/help";
import { SettingsView } from "./SettingsView";

describe("SettingsView", () => {
  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("explains each option when the pointer rests on it", async () => {
    vi.spyOn(api, "settings").mockResolvedValue({
      outputDir: "D:\\Encodes",
      toolsDir: "D:\\Tools",
      lastProfile: "anime-topaz",
      libraryFolders: [{ path: "D:\\Media\\Anime Shows", kind: "shows", name: "Anime Shows" }],
    });
    render(<SettingsView />);
    await screen.findByLabelText("Output folder");
    vi.useFakeTimers();
    const hover = (el: HTMLElement) => {
      const option = el.closest("div, span")!;
      act(() => {
        fireEvent.mouseEnter(option);
        vi.advanceTimersByTime(400);
      });
      const tip = screen.getByRole("tooltip").textContent;
      fireEvent.mouseLeave(option);
      return tip;
    };
    expect(hover(screen.getByLabelText("Output folder"))).toBe(SETTINGS_HELP.outputDir);
    expect(hover(screen.getByLabelText(/Chunks at once/))).toBe(SETTINGS_HELP.parallelChunks);
    expect(hover(screen.getByLabelText(/Clean SD upscaler/))).toBe(SETTINGS_HELP.cleanSdUpscaler);
    expect(hover(screen.getByLabelText("Kind of D:\\Media\\Anime Shows"))).toBe(SETTINGS_HELP.libraryKind);
    expect(hover(screen.getByRole("button", { name: "Update tools" }))).toBe(SETTINGS_HELP.updateTools);
  });
});
