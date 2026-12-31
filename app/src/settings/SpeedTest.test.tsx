import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { type AppSettings, api, type SpeedReport } from "../lib/api";
import { suggestion, verdict } from "./speed";
import { SpeedTest } from "./SpeedTest";
import { TopazSetup } from "./TopazSetup";

const settings: AppSettings = { outputDir: "/o", toolsDir: "/t", lastProfile: "anime-topaz" };
const slowCard: SpeedReport = {
  proteus: 4,
  proteusTwo: 3.9,
  av1: [{ preset: 5, fps: 9.3 }, { preset: 4, fps: 9 }],
  both: [{ preset: 5, fps: 4 }, { preset: 4, fps: 4 }],
  suggested: 4,
  atOnce: 1,
  generated: true,
};

afterEach(() => vi.restoreAllMocks());

describe("speed test", () => {
  it("explains what holds the computer back", () => {
    expect(verdict(slowCard)).toBe("The graphics card sets the pace here, so the better preset 4 costs next to nothing.");
    expect(verdict({ ...slowCard, proteus: 25, suggested: 8 })).toMatch(/^The processor sets the pace here: preset 8/);
    expect(verdict({ ...slowCard, suggested: 5 })).toMatch(/Preset 5 suits this computer/);
    expect(verdict({ ...slowCard, proteus: null, suggested: null })).toMatch(/only AV1 was timed/);
  });

  it("shows the result and takes its suggestion", async () => {
    vi.spyOn(api, "speedTest").mockResolvedValue(slowCard);
    const onChange = vi.fn();
    render(<SpeedTest settings={settings} onChange={onChange} />);
    fireEvent.click(screen.getByRole("button", { name: "Run speed test" }));
    await waitFor(() => expect(screen.getByTestId("speed-report")).toHaveTextContent("Proteus alone4.0 fps"));
    fireEvent.click(screen.getByRole("button", { name: /Use preset 4/ }));
    expect(onChange).toHaveBeenCalledWith({ ...settings, defaultPreset: 4 });
  });

  it("suggests two at once only where the test found it faster", () => {
    const fast = { ...slowCard, suggested: 5, atOnce: 2 };
    expect(suggestion(fast, settings)).toEqual({ label: "Use 2 Proteus at once", change: { proteusAtOnce: 2 } });
    expect(suggestion({ ...fast, suggested: 4 }, settings)?.label).toBe("Use preset 4 and 2 Proteus at once");
    expect(suggestion(fast, { ...settings, proteusAtOnce: 2 })).toBeNull();
    expect(suggestion(slowCard, { ...settings, defaultPreset: 4, proteusAtOnce: 2 })?.change).toEqual({ proteusAtOnce: 1 });
  });

  it("says why it couldn't run", async () => {
    vi.spyOn(api, "speedTest").mockRejectedValue("The queue is running.");
    render(<SpeedTest settings={settings} onChange={() => {}} />);
    fireEvent.click(screen.getByRole("button", { name: "Run speed test" }));
    await screen.findByText("The queue is running.");
  });
});

describe("Topaz setup", () => {
  it("asks before it downloads", async () => {
    const setup = vi.spyOn(api, "topazSetup").mockResolvedValue(undefined);
    const onDone = vi.fn();
    render(<TopazSetup status={{ name: "Topaz Video AI", ok: false, note: "" }} onDone={onDone} />);
    fireEvent.click(screen.getByRole("button", { name: "Set up Topaz" }));
    expect(setup).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Download and install" }));
    await waitFor(() => expect(onDone).toHaveBeenCalled());
    expect(setup).toHaveBeenCalledWith(false);
  });

  it("only opens Topaz once it's installed", async () => {
    const setup = vi.spyOn(api, "topazSetup").mockRejectedValue("not signed in yet");
    render(<TopazSetup status={{ name: "Topaz Video AI", ok: true, version: "7.1.5", note: "" }} onDone={() => {}} />);
    fireEvent.click(screen.getByRole("button", { name: "Open Topaz to sign in" }));
    await screen.findByText("not signed in yet");
    expect(setup).toHaveBeenCalledWith(true);
  });
});
