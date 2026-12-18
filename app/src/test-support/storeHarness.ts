import { beforeEach, vi } from "vitest";
import { row } from "@/test-support/clientFixture";

const setBadge = vi.fn<(n: number) => Promise<void>>();

vi.mock("@/client/host/desktop", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/client/host/desktop")>()),
  hasEditor: async () => false,
  hasTerminal: async () => false,
  setBadge: (n: number) => setBadge(n),
  notify: async () => {},
}));

vi.mock("@/client/host/window", () => ({
  onFileDrop: async () => () => {},
  registerHotkey: async () => {},
  unregisterHotkey: async () => {},
}));

const { FakeClient } = await import("@/test-support/fakeClient");

/** The Rust client every store in this harness talks to. */
export const client = new FakeClient();

vi.mock("@/client/doors", () => client.doors);

const { applicationStore } = await import("@/app/composition/ApplicationStore");
export const appStore = applicationStore;
await applicationStore.client.attach();

const OPEN = row();

beforeEach(() => {
  client.reset({}, [OPEN]);
  client.open(OPEN.path);
});
