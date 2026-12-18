/**
 * @vitest-environment happy-dom
 */

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ContextMenu, Menu, MenuItem, SubMenu } from "@/shared/ui/menu/Menu";

(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean })
  .IS_REACT_ACT_ENVIRONMENT = true;

const roots: Root[] = [];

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

function press(
  target: EventTarget,
  key: string,
  init: KeyboardEventInit = {},
): void {
  act(() => {
    target.dispatchEvent(
      new KeyboardEvent("keydown", {
        key,
        bubbles: true,
        cancelable: true,
        ...init,
      }),
    );
  });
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

describe("Menu keyboard interaction", () => {
  it("focuses on open, wraps arrows, skips disabled items, and activates Enter", () => {
    const first = vi.fn();
    const last = vi.fn();
    const host = mount(
      <Menu trigger="Actions">
        <MenuItem onClick={first}>First</MenuItem>
        <MenuItem disabled>Unavailable</MenuItem>
        <MenuItem onClick={last}>Last</MenuItem>
      </Menu>,
    );
    const trigger = host.querySelector<HTMLButtonElement>('button[aria-haspopup="menu"]');
    if (!trigger) throw new Error("Menu trigger was not rendered");
    trigger.focus();

    press(trigger, "ArrowDown");
    expect(host.querySelector('[role="menu"]')).not.toBeNull();
    expect(document.activeElement?.textContent).toContain("First");

    press(document.activeElement!, "ArrowDown");
    expect(document.activeElement?.textContent).toContain("Last");
    press(document.activeElement!, "ArrowDown");
    expect(document.activeElement?.textContent).toContain("First");
    press(document.activeElement!, "End");
    expect(document.activeElement?.textContent).toContain("Last");
    press(document.activeElement!, "Home");
    expect(document.activeElement?.textContent).toContain("First");

    press(document.activeElement!, "Enter");
    expect(first).toHaveBeenCalledTimes(1);
    expect(last).not.toHaveBeenCalled();
    expect(host.querySelector('[role="menu"]')).toBeNull();
    expect(document.activeElement).toBe(trigger);
  });

  it("opens from ArrowUp at the last item and exposes checkable menu semantics", () => {
    const host = mount(
      <Menu trigger="Sort">
        <MenuItem checked={false}>Name</MenuItem>
        <MenuItem checked>Activity</MenuItem>
      </Menu>,
    );
    const trigger = host.querySelector<HTMLButtonElement>('button[aria-haspopup="menu"]');
    if (!trigger) throw new Error("Menu trigger was not rendered");

    press(trigger, "ArrowUp");
    expect(document.activeElement?.textContent).toContain("Activity");
    const items = host.querySelectorAll('[role="menuitemcheckbox"]');
    expect(items).toHaveLength(2);
    expect(items[0]?.getAttribute("aria-checked")).toBe("false");
    expect(items[1]?.getAttribute("aria-checked")).toBe("true");
  });

  it("ignores modified or repeated activation and closes without trapping Tab", () => {
    const choose = vi.fn();
    const host = mount(
      <Menu trigger="Options">
        <MenuItem keepOpen onClick={choose}>
          Toggle option
        </MenuItem>
      </Menu>,
    );
    const trigger = host.querySelector<HTMLButtonElement>('button[aria-haspopup="menu"]');
    if (!trigger) throw new Error("Menu trigger was not rendered");

    press(trigger, "Enter", { repeat: true });
    press(trigger, "Enter", { metaKey: true });
    expect(host.querySelector('[role="menu"]')).toBeNull();

    press(trigger, "Enter");
    const item = document.activeElement as HTMLButtonElement;
    press(item, "Enter", { repeat: true });
    press(item, " ", { metaKey: true });
    expect(choose).not.toHaveBeenCalled();

    press(item, " ");
    expect(choose).toHaveBeenCalledTimes(1);
    expect(host.querySelector('[role="menu"]')).not.toBeNull();
    press(item, "Tab");
    expect(host.querySelector('[role="menu"]')).toBeNull();
  });

  it("closes only the submenu on the first Escape and restores each trigger in turn", () => {
    const host = mount(
      <Menu trigger="Repository actions">
        <SubMenu label="Pull with">
          <MenuItem>Merge</MenuItem>
          <MenuItem>Rebase</MenuItem>
        </SubMenu>
        <MenuItem>Fetch</MenuItem>
      </Menu>,
    );
    const rootTrigger = host.querySelector<HTMLButtonElement>('button[aria-haspopup="menu"]');
    if (!rootTrigger) throw new Error("Root menu trigger was not rendered");

    press(rootTrigger, "ArrowDown");
    const submenuTrigger = document.activeElement as HTMLButtonElement;
    expect(submenuTrigger.textContent).toContain("Pull with");
    press(submenuTrigger, "ArrowRight");
    expect(host.querySelectorAll('[role="menu"]')).toHaveLength(2);
    expect(document.activeElement?.textContent).toContain("Merge");

    const fellThrough = vi.fn();
    document.addEventListener("keydown", fellThrough);
    press(document, "Escape");
    expect(host.querySelectorAll('[role="menu"]')).toHaveLength(1);
    expect(document.activeElement).toBe(submenuTrigger);
    expect(fellThrough).not.toHaveBeenCalled();

    press(document, "Escape");
    expect(host.querySelector('[role="menu"]')).toBeNull();
    expect(document.activeElement).toBe(rootTrigger);
    expect(fellThrough).not.toHaveBeenCalled();
    document.removeEventListener("keydown", fellThrough);
  });
});

describe("ContextMenu keyboard interaction", () => {
  it("opens with Shift+F10, focuses its first item, and returns focus on Escape", () => {
    const targetKeyDown = vi.fn();
    const host = mount(
      <ContextMenu
        targetProps={{
          tabIndex: 0,
          role: "button",
          "aria-label": "Repository row",
          onKeyDown: targetKeyDown,
        }}
        menu={<MenuItem>Open details</MenuItem>}
      >
        Repository
      </ContextMenu>,
    );
    const target = host.querySelector<HTMLElement>('[aria-label="Repository row"]');
    if (!target) throw new Error("Context menu target was not rendered");
    target.focus();

    press(target, "F10", { shiftKey: true });
    expect(targetKeyDown).toHaveBeenCalledTimes(1);
    expect(host.querySelector('[role="menu"]')).not.toBeNull();
    expect(document.activeElement?.textContent).toContain("Open details");

    press(document, "Escape");
    expect(host.querySelector('[role="menu"]')).toBeNull();
    expect(document.activeElement).toBe(target);
  });

  it("opens from a nested focus target and returns focus there with the ContextMenu key", () => {
    const host = mount(
      <ContextMenu menu={<MenuItem>Inspect</MenuItem>}>
        <button type="button">Change row</button>
      </ContextMenu>,
    );
    const nestedTarget = host.querySelector<HTMLButtonElement>("button");
    if (!nestedTarget) throw new Error("Nested context target was not rendered");
    nestedTarget.focus();
    press(nestedTarget, "ContextMenu", { repeat: true });
    expect(host.querySelector('[role="menu"]')).toBeNull();
    press(nestedTarget, "ContextMenu");
    expect(host.querySelector('[role="menu"]')).not.toBeNull();
    expect(document.activeElement?.textContent).toContain("Inspect");

    press(document, "Escape");
    expect(host.querySelector('[role="menu"]')).toBeNull();
    expect(document.activeElement).toBe(nestedTarget);
  });

  it("opens an open-on-click wrapper with plain Enter or Space", () => {
    const host = mount(
      <ContextMenu
        openOnClick
        targetProps={{ tabIndex: 0, role: "button", "aria-label": "Reference" }}
        menu={<MenuItem>Reference actions</MenuItem>}
      >
        feature/input
      </ContextMenu>,
    );
    const target = host.querySelector<HTMLElement>('[aria-label="Reference"]');
    if (!target) throw new Error("Open-on-click target was not rendered");
    target.focus();

    press(target, "Enter", { shiftKey: true });
    expect(host.querySelector('[role="menu"]')).toBeNull();
    press(target, "Enter");
    expect(host.querySelector('[role="menu"]')).not.toBeNull();
    press(document, "Escape");
    expect(document.activeElement).toBe(target);

    press(target, " ");
    expect(host.querySelector('[role="menu"]')).not.toBeNull();
  });
});
