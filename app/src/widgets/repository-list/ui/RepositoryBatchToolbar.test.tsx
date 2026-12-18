/**
 * @vitest-environment happy-dom
 */

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it } from "vitest";
import type { Progress } from "@/client/generated/host/commands";
import { batchButton, drawnClient, IDLE, listingView } from "@/test-support/clientFixture";
import { RepositoryBatchToolbar } from "@/widgets/repository-list/ui/RepositoryBatchToolbar";

(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean })
  .IS_REACT_ACT_ENVIRONMENT = true;

let root: Root | null = null;

afterEach(() => {
  if (root) act(() => root?.unmount());
  root = null;
  document.body.replaceChildren();
});

const shown = listingView();
const listing = listingView({
  batch: { ...shown.batch, push: batchButton("Push", { available: false }) },
  targets: {
    selected: ["/a", "/b", "/c"],
    pushable: ["/b"],
    allVisible: [],
    allPushable: [],
    workspace: [],
  },
});

function draw(idle: boolean, progress: Progress | null = null, view = listing) {
  const client = drawnClient({ listing: view, operations: { ...IDLE, progress } });
  const host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  act(() => root?.render(<RepositoryBatchToolbar client={client} idle={idle} />));
  const button = (label: string) => {
    const found = [...host.querySelectorAll("button")].find((b) => b.textContent === label);
    if (!found) throw new Error(`No button says ${label}`);
    return found;
  };
  return { client, host, button };
}

describe("the batch toolbar", () => {
  it("sends the displayed generation without choosing paths", () => {
    const { client, button } = draw(true, null, listingView({ targets: listing.targets }));
    act(() => button("Fetch (1)").click());
    act(() => button("Push (1)").click());
    act(() => button("Sync (1)").click());
    act(() => button("Pull (1)").click());

    expect(client.sent).toEqual([
      { kind: "fetchSelection", generation: 1 },
      { kind: "batch", command: "application.push", generation: 1 },
      { kind: "batch", command: "application.save-or-sync", generation: 1 },
      { kind: "batch", command: "application.pull", generation: 1 },
    ]);
  });

  it("presses nothing that is not available, and nothing at all while work runs", () => {
    const free = draw(true);
    expect(free.button("Push").disabled).toBe(true);
    expect(free.button("Pull (1)").disabled).toBe(false);
    act(() => root?.unmount());
    const busy = draw(false);
    expect(busy.button("Pull (1)").disabled).toBe(true);
    expect(busy.host.querySelector<HTMLInputElement>('input[type="checkbox"]')?.disabled).toBe(
      true,
    );
  });

  it("keeps one status region mounted, empty when idle, and can stop what runs", () => {
    const idle = draw(true);
    expect(idle.host.querySelector('[role="status"]')?.textContent).toBe("");
    act(() => root?.unmount());

    const running = draw(false, {
      text: "Pushing 3 / 30",
      announcement: "Pushing 30 repositories",
      bar: { done: 3, total: 30 },
      stop: { label: "Stop", help: "Stop help", available: true },
    });
    expect(running.host.querySelector('[role="status"]')?.textContent).toBe(
      "Pushing 30 repositories",
    );
    expect(running.host.querySelector("progress")?.max).toBe(30);
    expect(running.host.querySelector(".footer")?.className).toBe("footer footer-busy");
    act(() => running.button("Stop").click());
    expect(running.client.sent).toEqual([{ kind: "cancelOperation" }]);
  });
});
