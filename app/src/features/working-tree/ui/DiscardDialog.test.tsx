/**
 * @vitest-environment happy-dom
 */

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { DiscardDialog as DiscardDialogView } from "@/client/generated/host/commands";
import { DiscardDialog } from "@/features/working-tree/ui/DiscardDialog";

(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean })
  .IS_REACT_ACT_ENVIRONMENT = true;

// What each dialog says is Rust's, and tested there (`working_tree::discard::tests`). Here only
// how a view is drawn and answered.

const roots: Root[] = [];

const view = (over: Partial<DiscardDialogView> = {}): DiscardDialogView => ({
  title: "Discard working-tree changes in src?",
  message: "Ready",
  summary: null,
  pathsLabel: "Exact discard path actions",
  paths: [{ path: "src/a.ts", disposition: "replace working copy with the current index version" }],
  recovery: null,
  safety: "Both choices change only the working copy.",
  recoveryId: null,
  warnings: [],
  actions: [
    { label: "Discard without recovery", danger: true },
    { label: "Create recovery and discard", danger: true },
  ],
  dismiss: "Cancel",
  progress: false,
  stage: "discardReview",
  ...over,
});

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

function button(host: HTMLElement, label: string): HTMLButtonElement {
  const match = Array.from(host.querySelectorAll("button")).find(
    (candidate) => candidate.textContent === label,
  );
  if (!match) throw new Error(`${label} button was not rendered`);
  return match;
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

describe("a discard dialog", () => {
  it("keeps work under way visible and gives it nothing to press", () => {
    const onDismiss = vi.fn();
    const host = mount(
      <DiscardDialog
        view={view({ progress: true, actions: [], title: "Preparing discard…" })}
        ready
        onAnswer={vi.fn()}
        onDismiss={onDismiss}
      />,
    );
    expect(host.textContent).toContain("Preparing discard…");
    expect(host.querySelector('[role="status"]')).not.toBeNull();
    expect(host.querySelectorAll("button")).toHaveLength(0);
    act(() => {
      document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    });
    expect(onDismiss).not.toHaveBeenCalled();
  });

  it("focuses Cancel, ignores Enter and answers an action by its place", () => {
    const onAnswer = vi.fn();
    const host = mount(
      <DiscardDialog view={view()} ready onAnswer={onAnswer} onDismiss={vi.fn()} />,
    );
    const recoverable = button(host, "Create recovery and discard");
    expect(document.activeElement).toBe(button(host, "Cancel"));
    expect(recoverable.classList.contains("btn-danger")).toBe(true);
    expect(recoverable.hasAttribute("autofocus")).toBe(false);

    act(() => {
      document.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }),
      );
    });
    expect(onAnswer).not.toHaveBeenCalled();

    act(() => recoverable.click());
    expect(onAnswer).toHaveBeenCalledWith(1);
  });

  it("holds its actions while something else runs", () => {
    const host = mount(
      <DiscardDialog view={view()} ready={false} onAnswer={vi.fn()} onDismiss={vi.fn()} />,
    );
    expect(button(host, "Discard without recovery").disabled).toBe(true);
  });

  it("draws every part Rust sends", () => {
    const host = mount(
      <DiscardDialog
        view={view({
          actions: [],
          dismiss: "Close",
          summary: "Undo path dispositions — restore: 1 path.",
          recoveryId: "recovery-42",
          warnings: ["Repository state refresh incomplete."],
          recovery: {
            recoveryId: "recovery-42",
            createdAtMs: null,
            createdUnknown: "at an unknown time",
            head: null,
            headShort: null,
            headMissing: "not recorded",
            sealed: false,
            seal: "Unsealed — automatic Undo unavailable",
            paths: ["src/a.ts"],
            undoHelp: "Undo is unavailable",
            forgetHelp: "Forget this recovery",
          },
        })}
        ready
        onAnswer={vi.fn()}
        onDismiss={vi.fn()}
      />,
    );
    for (const words of [
      "Ready",
      "Undo path dispositions — restore: 1 path.",
      "replace working copy with the current index version",
      "Both choices change only the working copy.",
      "Recovery: recovery-42",
      "Repository state refresh incomplete.",
      "at an unknown time",
      "HEAD not recorded",
      "Unsealed — automatic Undo unavailable",
    ]) {
      expect(host.textContent).toContain(words);
    }
    expect(document.activeElement).toBe(button(host, "Close"));
  });
});
