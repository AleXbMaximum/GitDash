/**
 * @vitest-environment happy-dom
 */

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import { DiffView } from "@/features/working-tree/ui/DiffView";
import { paneWords } from "@/test-support/diffWords";

(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean })
  .IS_REACT_ACT_ENVIRONMENT = true;

const roots: Root[] = [];

afterEach(() => {
  while (roots.length > 0) {
    const root = roots.pop();
    if (root) act(() => root.unmount());
  }
  document.body.replaceChildren();
});

function mount(node: React.ReactNode): HTMLElement {
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  roots.push(root);
  act(() => root.render(node));
  return host;
}

describe("the diff pane", () => {
  it("says it is reading while there is nothing to show yet", () => {
    const host = mount(
      <DiffView
        entries={null}
        words={paneWords}
        churn=""
        isLoading
        target={null}
        focusStamp={0}
      />,
    );
    expect(host.textContent).toContain("Reading the diff…");
  });

  it("says what failed and offers to read again", () => {
    const onRetry = vi.fn();
    const host = mount(
      <DiffView
        entries={null}
        words={paneWords}
        churn=""
        isLoading={false}
        error="git diff failed"
        onRetry={onRetry}
        target={null}
        focusStamp={0}
      />,
    );
    expect(host.textContent).toContain("Couldn't read the diff");
    expect(host.textContent).toContain("git diff failed");

    const retry = [...host.querySelectorAll("button")].find((b) => b.textContent === "Retry");
    act(() => retry?.click());
    expect(onRetry).toHaveBeenCalledOnce();
  });
});
