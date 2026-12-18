/**
 * @vitest-environment happy-dom
 */

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it } from "vitest";
import type { DetailsAct, Intent, WorktreeRow, WorktreesView } from "@/client/generated/host/commands";
import { WorktreePane } from "@/features/worktrees/ui/WorktreePane";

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

const row = (over: Partial<WorktreeRow>): WorktreeRow => ({
  path: "/code/x",
  branch: "main",
  main: true,
  here: true,
  lockedHint: null,
  staleHint: null,
  removeHint: null,
  outsideFolder: null,
  ...over,
});

function mount(over: Partial<WorktreesView>) {
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  roots.push(root);
  const sent: (Intent | DetailsAct)[] = [];
  const view: WorktreesView = {
    opening: 1,
    rows: [],
    loaded: true,
    loading: false,
    error: null,
    words: {
      prune: null,
      pruneHint: "",
      addHint: "",
      unreadable: "Couldn't list the work trees",
      listing: "Listing work trees…",
      alone: "One work tree",
      aloneHint: "",
      mainHint: "",
      addFolderHint: "",
    },
    ...over,
  };
  act(() => root.render(<WorktreePane view={view} free send={(intent) => sent.push(intent)} inDetails={(act) => sent.push(act)} />));
  return { host, sent };
}

const button = (host: HTMLElement, label: string) =>
  [...host.querySelectorAll("button")].find((b) => b.textContent?.trim() === label);

describe("the work-tree pane", () => {
  it("says it is still reading rather than drawing nothing, and asks only once", () => {
    const { host, sent } = mount({ loaded: false, loading: true });
    expect(host.textContent).toContain("Listing work trees…");
    expect(host.textContent).not.toContain("One work tree");
    expect(sent).toEqual([]);
  });

  it("says what failed and offers to read again", () => {
    const { host, sent } = mount({ loaded: false, error: "git worktree list failed" });
    expect(host.textContent).toContain("Couldn't list the work trees");
    expect(host.textContent).toContain("git worktree list failed");
    expect(host.textContent).not.toContain("One work tree");

    // Mounting unloaded already asked once; Retry is the second.
    act(() => button(host, "Retry")?.click());
    expect(sent).toEqual([{ kind: "loadWorktrees" }, { kind: "loadWorktrees" }]);
  });

  it("labels the main checkout by what it is, not with a second main badge", () => {
    const { host } = mount({
      rows: [
        row({}),
        row({ path: "/code/x-feature", branch: "feature", main: false, here: false }),
      ],
    });
    const mainRow = host.querySelector(".worktree-here");
    expect(mainRow?.textContent).toContain("original checkout");
    expect(mainRow?.textContent?.match(/main/g)).toHaveLength(1);
  });

  it("sends what each button names", () => {
    const { host, sent } = mount({
      rows: [
        row({
          path: "/elsewhere/x-wt",
          main: false,
          here: false,
          removeHint: "",
          outsideFolder: "/elsewhere",
        }),
      ],
      words: wordsWithPrune(),
    });
    for (const label of ["Clear 1 stale", "Add work tree…", "Remove…", "Add its folder"]) {
      act(() => button(host, label)?.click());
    }
    expect(sent).toEqual([
      { kind: "pruneWorktrees" },
      { kind: "askAddWorktree" },
      { kind: "askRemoveWorktree", path: "/elsewhere/x-wt" },
      { kind: "addFolder", path: "/elsewhere" },
    ]);
  });
});

function wordsWithPrune(): WorktreesView["words"] {
  return {
    prune: "Clear 1 stale",
    pruneHint: "",
    addHint: "",
    unreadable: "",
    listing: "",
    alone: "",
    aloneHint: "",
    mainHint: "",
    addFolderHint: "",
  };
}
