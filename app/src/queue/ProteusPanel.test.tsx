import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { api } from "../lib/api";
import { AddSheet } from "./AddSheet";
import { DEFAULT_FILTER } from "./proteus";

const path = "/tv/Harbor Street/Season 1/Harbor Street - S01E03.mkv";
const soft = DEFAULT_FILTER.replace("noise=0.75", "noise=0.1");
const open = (more = {}) =>
  render(<AddSheet paths={[path]} defaults={{ profile: "anime-topaz", original: "keep", ...more }} />);
const added = async () => {
  const add = vi.spyOn(api, "add").mockResolvedValue(1);
  fireEvent.click(screen.getByRole("button", { name: "Add" }));
  await waitFor(() => expect(add).toHaveBeenCalled());
  return add.mock.calls[0][1];
};

afterEach(() => vi.restoreAllMocks());

describe("Proteus in the Add sheet", () => {
  it("adds nothing when nothing was changed", async () => {
    open();
    expect(await added()).toEqual({ Content: "anime-topaz" });
  });

  it("uses the show's preset and this computer's AV1 preset", async () => {
    open({ preset: 4, proteusPresets: [{ name: "Harbor Street", filter: soft }] });
    screen.getByText("Harbor Street", { selector: "span" });
    expect(await added()).toEqual({ Content: "anime-topaz", TopazFilter: soft, Preset: 4 });
  });

  it("turns a slider into the filter and saves it under the show's name", async () => {
    open();
    fireEvent.click(screen.getByRole("button", { name: /Options/ }));
    fireEvent.change(screen.getByRole("slider", { name: /Reduce noise/ }), { target: { value: "10" } });
    vi.spyOn(api, "settings").mockResolvedValue({ outputDir: "/o", toolsDir: "/t", lastProfile: "cg" });
    const save = vi.spyOn(api, "setSettings").mockResolvedValue(undefined);
    fireEvent.click(screen.getByRole("button", { name: "Save preset" }));
    await waitFor(() => expect(save).toHaveBeenCalled());
    expect(save.mock.calls[0][0].proteusPresets).toEqual([{ name: "Harbor Street", filter: soft }]);
    expect((await added()).TopazFilter).toBe(soft);
  });

  it("compares settings on a frame and uses the one picked", async () => {
    const compare = vi.spyOn(api, "proteusCompare").mockResolvedValue({ fps: 24, pictures: [["/p/0.png"], ["/p/1.png"], ["/p/2.png"]] });
    open();
    fireEvent.click(screen.getByRole("button", { name: /Options/ }));
    fireEvent.click(screen.getByRole("button", { name: "Compare settings ..." }));
    fireEvent.click(screen.getByRole("button", { name: "Make pictures" }));
    fireEvent.click(await screen.findByRole("tab", { name: "Gentler" }));
    expect(compare.mock.calls[0].slice(0, 2)).toEqual([path, { Content: "anime-topaz" }]);
    expect(compare.mock.calls[0][2][0]).toBe(DEFAULT_FILTER);
    fireEvent.click(screen.getByRole("button", { name: /Use "Gentler"/ }));
    expect((await added()).TopazFilter).toContain("noise=0.38:details=0.38");
  });

  it("compares movement in a part of the picture", async () => {
    const clip = (n: number) => [`/p/${n}-000.jpg`, `/p/${n}-001.jpg`, `/p/${n}-002.jpg`];
    const compare = vi.spyOn(api, "proteusCompare").mockResolvedValue({ fps: 24, pictures: [clip(0), clip(1), clip(2)] });
    open();
    fireEvent.click(screen.getByRole("button", { name: /Options/ }));
    fireEvent.click(screen.getByRole("button", { name: "Compare settings ..." }));
    fireEvent.change(screen.getByLabelText("Show"), { target: { value: "2" } });
    fireEvent.click(screen.getByRole("button", { name: "Make pictures" }));
    await screen.findByRole("img", { name: "These settings" });
    expect(compare.mock.calls[0][4]).toEqual({ kind: "clip", x: 1, y: 0 });
    fireEvent.change(screen.getByLabelText("Frame"), { target: { value: "2" } });
    screen.getByText("3 of 3");
    screen.getByRole("button", { name: "Play" });
    fireEvent.click(screen.getByRole("tab", { name: "Gentler" }));
    screen.getByText("3 of 3");
  });
});
