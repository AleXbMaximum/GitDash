/**
 * @vitest-environment happy-dom
 */

// What the left column shows beneath each source, and what its tabs count.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { DetailsView, Source } from "@/client/generated/host/commands";
import { detailsView, frame } from "@/test-support/clientFixture";
import { detailControllers } from "@/test-support/repositoryDetailFixture";
import { DetailRegions } from "@/widgets/repository-detail/ui/DetailRegions";

vi.mock("@/features/working-tree/ui/ChangesPane", () => ({
  ChangesPane: ({ cleanNote }: { cleanNote?: string }) => <div data-clean-note={cleanNote} />,
}));
vi.mock("@/features/working-tree/ui/CommitBox", () => ({
  CommitBox: () => <div className="commit-box-marker" />,
}));
vi.mock("@/features/working-tree/ui/DiffView", () => ({ DiffView: () => null }));
vi.mock("@/features/working-tree/ui/DiscardDialog", () => ({ DiscardDialog: () => null }));
vi.mock("@/features/stashes/ui/StashPane", () => ({ StashPane: () => null }));
vi.mock("@/features/worktrees/ui/WorktreePane", () => ({ WorktreePane: () => null }));
vi.mock("@/features/history/ui/GraphView", () => ({ GraphView: () => null }));
vi.mock("@/features/history/ui/RecoveryBanner", () => ({ RecoveryBanner: () => null }));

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

function render(source: Source, over: Partial<DetailsView> = {}): HTMLElement {
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  roots.push(root);
  act(() =>
    root.render(
      <DetailRegions
        details={detailsView("/code/x", { source, ...over })}
        controllers={detailControllers().controllers}
      />,
    ),
  );
  return host;
}

describe("the left column", () => {
  it("shows the commit box with the working tree only", () => {
    expect(render("changes").querySelector(".commit-box-marker")).not.toBeNull();
    expect(render("stash").querySelector(".commit-box-marker")).toBeNull();
    expect(render("worktrees").querySelector(".commit-box-marker")).toBeNull();
  });

  it("names its tabs as Rust counted them", () => {
    const sources = [{ id: "worktrees" as const, title: "Work trees (5)", shortcut: "Ctrl+Alt+3" }];
    const tabs = [...render("changes", { frame: frame({ sources }) }).querySelectorAll('[role="tab"]')];
    expect(tabs.map((tab) => tab.textContent)).toContain("Work trees (5)");
  });

  it("tells the change list what to say when nothing is left", () => {
    const note = render("changes", { nothingLeft: "Nothing is left" }).querySelector(
      "[data-clean-note]",
    );
    expect(note?.getAttribute("data-clean-note")).toBe("Nothing is left");
  });

  it("asks for a stash entry until one is picked", () => {
    expect(render("stash").textContent).toContain("Pick a stash entry");
    expect(render("stash", { stash: "sha0" }).textContent).not.toContain("Pick a stash entry");
  });
});
