import { beforeEach, describe, expect, it, vi } from "vitest";
import type {
  Change,
  EngineLogEntry,
  Patch,
  PlatformEffect,
  Settled,
} from "@/client/generated/host/commands";

const { attach, send } = vi.hoisted(() => ({ attach: vi.fn(), send: vi.fn() }));
vi.mock("@/client/doors", () => ({ attach, send }));

import { ClientMirror } from "@/client/ClientMirror";
import { detailsView, IDLE, receipt } from "@/test-support/clientFixture";

let deliver: (patch: Patch) => void;
let answer: (attached: Settled<null>) => void;

beforeEach(() => {
  attach.mockReset();
  attach.mockImplementation((onPatch: typeof deliver) => {
    deliver = onPatch;
    return new Promise((resolve) => {
      answer = resolve;
    });
  });
});

const patch = (revision: number, changes: Change[], complete = false): Patch => ({
  revision,
  complete,
  changes,
});

const logged = (at: number): EngineLogEntry => ({
  at,
  arguments: [],
  millis: 1,
  ok: true,
  git: [],
  notes: "",
  out: "",
  row: { time: "", command: "gitdash", hint: "", detail: null, gitCount: null, duration: "1ms" },
});

async function attached() {
  const patched = vi.fn();
  const effects: PlatformEffect[] = [];
  const mirror = new ClientMirror({ patched, effect: (effect) => effects.push(effect) });
  const ready = mirror.attach();
  deliver(patch(1, [{ kind: "operations", view: IDLE }], true));
  answer({ revision: 1, value: null });
  await ready;
  return { mirror, patched };
}

describe("the copy a page keeps", () => {
  it("ignores changes to a copy it was never sent", async () => {
    const mirror = new ClientMirror({ patched: () => {}, effect: () => {} });
    const ready = mirror.attach();
    deliver(patch(4, [{ kind: "receipts", changed: [receipt({ path: "/old" })], removed: [] }]));
    expect(mirror.resultFor("/old")).toBeUndefined();

    deliver(patch(5, [{ kind: "receipts", changed: [receipt({ path: "/new" })], removed: [] }], true));
    answer({ revision: 5, value: null });
    await ready;

    expect(mirror.resultFor("/new")).toEqual(receipt({ path: "/new" }));
  });

  it("gives an answer only once it shows everything behind that answer", async () => {
    const { mirror } = await attached();
    const settled = vi.fn();
    void mirror.settled({ revision: 3, value: "done" }).then(settled);

    deliver(patch(2, []));
    await Promise.resolve();
    expect(settled).not.toHaveBeenCalled();

    deliver(patch(3, [{ kind: "receipts", changed: [receipt({ path: "/a" })], removed: [] }]));
    await vi.waitFor(() => expect(settled).toHaveBeenCalledWith("done"));
    expect(mirror.resultFor("/a")).toBeDefined();
  });

  it("sends an action on the open repository with the opening it shows, and none without one", async () => {
    send.mockReset();
    const { mirror } = await attached();
    mirror.inDetails({ kind: "applyChange", action: 3, discard: false });
    deliver(patch(2, [{ kind: "details", view: detailsView("/code/a", { number: 7 }) }]));
    mirror.inDetails({ kind: "applyChange", action: 3, discard: false });
    expect(send.mock.calls).toEqual([
      [{ kind: "inDetails", opening: 7, act: { kind: "applyChange", action: 3, discard: false } }],
    ]);
  });

  it("keeps the newest log entries, and starts over when told to", async () => {
    const { mirror } = await attached();
    const log = (added: EngineLogEntry[], restarted = false): Change => ({
      kind: "engineLog",
      restarted,
      added,
      limit: 2,
    });
    deliver(patch(2, [log([logged(1), logged(2)])]));
    deliver(patch(3, [log([logged(3)])]));
    expect(mirror.engineLog.map((entry) => entry.at)).toEqual([2, 3]);

    deliver(patch(4, [log([logged(4)], true)]));
    expect(mirror.engineLog.map((entry) => entry.at)).toEqual([4]);
  });
});
