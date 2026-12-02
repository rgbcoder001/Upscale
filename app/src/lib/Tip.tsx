import { type ReactNode, useEffect, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";

/** How long the pointer rests on an option before its tooltip shows. */
const HOVER_DELAY_MS = 350;
const WIDTH = 320;
const GAP = 6;

interface Place {
  left: number;
  top: number;
  above: boolean;
}

/**
 * An explanation that shows when the pointer rests on `children` or keyboard focus moves into
 * them. It's drawn in a portal on top of the page, so a scrolling sheet can't clip it and it
 * never becomes part of a label's or button's accessible name; while it shows, the focused
 * control points at it with `aria-describedby`.
 */
export function Tip({
  text,
  children,
  className = "block",
  as: Tag = "div",
}: {
  text: string;
  children: ReactNode;
  className?: string;
  as?: "div" | "span";
}) {
  const ref = useRef<HTMLElement>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  /** A click is under way: the focus it brings doesn't need the tooltip. */
  const pressing = useRef(false);
  const [place, setPlace] = useState<Place | null>(null);
  const id = useId();

  const show = () => {
    const el = ref.current;
    if (!el) return;
    const r = el.getBoundingClientRect();
    const left = Math.max(8, Math.min(r.left, window.innerWidth - WIDTH - 8));
    // Below the option, unless that would run off the bottom of the window
    const above = r.bottom + 140 > window.innerHeight && r.top > 140;
    setPlace({ left, top: above ? r.top - GAP : r.bottom + GAP, above });
  };
  const hide = () => {
    if (timer.current) clearTimeout(timer.current);
    timer.current = null;
    setPlace(null);
  };
  const later = () => {
    if (timer.current) clearTimeout(timer.current);
    timer.current = setTimeout(show, HOVER_DELAY_MS);
  };

  // The control inside points at the tooltip while it shows
  useEffect(() => {
    const control = ref.current?.querySelector<HTMLElement>("input, select, textarea, button");
    if (!control || !place) return;
    control.setAttribute("aria-describedby", id);
    return () => control.removeAttribute("aria-describedby");
  }, [place, id]);
  useEffect(() => () => hide(), []);
  // Scrolling the sheet would leave it floating away from its option
  useEffect(() => {
    if (!place) return;
    const off = () => hide();
    window.addEventListener("scroll", off, true);
    window.addEventListener("resize", off);
    return () => {
      window.removeEventListener("scroll", off, true);
      window.removeEventListener("resize", off);
    };
  }, [place]);

  return (
    <Tag
      ref={ref as never}
      className={className}
      onMouseEnter={later}
      onMouseLeave={() => {
        // A press dragged off the option never gets its mouseup here
        pressing.current = false;
        hide();
      }}
      onFocus={() => {
        // Keyboard focus shows it at once; a click that focuses a control doesn't need it
        if (!pressing.current) show();
      }}
      onBlur={hide}
      onKeyDown={(e) => e.key === "Escape" && place && hide()}
      onMouseDown={() => {
        pressing.current = true;
        hide();
      }}
      onMouseUp={() => {
        pressing.current = false;
      }}
    >
      {children}
      {place &&
        createPortal(
          <div
            id={id}
            role="tooltip"
            style={{ left: place.left, top: place.top, width: WIDTH, transform: place.above ? "translateY(-100%)" : undefined }}
            className="pointer-events-none fixed z-50 rounded-md bg-neutral-900 px-2.5 py-1.5 text-xs leading-snug text-neutral-50 shadow-lg dark:bg-neutral-100 dark:text-neutral-900"
          >
            {text}
          </div>,
          document.body,
        )}
    </Tag>
  );
}

/** A small marker after an option's name: there's an explanation to read on hover. */
export function InfoMark() {
  return (
    <span aria-hidden="true" className="ml-1 cursor-help text-[0.7rem] text-neutral-400">
      ⓘ
    </span>
  );
}
