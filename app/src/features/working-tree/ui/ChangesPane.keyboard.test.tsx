/**
 * @vitest-environment happy-dom
 */

import { commitFacts } from "@/test-support/commitFacts";
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import type {
  ChangeFolder,
  ChangeList,
  ChangeRow,
  ChangeSection,
  InventoryPhase,
  RecoveryView,
} from "@/client/generated/host/commands";
import { ChangesPane } from "@/features/working-tree/ui/ChangesPane";
import { drawnClient } from "@/test-support/clientFixture";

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

/** As Rust draws a row (`gitdash_rules::change::list`); only what these tests read is real. */
let nextAction = 0;
const row = (staged: boolean, file: string, paths: string[] = [file]): ChangeRow => ({
  action: ++nextAction,
  key: `${staged ? "staged" : "work"}:${file}`,
  file,
  title: file,
  name: file.split("/").pop()!,
  badge: "M",
  label: "Modified",
  tone: "modified",
  paths,
  actTitle: `${staged ? "Unstage" : "Stage"} ${file}`,
});

const folder = (
  path: string,
  files: ChangeRow[],
  folders: ChangeFolder[] = [],
  paths: string[] = files.flatMap((file) => file.paths),
): ChangeFolder => ({
  action: ++nextAction,
  path,
  name: path.split("/").pop()!,
  paths,
  actTitle: `Tree for ${paths.length} paths under ${path}`,
  folders,
  files,
});

const section = (
  kind: "staged" | "changes",
  folders: ChangeFolder[],
  files: ChangeRow[],
): ChangeSection => ({
  action: ++nextAction,
  kind,
  title: kind === "staged" ? "Staged" : "Changes",
  note: null,
  count: 0,
  staged: kind === "staged",
  discardable: kind === "changes",
  verb: kind === "staged" ? "Unstage" : "Stage",
  paths: [],
  folders,
  files,
});

const changeList = (sections: ChangeSection[], keys: string[]): ChangeList => ({
  sections,
  keys,
  conflicted: 0,
  conflictHelp: "",
  commit: commitFacts(),
});

/** staged.ts staged; z.ts, src/b.ts and src/a.ts changed. */
const changes = changeList(
  [
    section("staged", [], [row(true, "staged.ts")]),
    section("changes", [folder("src", [row(false, "src/a.ts"), row(false, "src/b.ts")])], [
      row(false, "z.ts"),
    ]),
  ],
  ["staged:staged.ts", "work:src/a.ts", "work:src/b.ts", "work:z.ts"],
);

/** As Rust words a recovery (`gitdash_rules::working_tree::discard::recovery_view`). */
const recovery = ({
  recoveryId = "recovery-42",
  head = "2222222222222222222222222222222222222222" as string | null,
  sealed = true,
  paths = ["src/a.ts", "new file.txt"],
} = {}): RecoveryView => ({
  recoveryId,
  createdAtMs: Date.UTC(2025, 7, 12, 12, 0),
  createdUnknown: "at an unknown time",
  head,
  headShort: head === null ? null : head.slice(0, 12),
  headMissing: "not recorded",
  sealed,
  seal: sealed ? "Sealed recovery" : "Unsealed — automatic Undo unavailable",
  paths,
  undoHelp: sealed ? "Plan a fail-closed Undo for this exact recovery" : "Undo is unavailable",
  forgetHelp: "Forget this recovery — GitDash will no longer be able to Undo it",
});

function menuItem(host: HTMLElement, label: string): HTMLButtonElement {
  const item = [...host.querySelectorAll<HTMLButtonElement>('[role="menuitem"]')].find(
    (candidate) => candidate.textContent?.trim() === label,
  );
  if (!item) throw new Error(`Menu item not found: ${label}`);
  return item;
}

function buttonIn(host: HTMLElement, label: string): HTMLButtonElement {
  const item = [...host.querySelectorAll<HTMLButtonElement>("button")].find(
    (candidate) => candidate.textContent?.trim() === label,
  );
  if (!item) throw new Error(`Button not found: ${label}`);
  return item;
}

function openContext(target: HTMLElement): void {
  act(() => {
    target.dispatchEvent(
      new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 20, clientY: 30 }),
    );
  });
}

function press(target: HTMLElement, key: string, init: KeyboardEventInit = {}): void {
  act(() => {
    target.dispatchEvent(
      new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...init }),
    );
  });
}

async function click(item: HTMLElement): Promise<void> {
  await act(async () => {
    item.click();
    await Promise.resolve();
  });
}

function pane({
  list = changes,
  busy = false,
  discarding = false,
  recoveries = [],
  inventoryPhase = "ready",
  inventoryError = null,
  hasEditor = true,
  openInEditor = vi.fn(async () => {}),
  onEdit = vi.fn(async () => {}),
  onDiscard,
}: {
  list?: ChangeList | null;
  busy?: boolean;
  discarding?: boolean;
  recoveries?: RecoveryView[];
  inventoryPhase?: InventoryPhase;
  inventoryError?: string | null;
  hasEditor?: boolean;
  openInEditor?: (path: string) => Promise<void>;
  onEdit?: (file: string) => void | Promise<void>;
  onDiscard?: (action: number) => void;
} = {}) {
  const onFocusDiff = vi.fn();
  const client = drawnClient({
    openChanges: list,
    workingTree: {
      signoff: false,
      committed: 0,
      busy: discarding,
      recoveries: { phase: inventoryPhase, error: inventoryError, recoveries },
    },
  });
  const host = mount(
    <ChangesPane
      path="/code/x"
      client={client}
      busy={busy || discarding}
      diffTarget={null}
      onFocusDiff={onFocusDiff}
      hasEditor={hasEditor}
      openInEditor={openInEditor}
      onEdit={onEdit}
      onDiscard={onDiscard}
    />,
  );
  return {
    host,
    sent: client.acts,
    onFocusDiff,
    openInEditor,
    onEdit,
  };
}

describe("working-tree keyboard navigation", () => {
  it("loads and renders durable recoveries even when the working tree is clean", async () => {
    const clean = changeList([], []);
    const sealed = recovery();
    const unsealed = recovery({
      recoveryId: "recovery-unsealed",
      head: null,
      sealed: false,
      paths: ["unfinished.txt"],
    });
    const { host, sent } = pane({ list: clean, recoveries: [sealed, unsealed] });

    expect(sent).toContainEqual({ kind: "loadDiscardRecoveries" });
    expect(host.textContent).toContain("Working tree clean");
    expect(host.textContent).toContain("Discard recoveries");
    expect(host.textContent).toContain("recovery-42");
    expect(host.textContent).toContain("222222222222");
    expect(host.textContent).toContain("src/a.ts");
    expect(host.textContent).toContain("Sealed recovery");
    expect(host.textContent).toContain("HEAD not recorded");
    expect(host.textContent).toContain("Unsealed — automatic Undo unavailable");
    expect(host.querySelector("time")?.getAttribute("datetime")).toBe(
      "2025-08-12T12:00:00.000Z",
    );

    const cards = host.querySelectorAll<HTMLElement>(".discard-recovery");
    const sealedUndo = buttonIn(cards[0]!, "Undo…");
    const sealedForget = buttonIn(cards[0]!, "Forget…");
    const unsealedUndo = buttonIn(cards[1]!, "Undo…");
    expect(sealedUndo.disabled).toBe(false);
    expect(unsealedUndo.disabled).toBe(true);

    await click(sealedUndo);
    await click(sealedForget);
    expect(sent).toContainEqual({ kind: "undoDiscard", recoveryId: "recovery-42" });
    expect(sent).toContainEqual({ kind: "forgetDiscardRecovery", recoveryId: "recovery-42" });
  });

  it("hides an empty inventory and distinguishes loading and stale states", () => {
    const empty = pane({ recoveries: [], inventoryPhase: "ready" });
    expect(empty.host.querySelector('[aria-label="Discard recoveries"]')).toBeNull();

    const loading = pane({ recoveries: [], inventoryPhase: "loading" });
    expect(loading.host.textContent).toContain("Refreshing…");

    const stale = pane({
      recoveries: [recovery()],
      inventoryPhase: "error",
      // The sentence is Rust's (`inventory_refresh_failed`), and shown whole.
      inventoryError:
        "Could not refresh discard recoveries: inventory read stopped The records below may be stale.",
    });
    expect(stale.host.textContent).toContain(
      "Could not refresh discard recoveries: inventory read stopped",
    );
    expect(stale.host.textContent).toContain("The records below may be stale.");
    expect(stale.host.textContent).toContain("recovery-42");
  });

  it("moves across section boundaries while leaving each nested stage button intact", () => {
    const { host, onFocusDiff } = pane();
    expect(host.querySelector('[role="list"]')?.getAttribute("aria-label")).toBe(
      "Working tree files",
    );
    const rows = host.querySelectorAll<HTMLElement>('[data-change-row]');
    expect([...rows].map((row) => row.tabIndex)).toEqual([0, -1, -1, -1, -1]);
    expect(rows[0]!.textContent).toContain("staged.ts");
    expect(rows[1]!.dataset.directoryPath).toBe("src");

    rows[0]!.focus();
    press(rows[0]!, "ArrowDown");
    expect(document.activeElement).toBe(rows[1]);
    expect(onFocusDiff).not.toHaveBeenCalled();

    press(rows[1]!, "ArrowDown");
    expect(document.activeElement).toBe(rows[2]);
    expect(rows[2]!.textContent).toContain("a.ts");
    expect(onFocusDiff).toHaveBeenLastCalledWith("work:src/a.ts");

    const nested = rows[2]!.querySelector<HTMLButtonElement>("button")!;
    nested.focus();
    press(nested, "ArrowDown");
    expect(document.activeElement).toBe(nested);
    expect(onFocusDiff).toHaveBeenCalledTimes(1);
  });

  it("opens file actions by right-click and keeps edit, external open, and section action distinct", async () => {
    const openInEditor = vi.fn(async () => {});
    const onEdit = vi.fn(async () => {});
    const { host, sent } = pane({ openInEditor, onEdit });
    const file = host.querySelector<HTMLElement>('[data-change-key="work:src/a.ts"]')!;

    openContext(file);
    expect(menuItem(host, "Edit in GitDash")).not.toBeNull();
    await click(menuItem(host, "Edit in GitDash"));
    expect(onEdit).toHaveBeenCalledWith("src/a.ts");

    openContext(file);
    await click(menuItem(host, "Open in editor"));
    expect(openInEditor).toHaveBeenCalledWith("/code/x/src/a.ts");

    openContext(file);
    await click(menuItem(host, "Stage"));
    expect(sent).toContainEqual({ kind: "applyChange", action: expect.any(Number), discard: false });

    const staged = host.querySelector<HTMLElement>('[data-change-key="staged:staged.ts"]')!;
    openContext(staged);
    expect(menuItem(host, "Edit working copy")).not.toBeNull();
    expect(menuItem(host, "Unstage")).not.toBeNull();
  });

  it("opens directory actions from the keyboard and freezes each section's descendant paths", async () => {
    const moved = row(true, "src/new.ts", ["src/old.ts", "src/new.ts"]);
    const deep = folder("src/nested/deeper", [row(false, "src/nested/deeper/deep.ts")]);
    const scoped = changeList(
      [
        section("staged", [folder("src", [moved])], []),
        section("changes", [folder("src", [row(false, "src/work.ts")], [deep], [
          "src/nested/deeper/deep.ts",
          "src/work.ts",
        ])], [row(false, "other.ts")]),
      ],
      ["staged:src/new.ts", "work:src/nested/deeper/deep.ts", "work:src/work.ts", "work:other.ts"],
    );
    const openInEditor = vi.fn(async () => {});
    const onDiscard = vi.fn();
    const { host, sent } = pane({ list: scoped, openInEditor, onDiscard });
    const directories = host.querySelectorAll<HTMLElement>('[data-directory-path="src"]');
    expect(directories).toHaveLength(2);

    directories[0]!.focus();
    press(directories[0]!, "F10", { shiftKey: true });
    expect(
      [...host.querySelectorAll<HTMLElement>('[role="menuitem"]')].some(
        (item) => item.textContent?.trim() === "Discard tree changes…",
      ),
    ).toBe(false);
    await click(menuItem(host, "Open folder in editor"));
    expect(openInEditor).toHaveBeenCalledWith("/code/x/src");

    directories[0]!.focus();
    press(directories[0]!, "F10", { shiftKey: true });
    await click(menuItem(host, "Unstage Tree"));
    expect(sent).toContainEqual({ kind: "applyChange", action: scoped.sections[0]!.folders[0]!.action, discard: false });

    openContext(directories[1]!);
    await click(menuItem(host, "Stage Tree"));
    expect(sent).toContainEqual({
      kind: "applyChange",
      action: scoped.sections[1]!.folders[0]!.action,
      discard: false,
    });

    const nested = host.querySelector<HTMLElement>(
      '[data-directory-path="src/nested/deeper"]',
    )!;
    openContext(nested);
    await click(menuItem(host, "Open folder in editor"));
    expect(openInEditor).toHaveBeenLastCalledWith("/code/x/src/nested/deeper");

    openContext(directories[1]!);
    await click(menuItem(host, "Discard tree changes…"));
    expect(onDiscard).toHaveBeenCalledWith(scoped.sections[1]!.folders[0]!.action);
  });

  it("disables every tree mutation while a discard plan owns the repository lease", async () => {
    const onDiscard = vi.fn();
    const { host, sent } = pane({
      discarding: true,
      recoveries: [recovery()],
      onDiscard,
    });

    const stageAll = [...host.querySelectorAll<HTMLButtonElement>("button")].find(
      (candidate) => candidate.textContent?.trim() === "Stage all",
    );
    expect(stageAll?.disabled).toBe(true);
    const file = host.querySelector<HTMLElement>('[data-change-key="work:src/a.ts"]')!;
    const inlineStage = file.querySelector<HTMLButtonElement>("button.mini")!;
    expect(inlineStage.disabled).toBe(true);
    const recoveryCard = host.querySelector<HTMLElement>(".discard-recovery")!;
    expect(buttonIn(recoveryCard, "Undo…").disabled).toBe(true);
    expect(buttonIn(recoveryCard, "Forget…").disabled).toBe(true);

    openContext(file);
    const stage = menuItem(host, "Stage");
    const discard = menuItem(host, "Discard changes…");
    expect(stage.disabled).toBe(true);
    expect(discard.disabled).toBe(true);

    await click(stage);
    await click(discard);
    expect(sent.filter((intent) => intent.kind === "applyChange")).toEqual([]);
    expect(onDiscard).not.toHaveBeenCalled();
  });

  it("disables unavailable external opening and reports a rejected launch", async () => {
    const unavailable = pane({ hasEditor: false });
    const file = unavailable.host.querySelector<HTMLElement>('[data-change-key="work:z.ts"]')!;
    openContext(file);
    expect(menuItem(unavailable.host, "Open in editor").disabled).toBe(true);

    const openInEditor = vi.fn(async () => {
      throw new Error("launcher stopped");
    });
    const failing = pane({ openInEditor });
    const failingFile = failing.host.querySelector<HTMLElement>('[data-change-key="work:z.ts"]')!;
    openContext(failingFile);
    await click(menuItem(failing.host, "Open in editor"));
    expect(failing.sent.at(-1)).toEqual({
      kind: "editorFailed",
      file: "z.ts",
      error: "launcher stopped",
    });
  });
});
