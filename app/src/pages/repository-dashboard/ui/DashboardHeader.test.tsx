/**
 * @vitest-environment happy-dom
 */

import { act, createRef } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it } from "vitest";
import type { DashboardControllers } from "@/pages/repository-dashboard/model/DashboardControllers";
import { DashboardHeader } from "@/pages/repository-dashboard/ui/DashboardHeader";
import { drawnClient, listingView } from "@/test-support/clientFixture";

(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT =
  true;

let root: Root | null = null;

afterEach(() => {
  if (root) act(() => root?.unmount());
  root = null;
  document.body.replaceChildren();
});

function draw() {
  const client = drawnClient();
  const controllers = {
    client,
    publishing: { phase: "idle", eligibleRepositories: [] },
  } as unknown as DashboardControllers;
  const search = createRef<HTMLInputElement>();
  const host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  /** The list as Rust has it now, which can be some keystrokes behind. */
  const show = (text: string) => {
    client.listing = listingView({ search: text });
    act(() =>
      root?.render(
        <DashboardHeader
          controllers={{ ...controllers }}
          requests={{
            addFolder: async () => {},
            chooseRestoreList: async () => {},
            exportList: async () => {},
            publishProject: () => {},
          }}
          idle
          search={search}
        />,
      ),
    );
  };
  show("");
  const type = (text: string) =>
    act(() => {
      const input = search.current!;
      // React listens to the native setter, as a keystroke would use it.
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input, text);
      input.dispatchEvent(new Event("input", { bubbles: true }));
    });
  return { client, host, show, type, text: () => search.current!.value };
}

describe("the search field", () => {
  it("never waits for the list, and an answer to an earlier key does not undo a later one", () => {
    const { client, show, type, text } = draw();
    type("g");
    type("gi");
    expect(text()).toBe("gi");
    expect(client.sent).toEqual([
      { kind: "setSearch", text: "g" },
      { kind: "setSearch", text: "gi" },
    ]);

    show("g");
    expect(text(), "the answer to the first key").toBe("gi");
    type("git");
    show("gi");
    show("git");
    expect(text()).toBe("git");
  });

  it("follows a search that was changed elsewhere, and clears", () => {
    const { client, host, show, type, text } = draw();
    type("git");
    show("git");
    show("");
    expect(text(), "showing one workspace clears the search").toBe("");

    type("x");
    show("x");
    act(() => host.querySelector<HTMLButtonElement>('[aria-label="Clear search"]')?.click());
    expect(text()).toBe("");
    expect(client.sent.at(-1)).toEqual({ kind: "setSearch", text: "" });
  });
});

describe("the settings menu's remote checks", () => {
  it("shows what Rust says and asks for the choice by its value", () => {
    const { client, host, show } = draw();
    const menuItem = (text: string) =>
      [...document.querySelectorAll<HTMLElement>('[role^="menuitem"]')].find((item) =>
        item.textContent?.includes(text),
      )!;
    const open = () =>
      act(() => host.querySelector<HTMLButtonElement>('[title*="Checks help"]')!.click());

    for (const [label, item] of [
      ["Check remotes — Off", "Every 15 minutes"],
      ["When there's something new — fetch", "Fetch and pull it"],
    ] as const) {
      open();
      act(() => menuItem(label).click());
      act(() => menuItem(item).click());
      show("");
    }
    expect(client.sent).toEqual([
      { kind: "setCheckInterval", seconds: 900 },
      { kind: "setAutoPull", on: true },
    ]);
  });
});
