import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ProfileId } from "./api";
import { PROFILE_LABELS } from "./api";
import { ADD_HELP, PROFILE_HELP, PROFILE_SUMMARY, RIP_HELP, SETTINGS_HELP } from "./help";
import { InfoMark, Tip } from "./Tip";

describe("Tip", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  const sample = () =>
    render(
      <Tip text="Encodes in pieces that survive a restart.">
        <label>
          <input type="checkbox" />
          Resumable encoding
          <InfoMark />
        </label>
      </Tip>,
    );

  it("shows after the pointer rests on the option, and hides when it leaves", () => {
    sample();
    const option = screen.getByRole("checkbox").closest("div")!;
    fireEvent.mouseEnter(option);
    expect(screen.queryByRole("tooltip")).toBeNull();
    act(() => vi.advanceTimersByTime(400));
    expect(screen.getByRole("tooltip")).toHaveTextContent("Encodes in pieces that survive a restart.");
    // While it shows, the control points at it
    expect(screen.getByRole("checkbox")).toHaveAccessibleDescription("Encodes in pieces that survive a restart.");
    fireEvent.mouseLeave(option);
    expect(screen.queryByRole("tooltip")).toBeNull();
  });

  it("shows on keyboard focus and closes with Escape", () => {
    sample();
    act(() => screen.getByRole("checkbox").focus());
    expect(screen.getByRole("tooltip")).toBeInTheDocument();
    fireEvent.keyDown(screen.getByRole("checkbox"), { key: "Escape" });
    expect(screen.queryByRole("tooltip")).toBeNull();
  });

  it("doesn't change the option's name", () => {
    sample();
    act(() => {
      fireEvent.mouseEnter(screen.getByRole("checkbox").closest("div")!);
      vi.advanceTimersByTime(400);
    });
    // The ⓘ marker and the tooltip text stay out of the label
    expect(screen.getByRole("checkbox", { name: "Resumable encoding" })).toBeInTheDocument();
  });
});

describe("help text", () => {
  it("has a summary and a tooltip for every profile", () => {
    for (const p of Object.keys(PROFILE_LABELS) as ProfileId[]) {
      expect(PROFILE_SUMMARY[p].length).toBeGreaterThan(20);
      expect(PROFILE_HELP[p]).toContain(PROFILE_SUMMARY[p]);
    }
    // The 4K and HDR rule is part of every anime and CG profile's explanation
    for (const p of ["anime-topaz", "anime", "anime-av1", "cg"] as ProfileId[]) {
      expect(PROFILE_HELP[p]).toMatch(/HDR sources at any size, are never upscaled/);
    }
    expect(PROFILE_LABELS.anime).toBe("Anime (Real-CUGAN)");
  });

  it("keeps every explanation short enough to read at a glance", () => {
    for (const text of [...Object.values(ADD_HELP), ...Object.values(RIP_HELP), ...Object.values(SETTINGS_HELP)]) {
      expect(text.split(/\s+/).length).toBeLessThanOrEqual(60);
    }
  });
});
