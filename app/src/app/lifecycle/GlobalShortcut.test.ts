import { beforeEach, describe, expect, it, vi } from "vitest";
import { GlobalShortcut } from "@/app/lifecycle/GlobalShortcut";

const host = vi.hoisted(() => ({
  calls: [] as string[],
  registered: null as ((visible: boolean) => void) | null,
  refusal: null as string | null,
  wait: async () => {},
}));

vi.mock("@/client/host/window", () => ({
  registerHotkey: async (toggled: (visible: boolean) => void) => {
    host.calls.push("register");
    await host.wait();
    if (host.refusal !== null) throw new Error(host.refusal);
    host.registered = toggled;
  },
  unregisterHotkey: async () => {
    host.calls.push("unregister");
    await host.wait();
    host.registered = null;
  },
}));

const settled = () => new Promise((resolve) => setTimeout(resolve));

function followed() {
  const runtime = { toggled: vi.fn(), report: vi.fn() };
  return { runtime, shortcut: new GlobalShortcut(runtime) };
}

describe("the shortcut that works from any app", () => {
  beforeEach(() => {
    host.calls = [];
    host.registered = null;
    host.refusal = null;
    host.wait = async () => {};
  });

  it("replaces a registration left by the page before a reload", async () => {
    const { runtime, shortcut } = followed();
    shortcut.follow(true);
    await settled();
    expect(host.calls).toEqual(["unregister", "register"]);
    expect(runtime.report).toHaveBeenCalledExactlyOnceWith(null);

    host.registered?.(true);
    expect(runtime.toggled).toHaveBeenCalledWith(true);
  });

  it("asks nothing again while the preference stays as it was", async () => {
    const { shortcut } = followed();
    shortcut.follow(true);
    shortcut.follow(true);
    await settled();
    expect(host.calls).toHaveLength(2);
  });

  it("ends as the last change asked, however fast the changes came", async () => {
    host.wait = settled as () => Promise<void>;
    const { shortcut } = followed();
    for (const on of [true, false, true, false]) shortcut.follow(on);
    for (let turn = 0; turn < 8; turn += 1) await settled();
    expect(host.registered).toBeNull();
    expect(host.calls.at(-1)).toBe("unregister");
  });

  it("reports why it could not be registered", async () => {
    host.refusal = "taken by another app";
    const { runtime, shortcut } = followed();
    shortcut.follow(true);
    await settled();
    expect(runtime.report).toHaveBeenCalledExactlyOnceWith("taken by another app");
  });
});
