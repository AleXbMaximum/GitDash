/**
 * @vitest-environment happy-dom
 */

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { WINDOW_COMMANDS } from "@/client/generated/host/commands";
import { configurePresentationPlatform } from "@/shared/platform/PresentationPlatform";
import {
  COMMAND_SCOPE_PRIORITY,
  DISMISS_COMMAND,
  commandScopeDepth,
  dispatchCommand,
  useCommandScope,
} from "@/shared/ui/command-scope/CommandScope";
import {
  detailsView,
  drawnClient,
  frame,
  frameTransfer,
  row,
} from "@/test-support/clientFixture";
import { detailControllers } from "@/test-support/repositoryDetailFixture";
import { repositoryRequests } from "@/test-support/repositoryListFixture";
import { DetailSheet } from "@/widgets/repository-detail/ui/DetailSheet";

vi.mock("@/entities/repository/ui/BranchMenu", () => ({ BranchMenu: () => null }));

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

const target = row();

/** The sheet over a repository whose own reading failed, which leaves only its frame to press. */
function sheet() {
  const details = detailsView(target.path, {
    error: "unavailable in this focused keyboard test",
    frame: frame({ actions: frameTransfer({ canPush: true, toPush: 1 }) }),
  });
  const { client, controllers } = detailControllers(
    drawnClient({ rows: [target], details }),
  );
  const requests = repositoryRequests();
  const node = (
    <DetailSheet
      details={details}
      controllers={controllers}
      requests={requests}
    />
  );
  return { client, controllers, requests, node };
}

function keydown(init: KeyboardEventInit) {
  act(() => {
    const event = new KeyboardEvent("keydown", {
      bubbles: true,
      ctrlKey: true,
      ...init,
    });
    // happy-dom aliases every Ctrl+Alt chord to AltGraph. Browsers distinguish the literal
    // two-key shortcut from the layout's AltGraph key, and Details intentionally accepts only
    // the former for its documented Ctrl+Alt+digit source navigation.
    if (init.altKey) {
      Object.defineProperty(event, "getModifierState", {
        value: () => false,
      });
    }
    document.dispatchEvent(event);
  });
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

describe("the Details keyboard scope", () => {
  it("owns current-repository remote commands and blocks their all-visible variants", () => {
    const { client, node } = sheet();
    mount(node);

    for (const command of [
      WINDOW_COMMANDS.pull,
      WINDOW_COMMANDS.saveOrSync,
      WINDOW_COMMANDS.push,
    ]) {
      expect(dispatchCommand(command)).toBe("handled");
    }
    const asked = [
      { kind: "detailTransfer", generation: 1, command: "application.pull", opening: expect.any(Number) },
      { kind: "detailTransfer", generation: 1, command: "application.save-or-sync", opening: expect.any(Number) },
      { kind: "detailTransfer", generation: 1, command: "application.push", opening: expect.any(Number) },
    ];
    expect(client.sent).toEqual(asked);
    expect(dispatchCommand(WINDOW_COMMANDS.pullAllVisible)).toBe("blocked");

    expect(dispatchCommand(DISMISS_COMMAND)).toBe("handled");
    expect(client.sent).toEqual([...asked, { kind: "leaveDetails", to: null }]);
  });

  it("refuses a push that has nothing to send, and every transfer behind an exit", () => {
    const { client, controllers, requests } = sheet();
    const draw = (actions: ReturnType<typeof frameTransfer>) =>
      mount(
        <DetailSheet
          details={detailsView(target.path, { error: "unread", frame: frame({ actions }) })}
              controllers={controllers}
          requests={requests}
        />,
      );
    draw(frameTransfer());
    expect(dispatchCommand(WINDOW_COMMANDS.push)).toBe("disabled");
    expect(dispatchCommand(WINDOW_COMMANDS.pull)).toBe("handled");
    act(() => roots.pop()?.unmount());

    draw({
      kind: "exit",
      title: "Diverged",
      explanation: "",
      solution: null,
      accessibleName: "Diverged",
      action: null,
    });
    expect(dispatchCommand(WINDOW_COMMANDS.pull)).toBe("disabled");
    expect(dispatchCommand(WINDOW_COMMANDS.saveOrSync)).toBe("disabled");
    expect(client.sent).toEqual([{ kind: "detailTransfer", generation: 1, command: "application.pull", opening: expect.any(Number) }]);
  });

  it("consumes native remote commands without mutating while an editor owns focus", () => {
    const { client, node } = sheet();
    const host = mount(node);
    const input = document.createElement("textarea");
    host.append(input);
    input.focus();

    expect(dispatchCommand(WINDOW_COMMANDS.pull)).toBe("disabled");
    expect(client.sent).toEqual([]);
  });

  it("handles exact, non-repeating dock and pane navigation chords", () => {
    const { client, node } = sheet();
    mount(node);

    keydown({ key: "j", code: "KeyJ" });
    expect(client.sent).toEqual([{ kind: "toggleDock" }]);
    keydown({ key: "j", code: "KeyJ", repeat: true });
    keydown({ key: "J", code: "KeyJ", shiftKey: true });
    expect(client.sent).toHaveLength(1);

    keydown({ key: "1", code: "Digit1" });
    keydown({ key: "3", code: "Digit3", altKey: true });
    const navigated = [
      { kind: "toggleDock" },
      { kind: "showTab", tab: "content" },
      { kind: "showSource", source: "worktrees" },
    ];
    expect(client.sent).toEqual(navigated);
    keydown({ key: "3", code: "Digit3" });

    act(() => {
      const legacyCompositionDigit = new KeyboardEvent("keydown", {
        bubbles: true,
        code: "Digit2",
        key: "2",
        ctrlKey: true,
      });
      Object.defineProperty(legacyCompositionDigit, "keyCode", { value: 229 });
      document.dispatchEvent(legacyCompositionDigit);
    });
    expect(client.sent).toEqual(navigated);
  });

  it("leaves local and remote commands with the nested surface on top", () => {
    const { client, node } = sheet();
    const overlayDismiss = vi.fn();

    function Overlay() {
      useCommandScope([{ id: DISMISS_COMMAND, run: overlayDismiss }], {
        blocksUnhandled: true,
        priority: COMMAND_SCOPE_PRIORITY.overlay,
      });
      return null;
    }

    mount(
      <>
        {node}
        <Overlay />
      </>,
    );

    keydown({ key: "j", code: "KeyJ" });
    expect(dispatchCommand(WINDOW_COMMANDS.pull)).toBe("blocked");
    expect(dispatchCommand(DISMISS_COMMAND)).toBe("handled");
    expect(overlayDismiss).toHaveBeenCalledOnce();
    expect(client.sent).toEqual([]);
  });

  it("keeps exact local navigation reachable through a focused nonblocking terminal", () => {
    const { client, node } = sheet();

    function FocusedTerminalScope() {
      useCommandScope([], {
        blocksUnhandled: false,
        priority: COMMAND_SCOPE_PRIORITY.focusedInput,
      });
      return null;
    }

    const host = mount(
      <>
        {node}
        <div className="term-host">
          <textarea aria-label="Terminal input" />
        </div>
        <FocusedTerminalScope />
      </>,
    );
    const terminalInput = host.querySelector<HTMLTextAreaElement>(".term-host textarea");
    if (!terminalInput) throw new Error("Terminal input was not rendered");
    terminalInput.focus();

    keydown({ key: "j", code: "KeyJ" });
    expect(dispatchCommand(WINDOW_COMMANDS.pull)).toBe("disabled");
    expect(client.sent).toEqual([{ kind: "toggleDock" }]);
  });

  it("dismisses only on an unmodified, non-repeating Escape", () => {
    const { client, node } = sheet();
    mount(node);

    act(() => {
      document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    });
    expect(client.sent).toEqual([{ kind: "leaveDetails", to: null }]);

    act(() => {
      document.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true, repeat: true }),
      );
      const legacyCompositionEscape = new KeyboardEvent("keydown", {
        key: "Escape",
        bubbles: true,
      });
      Object.defineProperty(legacyCompositionEscape, "keyCode", { value: 229 });
      document.dispatchEvent(legacyCompositionEscape);
    });
    expect(client.sent).toHaveLength(1);
  });
});
