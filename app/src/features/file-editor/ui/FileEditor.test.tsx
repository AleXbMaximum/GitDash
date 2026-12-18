/**
 * @vitest-environment happy-dom
 */

import { editorWords, readOnlyWords } from "@/test-support/editorWords";
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import type { FileEditorView } from "@/client/generated/host/commands";
import { FileDraft } from "@/features/file-editor/model/FileDraft";
import { FileEditor } from "@/features/file-editor/ui/FileEditor";
import { WINDOW_COMMANDS } from "@/client/generated/host/commands";
import { configurePresentationPlatform } from "@/shared/platform/PresentationPlatform";
import {
  commandScopeDepth,
  dispatchCommand,
} from "@/shared/ui/command-scope/CommandScope";
import { drawnClient, type DrawnClient } from "@/test-support/clientFixture";

(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean })
  .IS_REACT_ACT_ENVIRONMENT = true;

const roots: Root[] = [];

beforeEach(() => configurePresentationPlatform("windows"));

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
  configurePresentationPlatform("other");
  expect(commandScopeDepth()).toBe(0);
});

const editing: FileEditorView = {
  shown: true,
  document: {
    repoPath: "/code/project",
    path: "src/example.txt",
    byteLen: 8,
    utf8Bom: false,
    lineEnding: "lf",
    revision: 3,
    encoding: "LF · 8 bytes",
  },
  loading: false,
  saving: false,
  error: null,
  warning: null,
  dirty: true,
  saveBlocked: null,
  words: editorWords(),
};

/** An editor over `view`, with the text Rust last sent. Returns what it asked Rust for. */
function editor(view: Partial<FileEditorView> = {}): { host: HTMLElement; client: DrawnClient } {
  const client = drawnClient({
    fileEditor: { ...editing, ...view },
    fileText: { revision: 3, text: "changed\n" },
  });
  const host = mount(<FileEditor client={client} draft={new FileDraft(() => {})} />);
  return { host, client };
}

const saves = (client: DrawnClient) =>
  client.sent.filter((intent) => intent.kind === "saveFile").length;

function button(host: HTMLElement, label: string): HTMLButtonElement {
  const candidate = [...host.querySelectorAll<HTMLButtonElement>("button")].find(
    (item) => item.textContent?.trim() === label || item.getAttribute("aria-label") === label,
  );
  if (!candidate) throw new Error(`Button not found: ${label}`);
  return candidate;
}

function textarea(host: HTMLElement): HTMLTextAreaElement {
  const field = host.querySelector<HTMLTextAreaElement>("textarea");
  if (!field) throw new Error("File editor textarea was not rendered");
  return field;
}

function setTextareaValue(field: HTMLTextAreaElement, value: string): void {
  Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")?.set?.call(
    field,
    value,
  );
  field.dispatchEvent(new Event("input", { bubbles: true }));
}

function keydown(
  target: HTMLElement,
  key: string,
  init: KeyboardEventInit = {},
  legacyKeyCode?: number,
): boolean {
  const event = new KeyboardEvent("keydown", {
    key,
    bubbles: true,
    cancelable: true,
    ...init,
  });
  if (legacyKeyCode !== undefined) {
    Object.defineProperty(event, "keyCode", { value: legacyKeyCode });
  }
  let accepted = true;
  act(() => {
    accepted = target.dispatchEvent(event);
  });
  return accepted;
}

describe("FileEditor", () => {
  it("sends each edit over the revision it was typed on, and asks Rust to save or close", () => {
    const { host, client } = editor();
    const field = textarea(host);
    expect(field.value).toBe("changed\n");

    act(() => {
      setTextareaValue(field, "replacement\n");
    });
    expect(client.sent).toContainEqual({ kind: "editFile", revision: 3, text: "replacement\n" });

    act(() => button(host, "Save").click());
    expect(saves(client)).toBe(1);
    expect(host.textContent).toContain("does not stage the file");

    // Rust asks before an unsaved buffer is dropped.
    act(() => button(host, "Back to diff").click());
    expect(client.sent.at(-1)).toEqual({ kind: "closeFile" });
  });

  it("presents committed warnings separately and labels the live byte count", () => {
    const { host } = editor({
      document: { ...editing.document!, byteLen: 12, encoding: "LF · 12 bytes" },
      dirty: false,
      words: editorWords({ status: "Working copy saved with warnings" }),
      warning: "The file was saved, but read-back could not be confirmed.",
    });

    expect(host.textContent).toContain("12 bytes");
    expect(host.textContent).toContain("Working copy saved with warnings");
    expect(host.querySelector(".file-editor-warning")?.textContent).toContain(
      "read-back could not be confirmed",
    );
    expect(host.querySelector(".file-editor-error")).toBeNull();
    expect(button(host, "Save").disabled).toBe(true);
  });

  it("owns Ctrl+S while the textarea is focused", () => {
    const { host, client } = editor();
    const field = textarea(host);
    act(() => field.focus());

    const accepted = keydown(field, "s", { ctrlKey: true });

    expect(accepted).toBe(false);
    expect(saves(client)).toBe(1);
  });

  it("keeps Save / Sync ownership across every control in the editor", () => {
    const { host, client } = editor();
    const saveButton = button(host, "Save");
    const backButton = button(host, "Back to diff");

    act(() => saveButton.focus());
    expect(keydown(saveButton, "s", { ctrlKey: true })).toBe(false);
    expect(saves(client)).toBe(1);

    act(() => void dispatchCommand(WINDOW_COMMANDS.saveOrSync));
    expect(saves(client)).toBe(2);
    expect(dispatchCommand(WINDOW_COMMANDS.pull)).toBe("blocked");
    expect(dispatchCommand(WINDOW_COMMANDS.push)).toBe("blocked");

    act(() => backButton.focus());
    act(() => void dispatchCommand(WINDOW_COMMANDS.saveOrSync));
    expect(saves(client)).toBe(3);
    expect(backButton).toBe(document.activeElement);
  });

  it("marks mixed line endings read-only and explains why Save is unavailable", () => {
    const { host } = editor({
      document: { ...editing.document!, lineEnding: "mixed" },
      dirty: false,
      words: readOnlyWords,
      saveBlocked: "Mixed line endings are read-only in GitDash.",
    });

    expect(textarea(host).readOnly).toBe(true);
    expect(textarea(host).getAttribute("aria-label")).toBe("View src/example.txt");
    expect(host.textContent).toContain("Mixed line endings are read-only");
    expect(button(host, "Save").disabled).toBe(true);
  });

  it("presents an unavailable host save capability as read-only before editing", () => {
    const reason = "Saving is unavailable on this platform.";
    const { host, client } = editor({ dirty: false, saveBlocked: reason, words: readOnlyWords });

    expect(textarea(host).readOnly).toBe(true);
    expect(host.textContent).toContain(reason);
    expect(host.textContent).toContain("Read-only working copy");
    expect(host.textContent).toContain("cannot be saved in GitDash");
    expect(button(host, "Save").disabled).toBe(true);
    act(() => textarea(host).focus());
    expect(keydown(textarea(host), "s", { ctrlKey: true })).toBe(false);
    expect(saves(client)).toBe(0);
  });

  it("blurs on a plain completed Escape", () => {
    const { host } = editor();
    const field = textarea(host);
    act(() => field.focus());
    expect(document.activeElement).toBe(field);

    expect(keydown(field, "Escape")).toBe(false);
    expect(document.activeElement).not.toBe(field);
  });

  it.each([
    ["repeat", { repeat: true }, undefined],
    ["composition", { isComposing: true }, undefined],
    ["legacy IME keyCode 229", {}, 229],
  ] as const)("does not blur on Escape during %s", (_label, init, legacyKeyCode) => {
    const { host } = editor();
    const field = textarea(host);
    act(() => field.focus());

    expect(keydown(field, "Escape", init, legacyKeyCode)).toBe(true);
    expect(document.activeElement).toBe(field);
  });
});
