/**
 * @vitest-environment happy-dom
 */

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

interface MockTerminalInstance {
  options: { theme?: Record<string, string | undefined> };
}

const xtermState = vi.hoisted(() => ({ instances: [] as MockTerminalInstance[] }));
const terminalClient = vi.hoisted(() => ({
  open: vi.fn(),
  write: vi.fn(),
  resize: vi.fn(),
  close: vi.fn(),
}));

vi.mock("@xterm/xterm", () => ({
  Terminal: class MockTerminal implements MockTerminalInstance {
    readonly cols = 80;
    readonly rows = 24;
    options: { theme?: Record<string, string | undefined> };

    constructor(options: { theme?: Record<string, string | undefined> }) {
      this.options = { ...options };
      xtermState.instances.push(this);
    }

    loadAddon(_addon: unknown) {}
    open(_host: HTMLElement) {}
    focus() {}
    onData(_listener: (data: string) => void) {
      return { dispose: vi.fn() };
    }
    write(_text: string) {}
    dispose() {}
  },
}));

vi.mock("@xterm/addon-fit", () => ({
  FitAddon: class MockFitAddon {
    fit() {}
  },
}));

vi.mock("@/client/terminal", () => terminalClient);

import type { TerminalView } from "@/client/generated/host/commands";
import { TerminalPane } from "@/features/terminal/ui/TerminalPane";

(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean })
  .IS_REACT_ACT_ENVIRONMENT = true;

const VIEW: TerminalView = {
  path: "/code/project",
  mount: 0,
  nativeCli: null,
  canReconnect: false,
  wording: {
    title: "Terminal",
    exitedTitle: "Terminal",
    suffix: "project",
    exitedLine: "[exited]",
    endTitle: "End",
  },
};

const roots: Root[] = [];

const paint = (tokens: Record<string, string>) => {
  for (const [name, value] of Object.entries(tokens)) {
    document.documentElement.style.setProperty(name, value);
  }
};

beforeEach(() => {
  xtermState.instances.length = 0;
  terminalClient.open.mockReturnValue(new Promise<string | null>(() => {}));
  terminalClient.write.mockResolvedValue(undefined);
  terminalClient.resize.mockResolvedValue(undefined);
  terminalClient.close.mockResolvedValue(undefined);
  vi.stubGlobal(
    "ResizeObserver",
    class ResizeObserverMock {
      observe() {}
      disconnect() {}
    },
  );
});

afterEach(() => {
  while (roots.length > 0) {
    const root = roots.pop();
    if (root) act(() => root.unmount());
  }
  document.body.replaceChildren();
  document.documentElement.removeAttribute("style");
  vi.clearAllMocks();
  vi.unstubAllGlobals();
});

function mountPane() {
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  roots.push(root);
  act(() => root.render(<TerminalPane view={VIEW} send={() => {}} />));
}

describe("TerminalPane colours", () => {
  it("reads the dark theme tokens from CSS on mount", () => {
    paint({
      "--code-bg": "#111113",
      "--text-1": "#f5f5f7",
      "--accent": "#0a84ff",
      "--accent-soft": "rgba(10, 132, 255, 0.22)",
    });
    mountPane();
    const term = xtermState.instances[0]!;
    expect(term.options.theme).toEqual({
      background: "#111113",
      foreground: "#f5f5f7",
      cursor: "#0a84ff",
      selectionBackground: "rgba(10, 132, 255, 0.22)",
    });
  });
});
