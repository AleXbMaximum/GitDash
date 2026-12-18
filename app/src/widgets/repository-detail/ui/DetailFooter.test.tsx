/**
 * @vitest-environment happy-dom
 */

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { DetailsView, Exit, Receipt, Row } from "@/client/generated/host/commands";
import {
  detailsView,
  drawnClient,
  frame,
  frameTransfer,
  receipt,
  row,
} from "@/test-support/clientFixture";
import { detailControllers } from "@/test-support/repositoryDetailFixture";
import { repositoryRequests } from "@/test-support/repositoryListFixture";
import { DetailFooter } from "@/widgets/repository-detail/ui/DetailFooter";

(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT =
  true;

let root: Root | null = null;

afterEach(() => {
  if (root) act(() => root?.unmount());
  root = null;
  document.body.replaceChildren();
});

const target = row();

function draw({
  details = {},
  shown = {},
  result = null,
  idle = true,
}: {
  details?: Partial<DetailsView>;
  shown?: Partial<Row>;
  result?: Receipt | null;
  idle?: boolean;
}) {
  const { controllers, client } = detailControllers(
    drawnClient({ rows: [row(shown)] }),
  );
  const requests = repositoryRequests();
  const host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  act(() =>
    root?.render(
      <DetailFooter
        details={detailsView(target.path, { receipt: result, ...details })}
        idle={idle}
        controllers={controllers}
        requests={requests}
        onClose={vi.fn()}
      />,
    ),
  );
  const button = (label: string) =>
    [...host.querySelectorAll("button")].find((b) => b.textContent?.trim() === label);
  return { host, button, client, requests };
}

const exit = (over: Partial<Exit> = {}): DetailsView["frame"]["actions"] => ({
  kind: "exit",
  title: "History diverged · ↑21 local · ↓1 remote",
  explanation: "Pull cannot fast-forward",
  solution: "Merge or Rebase, then Push",
  accessibleName: "History diverged",
  action: { id: "resolve", label: "Resolve…", help: "Resolve help" },
  ...over,
});

describe("the Details footer", () => {
  it("replaces the transfer buttons with the reason and the one way on", () => {
    const { host, button, client } = draw({ details: { frame: frame({ actions: exit() }) } });

    expect(host.querySelector('[role="group"][aria-label="History diverged"]')).not.toBeNull();
    expect(host.textContent).toContain("History diverged · ↑21 local · ↓1 remote");
    expect(host.textContent).toContain("Merge or Rebase, then Push");
    for (const label of ["Pull", "Sync", "Push"]) expect(button(label)).toBeUndefined();
    act(() => button("Resolve…")?.click());
    expect(client.sent).toEqual([{ kind: "resolve", path: target.path }]);
  });

  it("states the reason alone where nothing can be done here", () => {
    const actions = exit({ title: "submodule", solution: null, action: null });
    const { host } = draw({ details: { frame: frame({ actions }) } });
    expect(host.textContent).toContain("submodule");
    expect(host.querySelector(".detail-exit-action")).toBeNull();
  });

  it("counts what a push would send and holds every verb while work runs", () => {
    const actions = frameTransfer({ canPush: true, toPush: 2 });
    const free = draw({ details: { frame: frame({ actions }) } });
    act(() => free.button("Push (2)")?.click());
    expect(free.client.sent).toEqual([{ kind: "detailTransfer", generation: 1, command: "application.push", opening: expect.any(Number) }]);
    act(() => root?.unmount());

    const busy = draw({ details: { frame: frame({ actions }) }, idle: false });
    for (const label of ["Pull", "Sync", "Push (2)"]) {
      expect(busy.button(label)?.disabled).toBe(true);
    }
  });

  it("offers the act a receipt points to, and signing in only for an account of its own", () => {
    const result = receipt({
      status: "failed",
      tone: "failed",
      message: "Authentication failed",
      gitSays: "fatal: Authentication failed",
      act: { act: "signIn", label: "Sign in…" },
    });
    const known = draw({ result, shown: { signIn: "github.com/owner" } });
    expect(known.host.querySelector('[role="status"]')?.textContent).toBe(result.message);
    act(() => known.host.querySelector<HTMLButtonElement>(".result-more")?.click());
    act(() => known.button("Sign in…")?.click());
    expect(known.client.sent).toContainEqual({ kind: "signIn", account: "github.com/owner" });
    act(() => root?.unmount());

    const unknown = draw({ result });
    act(() => unknown.host.querySelector<HTMLButtonElement>(".result-more")?.click());
    expect(unknown.host.textContent).toContain("What git said");
    expect(unknown.button("Sign in…")).toBeUndefined();
  });
});
