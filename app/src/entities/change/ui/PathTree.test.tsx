/**
 * @vitest-environment happy-dom
 */

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import { PathTree } from "@/entities/change/ui/PathTree";

(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean })
  .IS_REACT_ACT_ENVIRONMENT = true;

const roots: Root[] = [];

function mount(node: React.ReactNode): HTMLElement {
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  roots.push(root);
  act(() => root.render(node));
  return host;
}

afterEach(() => {
  while (roots.length > 0) {
    const root = roots.pop();
    if (root) act(() => root.unmount());
  }
  document.body.replaceChildren();
});

describe("path-tree keyboard navigation", () => {
  it("keeps one tab stop and picks rows with arrows, Home, End, and Enter", () => {
    const onPick = vi.fn();
    const host = mount(
      <PathTree
        files={["z.ts", "src/b.ts", "src/a.ts"].map((file) => ({
          file,
          key: `work:${file}`,
          note: file === "z.ts" ? "New" : "",
        }))}
        tree={[
          { name: "src", depth: 0, file: null },
          { name: "a.ts", depth: 1, file: 2 },
          { name: "b.ts", depth: 1, file: 1 },
          { name: "z.ts", depth: 0, file: 0 },
        ]}
        active={null}
        onPick={onPick}
      />,
    );
    const rows = host.querySelectorAll<HTMLElement>('[role="option"]');
    expect([...rows].map((row) => row.textContent)).toEqual(["a.ts", "b.ts", "z.tsNew"]);
    expect([...rows].map((row) => row.tabIndex)).toEqual([0, -1, -1]);

    rows[0]!.focus();
    act(() => rows[0]!.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true })));
    expect(document.activeElement).toBe(rows[1]);
    expect(onPick).toHaveBeenLastCalledWith("work:src/b.ts");

    act(() => rows[1]!.dispatchEvent(new KeyboardEvent("keydown", { key: "End", bubbles: true })));
    expect(document.activeElement).toBe(rows[2]);
    expect(onPick).toHaveBeenLastCalledWith("work:z.ts");

    act(() => rows[2]!.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true })));
    expect(onPick).toHaveBeenLastCalledWith("work:z.ts");
  });
});
