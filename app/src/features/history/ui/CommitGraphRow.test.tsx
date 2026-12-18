/**
 * @vitest-environment happy-dom
 */

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { DetailsAct, RefBadge } from "@/client/generated/host/commands";
import { CommitGraphRow } from "@/features/history/ui/CommitGraphRow";
import { badge, drawnRow } from "@/test-support/historyFixture";

(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean })
  .IS_REACT_ACT_ENVIRONMENT = true;

const roots: Root[] = [];

afterEach(() => {
  while (roots.length > 0) {
    const root = roots.pop();
    if (root) act(() => root.unmount());
  }
  document.body.replaceChildren();
});

function mountRow(refs: RefBadge[], moreRefs: RefBadge[] = []) {
  const toggle = vi.fn();
  const acts: DetailsAct[] = [];
  const row = drawnRow(0, {
    refs,
    moreRefs,
    moreHint: moreRefs.length
      ? `${moreRefs.length} more refs: ${moreRefs.map((ref) => ref.name).join(", ")}`
      : "",
  });
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  roots.push(root);
  act(() =>
    root.render(
      <CommitGraphRow
        row={row}
        lanes={1}
        active={false}
        detailId="detail"
        tabIndex={0}
        menu={null}
        client={{ inDetails: (done) => acts.push(done), send: vi.fn() }}
        toggle={toggle}
      />,
    ),
  );
  return { host, acts, toggleCommitDetail: toggle };
}

const inlineBadges = (host: HTMLElement) =>
  Array.from(host.querySelectorAll<HTMLElement>(".graph-desc > .graph-ref"));

describe("commit-graph ref badges", () => {
  it("shows two refs as badges without a +N chip", () => {
    const { host } = mountRow([badge("main", "local", true), badge("origin/main", "remote")]);
    expect(inlineBadges(host).map((badge) => badge.getAttribute("aria-label"))).toEqual([
      "main actions",
      "origin/main actions",
    ]);
    expect(host.querySelector(".graph-ref-more")).toBeNull();
  });

  it("keeps every collapsed ref reachable as an actionable badge", () => {
    const { host, acts, toggleCommitDetail } = mountRow([badge("main", "local", true)], [
      badge("origin/main", "remote"),
      badge("tag: v1.0.0", "tag"),
    ]);
    expect(inlineBadges(host).map((badge) => badge.getAttribute("aria-label"))).toEqual([
      "main actions",
    ]);

    const more = host.querySelector<HTMLButtonElement>(".graph-ref-more-trigger");
    expect(more?.textContent).toBe("+2");
    expect(more?.getAttribute("aria-label")).toBe("2 more refs: origin/main, tag: v1.0.0");
    act(() => more!.click());
    // Opening the card is not a click on the row.
    expect(toggleCommitDetail).not.toHaveBeenCalled();

    const card = host.querySelector<HTMLElement>(".graph-ref-more-card");
    const hidden = Array.from(card!.querySelectorAll<HTMLElement>(".graph-ref"));
    expect(hidden.map((badge) => badge.getAttribute("aria-label"))).toEqual([
      "origin/main actions",
      "tag: v1.0.0 actions",
    ]);
    expect(hidden.map((badge) => badge.className)).toEqual([
      "graph-ref graph-ref-remote",
      "graph-ref graph-ref-tag",
    ]);

    act(() => hidden[1]!.click());
    expect(card!.querySelector('[role="menu"]')).not.toBeNull();
    expect(acts).toEqual([
      { kind: "openHistoryMenu", sha: drawnRow(0).sha, reference: "tag: v1.0.0" },
    ]);
    expect(toggleCommitDetail).not.toHaveBeenCalled();
  });
});
