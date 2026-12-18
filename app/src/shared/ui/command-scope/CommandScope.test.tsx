/**
 * @vitest-environment happy-dom
 */

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  COMMAND_SCOPE_PRIORITY,
  commandScopeDepth,
  dispatchCommand,
  useCommandScope,
} from "@/shared/ui/command-scope/CommandScope";

(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean })
  .IS_REACT_ACT_ENVIRONMENT = true;

const roots: Root[] = [];

function mount(node: React.ReactNode): void {
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  roots.push(root);
  act(() => root.render(node));
}

afterEach(() => {
  while (roots.length > 0) {
    const root = roots.pop();
    if (root) act(() => root.unmount());
  }
  document.body.replaceChildren();
  expect(commandScopeDepth()).toBe(0);
});

describe("command scopes", () => {
  it("lets the top surface own a command without calling the surface below", () => {
    const lower = vi.fn();
    const upper = vi.fn();

    function Lower({ children }: { children: React.ReactNode }) {
      useCommandScope([{ id: "application.push", run: lower }]);
      return children;
    }
    function Upper() {
      useCommandScope([{ id: "application.push", run: upper }], {
        blocksUnhandled: true,
        priority: COMMAND_SCOPE_PRIORITY.overlay,
      });
      return null;
    }

    mount(
      <Lower>
        <Upper />
      </Lower>,
    );

    expect(dispatchCommand("application.push")).toBe("handled");
    expect(upper).toHaveBeenCalledOnce();
    expect(lower).not.toHaveBeenCalled();
  });

  it("blocks an unowned command instead of leaking through a modal", () => {
    const lower = vi.fn();

    function Lower({ children }: { children: React.ReactNode }) {
      useCommandScope([{ id: "application.pull", run: lower }]);
      return children;
    }
    function Modal() {
      useCommandScope([], {
        blocksUnhandled: true,
        priority: COMMAND_SCOPE_PRIORITY.overlay,
      });
      return null;
    }

    mount(
      <Lower>
        <Modal />
      </Lower>,
    );

    expect(dispatchCommand("application.pull")).toBe("blocked");
    expect(lower).not.toHaveBeenCalled();
  });

  it("consumes a disabled top command instead of trying a lower handler", () => {
    const lower = vi.fn();
    const upper = vi.fn();

    function Lower({ children }: { children: React.ReactNode }) {
      useCommandScope([{ id: "application.save-or-sync", run: lower }]);
      return children;
    }
    function Upper() {
      useCommandScope(
        [{ id: "application.save-or-sync", run: upper, enabled: () => false }],
        { priority: COMMAND_SCOPE_PRIORITY.overlay },
      );
      return null;
    }

    mount(
      <Lower>
        <Upper />
      </Lower>,
    );

    expect(dispatchCommand("application.save-or-sync")).toBe("disabled");
    expect(upper).not.toHaveBeenCalled();
    expect(lower).not.toHaveBeenCalled();
  });

  it("keeps a lower local scope reachable through a nonblocking focused surface", () => {
    let sheetIsTop = () => false;
    let sheetIsReachable = () => false;

    function Sheet({ children }: { children: React.ReactNode }) {
      const scope = useCommandScope([], {
        blocksUnhandled: true,
        priority: COMMAND_SCOPE_PRIORITY.sheet,
      });
      sheetIsTop = scope.isTop;
      sheetIsReachable = scope.isReachable;
      return children;
    }

    function FocusedInput() {
      useCommandScope([], {
        blocksUnhandled: false,
        priority: COMMAND_SCOPE_PRIORITY.focusedInput,
      });
      return null;
    }

    mount(
      <Sheet>
        <FocusedInput />
      </Sheet>,
    );

    expect(sheetIsTop()).toBe(false);
    expect(sheetIsReachable()).toBe(true);
  });
});
