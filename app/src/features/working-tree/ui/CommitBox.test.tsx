/**
 * @vitest-environment happy-dom
 */

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import type { ChangeList, ChangeSection } from "@/client/generated/host/commands";
import { CommitDraft } from "@/features/working-tree/model/CommitDraft";
import { CommitBox } from "@/features/working-tree/ui/CommitBox";
import { configurePresentationPlatform } from "@/shared/platform/PresentationPlatform";
import { drawnClient } from "@/test-support/clientFixture";
import { commitFacts } from "@/test-support/commitFacts";

(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean })
  .IS_REACT_ACT_ENVIRONMENT = true;

const roots: Root[] = [];

beforeEach(() => configurePresentationPlatform("windows"));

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

/** As Rust counts the open repository's changes; only what CommitBox reads. */
function changeList(files: number, conflicted = 0): ChangeList {
  const section = { kind: "changes", count: files } as ChangeSection;
  const help = `Resolve the ${conflicted} conflicted file(s) first — staging one marks it resolved`;
  return {
    sections: files > 0 ? [section] : [],
    keys: [],
    conflicted,
    conflictHelp: help,
    commit: commitFacts({
      blocked: conflicted > 0 ? help : files === 0 ? "Nothing to commit" : null,
      allHelp: conflicted > 0 ? help : commitFacts().allHelp,
    }),
  };
}

function controller(message = "fix: commit scope", list = changeList(1)) {
  const client = drawnClient({ openChanges: list });
  const draft = new CommitDraft(() => {});
  draft.read(null, 0);
  draft.set(message);
  const store = { client, draft, busy: false, detailBusy: false };
  const commits = () => client.acts.filter((intent) => intent.kind === "commit");
  return { store, commits };
}

const commitOf = (scope: string, amend = false) => ({
  kind: "commit",
  message: "fix: commit scope",
  scope,
  amend,
});

function primary(host: HTMLElement): HTMLButtonElement {
  const button = host.querySelector<HTMLButtonElement>("button.btn-primary");
  if (!button) throw new Error("primary commit action was not rendered");
  return button;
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
  configurePresentationPlatform("other");
});

describe("the primary commit scope", () => {
  it("keeps a non-empty index as the exact commit scope", () => {
    const { store, commits } = controller();
    const host = mount(
      <CommitBox {...store} />,
    );

    const button = primary(host);
    expect(button.disabled).toBe(false);
    expect(button.textContent).toBe("Commit");
    expect(button.title).toContain("Commit staged changes");

    act(() => {
      button.click();
    });

    expect(commits()).toEqual([commitOf("stagedElseAll")]);
  });

  it("enables Commit when nothing is staged and includes New files", () => {
    const { store, commits } = controller();
    const host = mount(
      <CommitBox {...store} />,
    );

    const button = primary(host);
    expect(button.disabled).toBe(false);
    expect(button.textContent).toBe("Commit");
    expect(button.title).toContain("otherwise stage and commit all changes");
    expect(button.title).toContain("New files are included");

    act(() => {
      button.click();
    });

    expect(commits()).toEqual([commitOf("stagedElseAll")]);
  });

  it("keeps the overflow Commit all action unconditional", () => {
    const { store, commits } = controller();
    const host = mount(
      <CommitBox {...store} />,
    );
    const more = host.querySelector<HTMLButtonElement>("button.composer-more");
    if (!more) throw new Error("commit variants menu was not rendered");

    act(() => {
      more.click();
    });
    const commitAll = Array.from(host.querySelectorAll<HTMLButtonElement>("button")).find(
      (button) => button.textContent?.includes("Commit all changes") === true,
    );
    if (!commitAll) throw new Error("Commit all changes action was not rendered");
    act(() => {
      commitAll.click();
    });

    expect(commits()).toEqual([commitOf("all")]);
  });

  it("uses the same staged-else-all contract from the keyboard", () => {
    const { store, commits } = controller();
    const host = mount(
      <CommitBox {...store} />,
    );
    const textarea = host.querySelector("textarea");
    if (!textarea) throw new Error("commit message box was not rendered");

    act(() => {
      textarea.dispatchEvent(
        new KeyboardEvent("keydown", {
          key: "Enter",
          bubbles: true,
          ctrlKey: true,
        }),
      );
      textarea.dispatchEvent(
        new KeyboardEvent("keydown", {
          key: "Enter",
          bubbles: true,
          ctrlKey: true,
          repeat: true,
        }),
      );
      textarea.dispatchEvent(
        new KeyboardEvent("keydown", {
          key: "Enter",
          bubbles: true,
          ctrlKey: true,
          isComposing: true,
        }),
      );
    });

    expect(commits()).toEqual([commitOf("stagedElseAll")]);
  });

  it("lets a non-empty draft own the first Escape by blurring without clearing", () => {
    const { store, commits } = controller("keep this message");
    const host = mount(
      <CommitBox {...store} />,
    );
    const textarea = host.querySelector<HTMLTextAreaElement>("textarea")!;
    textarea.focus();
    const legacyCompositionEscape = new KeyboardEvent("keydown", {
      key: "Escape",
      bubbles: true,
    });
    Object.defineProperty(legacyCompositionEscape, "keyCode", { value: 229 });

    act(() => {
      textarea.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true, repeat: true }),
      );
      textarea.dispatchEvent(legacyCompositionEscape);
    });

    expect(document.activeElement).toBe(textarea);
    expect(textarea.value).toBe("keep this message");
    expect(commits()).toEqual([]);

    act(() => {
      textarea.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    });

    expect(document.activeElement).not.toBe(textarea);
    expect(textarea.value).toBe("keep this message");
    expect(commits()).toEqual([]);
  });

  // Which files count as conflicted, by either account, is Rust's (`change::list` tests).
  const disabledCases: Array<[string, ChangeList, string]> = [
    ["a clean tree", changeList(0), "fix: message"],
    ["an empty message", changeList(1), "   "],
    ["a conflict", changeList(1, 1), "fix: message"],
  ];

  it.each(disabledCases)("stays disabled for %s", (_reason, list, message) => {
    const { store, commits } = controller(message, list);
    const host = mount(
      <CommitBox {...store} />,
    );
    if (list.conflicted > 0) {
      expect(primary(host).title).toBe(
        "Resolve the 1 conflicted file(s) first — staging one marks it resolved",
      );
    }

    const button = primary(host);
    expect(button.disabled).toBe(true);
    act(() => {
      button.click();
    });
    expect(commits()).toEqual([]);
  });
});

describe("amending and undoing", () => {
  const open = (host: HTMLElement, text: string) => {
    const more = host.querySelector<HTMLButtonElement>("button.composer-more")!;
    act(() => {
      more.click();
    });
    const item = Array.from(host.querySelectorAll<HTMLButtonElement>("button")).find((button) =>
      button.textContent?.includes(text),
    )!;
    act(() => {
      item.click();
    });
  };

  it("asks Rust to confirm the submitted draft", () => {
    const { store, commits } = controller();
    const host = mount(<CommitBox {...store} />);
    open(host, "Amend last commit");
    expect(document.body.querySelector("[role=dialog]")).toBeNull();
    expect(commits()).toEqual([commitOf("staged", true)]);
  });

  it("offers no undo when the tip has no parent", () => {
    const list = changeList(1);
    list.commit = commitFacts({ undo: null, undoHelp: "The first commit has nothing to go back to" });
    const { store } = controller("fix: x", list);
    const host = mount(<CommitBox {...store} />);
    open(host, "Undo last commit");
    expect(document.body.textContent).not.toContain("Undo last commit on main?");
  });
});
