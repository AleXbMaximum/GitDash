/**
 * @vitest-environment happy-dom
 */

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it } from "vitest";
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

describe("the stash pane", () => {
  it("says it is still reading instead of Nothing stashed, and does not ask twice", () => {
    const { host, sent } = mount({ loaded: false, loading: true });
    expect(host.textContent).toContain("Reading the stash…");
    expect(host.textContent).not.toContain("Nothing stashed");
    expect(sent).toEqual([]);
  });

  it("says what failed, offers to read again, and stops offering Drop all", () => {
    const { host, sent } = mount({ rows: [row(0)], error: "stash list failed" });
    expect(host.textContent).toContain("Couldn't read the stash");
    expect(host.textContent).toContain("stash list failed");
    expect(host.textContent).not.toContain("Drop all");

    const retry = [...host.querySelectorAll("button")].find((b) => b.textContent === "Retry");
    act(() => retry?.click());
    expect(sent).toContainEqual({ kind: "loadStashes" });
  });

  it("still says Nothing stashed for a list that was read and is empty", () => {
    expect(mount({}).host.textContent).toContain("Nothing stashed");
  });
});
