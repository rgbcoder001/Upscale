import { convertFileSrc, isTauri } from "@tauri-apps/api/core";
import { useEffect, useMemo, useRef, useState } from "react";

const SLOWER = 4;

/** Plays the shown one of several clips of the same moment. Switching keeps the frame. */
export function ClipPlayer({ clips, shown, fps, label }: { clips: string[][]; shown: number; fps: number; label: string }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [frame, setFrame] = useState(0);
  const [playing, setPlaying] = useState(true);
  const [slow, setSlow] = useState(false);
  const count = Math.min(...clips.map((c) => c.length));

  // All are loaded at once, so nothing has to be read while it plays
  const images = useMemo(
    () =>
      clips.map((files) =>
        files.map((file) => {
          const img = new Image();
          img.src = isTauri() ? convertFileSrc(file) : file;
          return img;
        }),
      ),
    [clips],
  );

  useEffect(() => {
    if (!playing || count < 2) return;
    const timer = setInterval(() => setFrame((f) => (f + 1) % count), 1000 / (slow ? fps / SLOWER : fps));
    return () => clearInterval(timer);
  }, [playing, slow, fps, count]);

  useEffect(() => {
    const img = images[shown]?.[frame];
    if (!img) return;
    const draw = () => {
      const c = canvas.current;
      if (!c || !img.naturalWidth) return;
      if (c.width !== img.naturalWidth || c.height !== img.naturalHeight) {
        c.width = img.naturalWidth;
        c.height = img.naturalHeight;
      }
      c.getContext("2d")?.drawImage(img, 0, 0);
    };
    if (img.complete) draw();
    img.addEventListener("load", draw);
    return () => img.removeEventListener("load", draw);
  }, [images, shown, frame]);

  const button = "rounded border border-neutral-300 px-2 py-1 text-sm hover:bg-neutral-100 dark:border-neutral-600 dark:hover:bg-neutral-800";
  return (
    <>
      <div className="flex items-center gap-3 text-sm">
        <button type="button" className={button} onClick={() => setPlaying(!playing)}>
          {playing ? "Pause" : "Play"}
        </button>
        <label className="flex items-center gap-1.5">
          <input type="checkbox" checked={slow} onChange={(e) => setSlow(e.target.checked)} />
          Slow motion
        </label>
        <input
          type="range"
          className="w-64"
          aria-label="Frame"
          min={0}
          max={count - 1}
          value={Math.min(frame, count - 1)}
          onChange={(e) => {
            setPlaying(false);
            setFrame(Number(e.target.value));
          }}
        />
        <span className="tabular-nums text-neutral-500">
          {Math.min(frame, count - 1) + 1} of {count}
        </span>
      </div>
      <div className="min-h-0 flex-1 overflow-auto rounded bg-black">
        <canvas ref={canvas} role="img" aria-label={label} className="mx-auto max-w-none" />
      </div>
    </>
  );
}
