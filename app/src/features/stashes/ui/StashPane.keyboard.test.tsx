/**
 * @vitest-environment happy-dom
 */

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { DetailsAct, Intent, StashRow, StashesView } from "@/client/generated/host/commands";
import { StashPane } from "@/features/stashes/ui/StashPane";

(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT =
  true;

const roots: Root[] = [];

afterEach(() => {
  while (roots.length > 0) {
    const root = roots.pop();
    if (root) act(() => root.unmount());
  }
  document.body.replaceChildren();
});

const row = (index: number): StashRow => ({
  sha: `sha${index}`,
  reference: `stash@{${index}}`,
  message: `work ${index}`,
  date: "now",
  files: [{ file: `file-${index}.ts`, key: `work:file-${index}.ts`, note: "" }],
  tree: [{ name: `file-${index}.ts`, depth: 0, file: 0 }],
  filesSummary: `file-${index}.ts`,
  filesHint: `file-${index}.ts`,
  applyHint: "",
  popHint: "",
  dropHint: "",
});

function mount(
  over: Partial<StashesView>,
  stashTarget: string | null = null,
  onSelect: (sha: string) => void = () => {},
) {
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  roots.push(root);
  const sent: (Intent | DetailsAct)[] = [];
  const view: StashesView = {
    opening: 1,
    rows: [],
    loaded: true,
    loading: false,
    error: null,
    canPush: true,
    words: {
      dropAllHint: "",
      pushHint: "",
      unreadable: "Couldn't read the stash",
      reading: "Reading the stash…",
      empty: "Nothing stashed",
    },
    ...over,
  };
  act(() =>
    root.render(
      <StashPane
        view={view}
        free
        stashTarget={stashTarget}
        diffTarget={null}
        send={(intent) => sent.push(intent)}
        inDetails={(act) => sent.push(act)}
        onFocusDiff={() => {}}
        onSelect={onSelect}
      />,
    ),
  );
  return { host, sent };
}

describe("stash keyboard navigation", () => {
  it("selects stash rows with arrows without stealing keys from their action buttons", () => {
    const onSelect = vi.fn();
    const { host } = mount({ rows: [row(0), row(1), row(2)] }, "sha0", onSelect);
    expect(host.querySelector('[role="list"]')?.getAttribute("aria-label")).toBe("Stash entries");
    const rows = host.querySelectorAll<HTMLElement>(".stash-list > [role='listitem']");
    expect([...rows].map((item) => item.tabIndex)).toEqual([0, -1, -1]);
    expect(rows[0]!.getAttribute("aria-current")).toBe("true");

    rows[0]!.focus();
    act(() =>
      rows[0]!.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true })),
    );
    expect(document.activeElement).toBe(rows[1]);
    expect(onSelect).toHaveBeenLastCalledWith("sha1");

    const apply = rows[1]!.querySelector<HTMLButtonElement>("button")!;
    apply.focus();
    act(() => apply.dispatchEvent(new KeyboardEvent("keydown", { key: "End", bubbles: true })));
    expect(document.activeElement).toBe(apply);
    expect(onSelect).toHaveBeenCalledTimes(1);
  });

  it("asks Rust for the push and drop questions rather than drawing its own", () => {
    const { host, sent } = mount({ rows: [row(0)] }, "sha0");
    const button = (label: string) =>
      [...host.querySelectorAll("button")].find((b) => b.textContent?.trim() === label);
    act(() => button("Stash changes…")?.click());
    act(() => button("Drop all…")?.click());
    act(() => button("Drop…")?.click());
    act(() => button("Pop")?.click());
    expect(sent).toEqual([
      { kind: "askStashPush" },
      { kind: "askDropAllStashes" },
      { kind: "askDropStash", sha: "sha0" },
      { kind: "moveStash", action: "pop", sha: "sha0" },
    ]);
    expect(host.querySelector('[role="dialog"]')).toBeNull();
  });
});
