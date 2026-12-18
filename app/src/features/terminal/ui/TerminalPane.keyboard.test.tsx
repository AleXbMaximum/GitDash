/**
 * @vitest-environment happy-dom
 */

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

interface MockTerminalInstance {
  input: HTMLTextAreaElement | null;
  type?: (text: string) => void;
}

const xtermState = vi.hoisted(() => ({ instances: [] as MockTerminalInstance[] }));
const terminalClient = vi.hoisted(() => ({
  open: vi.fn(),
  write: vi.fn(),
  resize: vi.fn(),
  close: vi.fn(),
  detach: vi.fn(),
}));

vi.mock("@xterm/xterm", () => ({
  Terminal: class MockTerminal implements MockTerminalInstance {
    readonly cols = 80;
    readonly rows = 24;
    input: HTMLTextAreaElement | null = null;

    constructor() {
      xtermState.instances.push(this);
    }

    loadAddon(_addon: unknown) {}

    open(host: HTMLElement) {
      this.input = document.createElement("textarea");
      this.input.setAttribute("aria-label", "Terminal input");
      host.append(this.input);
    }

    focus() {
      this.input?.focus();
    }

    type?: (text: string) => void;
    onData(listener: (data: string) => void) {
      this.type = listener;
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

function mount(node: React.ReactNode): HTMLElement {
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  roots.push(root);
  act(() => root.render(node));
  return host;
}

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
  vi.clearAllMocks();
  vi.unstubAllGlobals();
});

describe("TerminalPane keyboard ownership", () => {
  it("delivers Escape to xterm before stopping it from closing Details", () => {
    mount(<TerminalPane view={VIEW} send={() => {}} />);
    const term = xtermState.instances[0];
    if (!term?.input) throw new Error("xterm input was not opened");
    const terminalEscape = vi.fn();
    const detailsEscape = vi.fn();
    term.input.addEventListener("keydown", terminalEscape);
    document.addEventListener("keydown", detailsEscape);

    act(() => {
      term.input?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    });

    document.removeEventListener("keydown", detailsEscape);
    expect(terminalEscape).toHaveBeenCalledOnce();
    expect(detailsEscape).not.toHaveBeenCalled();
  });
});

it("asks Rust to reconnect a failed native launch without opening a shell on its own", async () => {
  terminalClient.open.mockRejectedValueOnce(new Error("refused"));
  const send = vi.fn();
  const view = { ...VIEW, nativeCli: "test", canReconnect: true, mount: 3 };
  const host = mount(<TerminalPane view={view} send={send} />);
  await act(async () => {});
  const reconnect = Array.from(host.querySelectorAll("button")).find((b) => b.textContent === "Reconnect");
  act(() => reconnect!.click());
  expect(send).toHaveBeenCalledWith({ kind: "reconnectTerminal", path: view.path, mount: 3 });
  expect(terminalClient.open).toHaveBeenCalledTimes(1);
});

it("drops input while opening, after failure and after exit", async () => {
  terminalClient.open.mockRejectedValueOnce(new Error("refused"));
  const send = vi.fn();
  const host = mount(<TerminalPane view={VIEW} send={send} />);
  xtermState.instances[0]?.type?.("early");
  await act(async () => {});
  xtermState.instances[0]?.type?.("failed");
  expect(terminalClient.write).not.toHaveBeenCalled();
  const handle = { repo: VIEW.path, session: "a", generation: "b", provider: null };
  terminalClient.open.mockResolvedValueOnce(handle);
  await act(async () => host.querySelector("button")!.click());
  expect(send).toHaveBeenCalledWith({ kind: "retryTerminal", path: VIEW.path, mount: VIEW.mount });
  expect(terminalClient.open).toHaveBeenCalledTimes(1);
  await act(async () => {
    roots[0]!.render(<TerminalPane key={1} view={{ ...VIEW, mount: 1 }} send={send} />);
  });
  xtermState.instances[1]?.type?.("ok");
  expect(terminalClient.write).toHaveBeenCalledWith(handle, "ok");
  act(() => terminalClient.open.mock.calls[1]![4](""));
  xtermState.instances[1]?.type?.("late");
  expect(terminalClient.write).toHaveBeenCalledTimes(1);
});

it("detaches a late opening without reviving input or output after unmount", async () => {
  const handle = { repo: VIEW.path, session: "old", generation: "1", provider: null };
  let finish!: (h: typeof handle) => void;
  terminalClient.open.mockReturnValueOnce(new Promise((resolve) => { finish = resolve; }));
  mount(<TerminalPane view={VIEW} send={() => {}} />);
  const old = xtermState.instances[0]!;
  act(() => roots.pop()!.unmount());
  await act(async () => finish(handle));
  act(() => terminalClient.open.mock.calls[0]![4](""));
  old.type?.("ignored");
  expect(terminalClient.detach).toHaveBeenCalledWith(handle);
  expect(terminalClient.write).not.toHaveBeenCalled();
  expect(terminalClient.resize).not.toHaveBeenCalled();
});

it("does not enable input when the child exits before open returns", async () => {
  const handle = { repo: VIEW.path, session: "dead", generation: "1", provider: null };
  terminalClient.open.mockImplementationOnce(async (_repo, _cols, _rows, _provider, output) => {
    output("");
    return handle;
  });
  mount(<TerminalPane view={VIEW} send={() => {}} />);
  await act(async () => {});
  xtermState.instances[0]!.type?.("late");
  expect(terminalClient.write).not.toHaveBeenCalled();
  expect(terminalClient.resize).not.toHaveBeenCalled();
});
