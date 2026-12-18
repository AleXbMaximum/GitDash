// A textarea that is one line tall until there is a reason to be taller.
//
// Both composers in the detail popup open on a single line and grow with what is typed, up
// to a ceiling, after which they scroll. A box that reserves four lines before anything is
// written spends that space on nothing — and in the dock, where the whole region is a couple
// of hundred pixels, that is most of what there is.
//
// Measured rather than assumed: the line height and padding come from the computed style, so
// the two boxes can carry different fonts (the commit box is monospace, the agent's is not)
// without either of them having its own copy of the arithmetic.

import { useLayoutEffect, type RefObject } from "react";

export function useAutoGrow(
  ref: RefObject<HTMLTextAreaElement | null>,
  value: string,
  maxRows = 4,
): void {
  // Layout, not effect: the height is set before the browser paints, so a growing box does
  // not show one frame at the old size.
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;

    // scrollHeight only shrinks back if the element is first allowed to.
    el.style.height = "auto";

    const style = getComputedStyle(el);
    const line = parseFloat(style.lineHeight) || parseFloat(style.fontSize) * 1.4;
    const padding = parseFloat(style.paddingTop) + parseFloat(style.paddingBottom);
    const border = parseFloat(style.borderTopWidth) + parseFloat(style.borderBottomWidth);
    const ceiling = line * maxRows + padding + border;

    el.style.height = `${Math.min(el.scrollHeight, ceiling)}px`;
    // A scrollbar only once there is something to scroll; below the ceiling it would sit
    // there greyed out, making a one-line box look like a broken one.
    el.style.overflowY = el.scrollHeight > ceiling ? "auto" : "hidden";
  }, [ref, value, maxRows]);
}
