/**
 * @vitest-environment happy-dom
 */

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";
import { HoverCard, hoverCardPosition } from "@/shared/ui/hover-card/HoverCard";

(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean })
  .IS_REACT_ACT_ENVIRONMENT = true;

const roots: Root[] = [];

function mount(node: React.ReactNode): HTMLElement {
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  roots.push(root);
  act(() => {
    root.render(node);
  });
  return host;
}

afterEach(() => {
  while (roots.length > 0) {
    const root = roots.pop();
    if (root) {
      act(() => {
        root.unmount();
      });
    }
  }
  document.body.replaceChildren();
});

describe("HoverCard", () => {
  it("renders one accessible button and leaves deferred content unmounted", () => {
    const html = renderToStaticMarkup(
      <HoverCard label="Changed files" className="summary-trigger" content={<div>Large list</div>}>
        <span>A3 M2</span>
      </HoverCard>,
    );

    expect(html).toContain('type="button"');
    expect(html).toContain('class="hover-card-trigger summary-trigger"');
    expect(html).toContain('aria-label="Changed files"');
    expect(html).toContain('aria-expanded="false"');
    expect(html).not.toContain("Large list");
    expect(html).not.toContain("title=");
  });

  it("places below when possible and flips above near the lower edge", () => {
    expect(
      hoverCardPosition(
        { top: 20, bottom: 40, left: 30 },
        { width: 120, height: 80 },
        { width: 500, height: 300 },
      ),
    ).toEqual({ top: 46, left: 30 });
    expect(
      hoverCardPosition(
        { top: 250, bottom: 270, left: 30 },
        { width: 120, height: 80 },
        { width: 500, height: 300 },
      ),
    ).toEqual({ top: 164, left: 30 });
  });

  it("clamps an oversized edge position back inside the viewport", () => {
    expect(
      hoverCardPosition(
        { top: 2, bottom: 22, left: 490 },
        { width: 180, height: 280 },
        { width: 500, height: 300 },
      ),
    ).toEqual({ top: 14, left: 314 });
  });

  it("owns Escape while open, closes, and restores focus to its trigger", () => {
    const host = mount(
      <HoverCard label="Changed files" content={<button type="button">Inspect file</button>}>
        A3 M2
      </HoverCard>,
    );
    const trigger = host.querySelector<HTMLButtonElement>(".hover-card-trigger");
    if (!trigger) throw new Error("Hover card trigger was not rendered");
    act(() => {
      trigger.click();
    });
    expect(host.querySelector('.hover-card-panel[role="dialog"]')).not.toBeNull();

    const fellThrough = vi.fn();
    document.addEventListener("keydown", fellThrough);
    act(() => {
      document.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }),
      );
    });

    expect(host.querySelector(".hover-card-panel")).toBeNull();
    expect(document.activeElement).toBe(trigger);
    expect(fellThrough).not.toHaveBeenCalled();
    document.removeEventListener("keydown", fellThrough);
  });
});
