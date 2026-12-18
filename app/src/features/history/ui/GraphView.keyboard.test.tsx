/**
 * @vitest-environment happy-dom
 */

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it } from "vitest";
import type {
  HistoryMenu,
  HistoryView,
  MenuItem,
} from "@/client/generated/host/commands";
import { GraphView } from "@/features/history/ui/GraphView";
import { drawnClient } from "@/test-support/clientFixture";
import { badge, commitGraph, drawnRow, historyView } from "@/test-support/historyFixture";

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

const rows = [drawnRow(0), drawnRow(1), drawnRow(2)];
const drawn = commitGraph(rows);

const wholeGraph = { growing: false, complete: true };

const item = (label: string, enabled: boolean): MenuItem => ({
  action: "toggle",
  label,
  title: null,
  enabled,
  danger: false,
  divider: false,
  effect: { kind: "choose" },
});

describe("commit-graph keyboard navigation", () => {
  it("connects the expanded row to its commit detail panel", () => {
    const host = mount(
      <GraphView
        drawn={drawn}
        view={historyView(rows[0]!.sha, true)}
        graph={wholeGraph}
        client={drawnClient()}
      />,
    );

    const expanded = host.querySelector<HTMLElement>('[aria-expanded="true"]');
    expect(expanded?.getAttribute("aria-controls")).toBe(
      `commit-${rows[0]!.sha}-details`,
    );
    expect(host.querySelector(`#commit-${rows[0]!.sha}-details`)).not.toBeNull();
  });

  it("keeps one graph-row tab stop and follows arrows and Enter", () => {
    const client = drawnClient();
    const host = mount(
      <GraphView
        drawn={drawn}
        view={null}
        graph={wholeGraph}
        client={client}
      />,
    );
    expect(host.querySelector('[role="list"]')?.getAttribute("aria-label")).toBe(
      "Commit graph",
    );
    const items = host.querySelectorAll<HTMLElement>('[role="listitem"]');
    expect([...items].map((item) => item.tabIndex)).toEqual([0, -1, -1]);

    items[0]!.focus();
    act(() =>
      items[0]!.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true })),
    );
    expect(document.activeElement).toBe(items[1]);
    act(() =>
      items[1]!.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true })),
    );
    const toggle = { kind: "toggleCommit", sha: rows[1]!.sha };
    expect(client.acts).toEqual([toggle, toggle]);
  });

  it("exposes ref-specific actions as a keyboard-reachable menu Rust writes", () => {
    const client = drawnClient();
    const row = drawnRow(0, { refs: [badge("main", "local", true)] });
    const opened = { kind: "openHistoryMenu", sha: row.sha, reference: "main" };
    const draw = (view: HistoryView | null) => (
      <GraphView drawn={commitGraph([row])} view={view} graph={wholeGraph} client={client} />
    );
    const host = mount(draw(null));
    const ref = host.querySelector<HTMLElement>('[role="button"][aria-label="main actions"]');
    if (!ref) throw new Error("Ref action target was not rendered");
    expect(ref.tabIndex).toBe(0);

    act(() => {
      ref.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    });
    expect(host.querySelector('[role="menu"]')).not.toBeNull();
    expect(client.acts).toEqual([opened]);
    expect(client.sent).toEqual([]);

    const menu: HistoryMenu = {
      sha: row.sha,
      reference: "main",
      items: [
        item("Checkout main", false),
        item("Merge main into main…", true),
        { ...item("Copy branch name", true), effect: { kind: "copy", text: "main" } },
      ],
    };
    act(() => roots.at(-1)!.render(draw({ ...historyView(null), menu })));
    const items = [...host.querySelectorAll<HTMLButtonElement>('[role="menuitem"]')];
    expect(items.map((button) => button.textContent)).toEqual([
      "Checkout main",
      "Merge main into main…",
      "Copy branch name",
    ]);
    expect(items[0]!.disabled).toBe(true);
    expect(document.activeElement, "the first item that can be chosen takes the focus").toBe(
      items[1],
    );
    act(() => items[1]!.click());
    expect(client.acts).toEqual([
      opened,
      { kind: "chooseHistoryMenuItem", index: 1 },
      { ...opened, kind: "closeHistoryMenu" },
    ]);
  });

  it("asks for more of the history only while there is more", () => {
    const client = drawnClient();
    const draw = (complete: boolean) =>
      mount(
        <GraphView
          drawn={drawn}
          view={null}
          graph={{ growing: false, complete }}
          client={client}
        />,
      );
    const buttons = (host: HTMLElement) =>
      [...host.querySelectorAll<HTMLButtonElement>(".graph-more button")];
    expect(buttons(draw(true))).toEqual([]);

    for (const button of buttons(draw(false))) act(() => button.click());
    expect(client.sent).toEqual([
      { kind: "growGraph", all: false },
      { kind: "growGraph", all: true },
    ]);
  });
});
