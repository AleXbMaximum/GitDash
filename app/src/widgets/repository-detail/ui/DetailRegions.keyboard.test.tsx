/**
 * @vitest-environment happy-dom
 */

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import { detailsView } from "@/test-support/clientFixture";
import { detailControllers } from "@/test-support/repositoryDetailFixture";
import { repositoryRequests } from "@/test-support/repositoryListFixture";
import { DetailFooter } from "@/widgets/repository-detail/ui/DetailFooter";
import { DetailRegions, Dock } from "@/widgets/repository-detail/ui/DetailRegions";

vi.mock("@/features/agent-chat/ui/AgentPane", () => ({ AgentPane: () => <div>agent</div> }));
vi.mock("@/features/terminal/ui/TerminalPane", () => ({ TerminalPane: () => <div>term</div> }));
vi.mock("@/features/working-tree/ui/ChangesPane", () => ({ ChangesPane: () => null }));
vi.mock("@/features/working-tree/ui/CommitBox", () => ({ CommitBox: () => null }));
vi.mock("@/features/working-tree/ui/DiffView", () => ({ DiffView: () => null }));
vi.mock("@/features/history/ui/GraphView", () => ({ GraphView: () => null }));
vi.mock("@/features/history/ui/RecoveryBanner", () => ({ RecoveryBanner: () => null }));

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

function press(target: Element, key: string) {
  act(() => {
    target.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
  });
}

const tabsOf = (host: HTMLElement, label: string) =>
  [
    ...host.querySelectorAll<HTMLButtonElement>(
      `[role="tablist"][aria-label="${label}"] > [role="tab"]`,
    ),
  ];

describe("Details composite navigation", () => {
  it("roves and activates both source and view tabs", () => {
    const { client, controllers } = detailControllers();
    const host = mount(
      <DetailRegions
        details={detailsView("/code/x")}
        controllers={controllers}
      />,
    );
    const sources = tabsOf(host, "Detail source");
    expect(sources.map((tab) => [tab.tabIndex, tab.title])).toEqual([
      [0, "Ctrl+Alt+1"],
      [-1, "Ctrl+Alt+2"],
      [-1, "Ctrl+Alt+3"],
    ]);

    sources[0]!.focus();
    press(sources[0]!, "ArrowRight");
    expect(document.activeElement).toBe(sources[1]);

    const views = tabsOf(host, "Detail view");
    views[0]!.focus();
    press(views[0]!, "End");
    expect(document.activeElement).toBe(views[1]);
    expect(client.sent).toEqual([
      { kind: "showSource", source: "stash" },
      { kind: "showTab", tab: "graph" },
    ]);
  });

  it("never turns a key that lands on the chosen dock tab into a press that closes it", () => {
    const draw = (tab: "agent" | "term") => {
      const { client, controllers } = detailControllers();
      const host = mount(
        <DetailFooter
          details={detailsView("/code/x", { dock: { open: true, tab, height: 240 } })}
          idle
          controllers={controllers}
          requests={repositoryRequests()}
          onClose={() => {}}
        />,
      );
      return { client, tabs: tabsOf(host, "The panel below") };
    };

    const agent = draw("agent");
    agent.tabs[0]!.focus();
    press(agent.tabs[0]!, "Home");
    expect(agent.client.sent).toEqual([]);
    expect(document.activeElement).toBe(agent.tabs[0]);
    press(agent.tabs[0]!, "ArrowRight");
    expect(agent.client.sent).toEqual([{ kind: "pickDock", tab: "term" }]);
    expect(document.activeElement).toBe(agent.tabs[1]);

    const terminal = draw("term");
    terminal.tabs[1]!.focus();
    press(terminal.tabs[1]!, "End");
    expect(terminal.client.sent).toEqual([]);
    expect(document.activeElement).toBe(terminal.tabs[1]);
  });

  it("resizes the dock separator with arrows and boundary keys", () => {
    const { client, controllers } = detailControllers();
    const host = mount(
      <Dock
        dock={{ open: true, tab: "agent", height: 240 }}
        path="/code/x"
        controllers={controllers}
      />,
    );
    const grip = host.querySelector<HTMLElement>('[role="separator"]')!;
    const limit = (name: string) => Number(grip.getAttribute(name));

    for (const key of ["ArrowUp", "Home", "End"]) press(grip, key);
    expect(client.sent).toEqual(
      [256, limit("aria-valuemin"), limit("aria-valuemax")].map((height) => ({
        kind: "setDockHeight",
        height,
      })),
    );
  });
});
