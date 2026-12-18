/**
 * @vitest-environment happy-dom
 */

// Moving between repositories inside Details. Which one comes next is Rust's answer; what
// stands in the way of going there is the sheet's.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DetailsView, Row } from "@/client/generated/host/commands";
import { configurePresentationPlatform } from "@/shared/platform/PresentationPlatform";
import { detailsView, drawnClient, row } from "@/test-support/clientFixture";
import { detailControllers } from "@/test-support/repositoryDetailFixture";
import { repositoryRequests } from "@/test-support/repositoryListFixture";
import { DetailSheet } from "@/widgets/repository-detail/ui/DetailSheet";

vi.mock("@/entities/repository/ui/BranchMenu", () => ({ BranchMenu: () => null }));
vi.mock("@/widgets/repository-detail/ui/DetailRegions", () => ({
  Dock: () => null,
  DetailRegions: () => null,
}));

(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean })
  .IS_REACT_ACT_ENVIRONMENT = true;

const roots: Root[] = [];

beforeEach(() => configurePresentationPlatform("windows"));

afterEach(() => {
  while (roots.length > 0) {
    const root = roots.pop();
    if (root) act(() => root.unmount());
  }
  document.body.replaceChildren();
  configurePresentationPlatform("other");
});

const A = row({ rel: "a" });
const B = row({ rel: "b" });
const C = row({ rel: "c" });

function open({
  target = B,
  ...over
}: Partial<DetailsView> & { target?: Row } = {}) {
  const details = detailsView(target.path, {
    previous: { path: A.path, help: "a (Ctrl+[)" },
    next: { path: C.path, help: "c (Ctrl+])" },
    ...over,
  });
  const { client, controllers } = detailControllers(
    drawnClient({
      rows: [A, target, C],
      details,
    }),
  );
  const draw = () => {
    const host = document.createElement("div");
    document.body.append(host);
    const root = createRoot(host);
    roots.push(root);
    act(() =>
      root.render(
        <DetailSheet
          details={details}
          controllers={controllers}
          requests={repositoryRequests()}
        />,
      ),
    );
    return host;
  };
  return { client, details, draw };
}

function chord(key: string) {
  act(() => {
    document.dispatchEvent(
      new KeyboardEvent("keydown", {
        key,
        bubbles: true,
        cancelable: true,
        ctrlKey: true,
      }),
    );
  });
}

const button = (host: HTMLElement, label: string) => {
  const found = [...host.querySelectorAll<HTMLButtonElement>("button")].find(
    (item) => item.getAttribute("aria-label") === label || item.textContent?.trim() === label,
  );
  if (!found) throw new Error(`${label} was not rendered`);
  return found;
};

// Rust asks first when the open file has unsaved changes (`features/file_editor/tests.rs`).
const opened = (target: Row) => ({ kind: "leaveDetails", to: target.path });

describe("stepping between repositories", () => {
  it("steps with the header controls and the bracket chords", () => {
    const { client, draw } = open();
    const host = draw();

    expect(button(host, "Next repository").title).toBe("c (Ctrl+])");
    act(() => button(host, "Next repository").click());
    chord("[");
    chord("]");
    expect(client.sent).toEqual([opened(C), opened(A), opened(C)]);
  });

  it("disables the control at an end and leaves the chord to a focused text field", () => {
    const { client, draw } = open({ previous: { path: null, help: "First in the list" } });
    const host = draw();
    expect(button(host, "Previous repository").disabled).toBe(true);
    chord("[");

    const field = document.createElement("input");
    document.body.append(field);
    field.focus();
    chord("]");
    expect(client.sent).toEqual([]);
  });
});

// Moving on after a commit is Rust's (`features/working_tree/tests.rs`).
