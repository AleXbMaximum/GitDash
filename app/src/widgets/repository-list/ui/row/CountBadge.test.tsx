/**
 * @vitest-environment happy-dom
 */

import { act, type ReactElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, expect, it } from "vitest";
import { badge } from "@/test-support/clientFixture";
import { RepositoryBadge } from "@/widgets/repository-list/ui/row/RowIndicators";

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

/** Mounts a count, checks it is closed, presses it, and returns the card it opens. */
function press(badge: ReactElement, drawn: string): Element {
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  roots.push(root);
  act(() => root.render(badge));
  const count = host.querySelector<HTMLButtonElement>("button.count-badge");
  expect(count?.textContent).toBe(drawn);
  expect(document.querySelector(".count-card")).toBeNull();

  act(() => count!.click());

  return document.querySelector(".count-card")!;
}

const rows = (card: Element) =>
  [...card.querySelectorAll(".count-card-row")].map((row) =>
    [...row.children].map((cell) => cell.textContent),
  );

it("opens the whole list behind a count when the count is pressed", () => {
  const longName = "feature/a-branch-name-long-enough-to-be-cut-anywhere-else";
  const card = press(
    <RepositoryBadge
      underParent={false}
      badge={badge("unpushedBranches", "2", {
        help: "2 unpushed branches. Show them",
        card: {
          title: "2 unpushed branches",
          lines: [
            { name: longName, state: "3 commits ahead of origin" },
            { name: "", state: "1 work tree without a branch name" },
          ],
          note: "Push sends only main.",
        },
      })}
    />,
    "2",
  );

  expect(card.querySelector(".change-preview-title")?.textContent).toBe("2 unpushed branches");
  expect(rows(card)).toEqual([
    [longName, "3 commits ahead of origin"],
    ["1 work tree without a branch name"],
  ]);
  expect(card.querySelector(".change-preview-footer")?.textContent).toBe("Push sends only main.");
});
