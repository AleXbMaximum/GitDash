/**
 * @vitest-environment happy-dom
 */

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it } from "vitest";
import type { FilterBar } from "@/client/generated/host/commands";
import { drawnClient, listingView } from "@/test-support/clientFixture";
import { RepositoryFilterBar } from "@/widgets/repository-list/ui/RepositoryFilterBar";

(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean })
  .IS_REACT_ACT_ENVIRONMENT = true;

let root: Root | null = null;

afterEach(() => {
  if (root) act(() => root?.unmount());
  root = null;
  document.body.replaceChildren();
});

function draw(filter: Partial<FilterBar> = {}) {
  const shown = listingView();
  const client = drawnClient({ listing: { ...shown, filter: { ...shown.filter, ...filter } } });
  const host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  act(() => root?.render(<RepositoryFilterBar client={client} idle={false} />));
  return { client, host };
}

describe("repository layout selector", () => {
  it("exposes visible, pressed List/Cards buttons while repository work is busy", () => {
    const { client, host } = draw();
    const group = host.querySelector('[role="group"][aria-label="Repository layout"]');
    const buttons = [...(group?.querySelectorAll("button") ?? [])];

    expect(buttons.map((button) => button.textContent)).toEqual(["List", "Cards"]);
    expect(buttons.map((button) => button.getAttribute("aria-pressed"))).toEqual([
      "true",
      "false",
    ]);
    expect(buttons.every((button) => !button.disabled)).toBe(true);

    act(() => buttons[1]?.click());
    expect(client.sent).toEqual([{ kind: "setLayout", layout: "cards" }]);
  });
});

describe("status filters", () => {
  it.each([true, false])("keeps the pin switch independent of multi-select (on=%s)", (on) => {
    const { client, host } = draw({ keepPinned: on, pinnedCount: 4, filtered: true });
    const pin = host.querySelector<HTMLButtonElement>(".filter-pinned")!;
    expect(pin.textContent).toBe("4");
    expect(pin.getAttribute("aria-pressed")).toBe(String(on));
    act(() => {
      pin.dispatchEvent(new MouseEvent("click", { bubbles: true, ctrlKey: true }));
    });
    expect(client.sent).toEqual([{ kind: "keepPinned", on: !on }]);
  });

  it("keeps the four primary filters visible at zero and forwards click modifiers", () => {
    const { client, host } = draw();
    const chips = [...host.querySelectorAll<HTMLButtonElement>("[data-status-filter]")];
    expect(chips.map((chip) => chip.textContent)).toEqual(["↓ Pull0", "↑ Push0", "Edits1", "Issues0"]);
    expect(chips.every((chip) => chip.getAttribute("aria-pressed") === "false")).toBe(true);
    expect(host.querySelector(".filter-clear")).toBeNull();
    act(() => {
      chips[0]?.click();
      chips[1]?.dispatchEvent(new MouseEvent("click", { bubbles: true, ctrlKey: true }));
      chips[2]?.dispatchEvent(new MouseEvent("click", { bubbles: true, metaKey: true }));
    });
    expect(client.sent).toEqual([
      { kind: "toggleStatus", status: "behind", additive: false },
      { kind: "toggleStatus", status: "ahead", additive: true },
      { kind: "toggleStatus", status: "dirty", additive: true },
    ]);
  });

  it("combines menu and primary filters and clears statuses separately from search", () => {
    const filter = listingView().filter;
    const { host, client } = draw({
      filtered: true,
      statuses: filter.statuses.map((choice) => ({ ...choice, chosen: choice.id === "dirty" })),
      moreStatuses: filter.moreStatuses.map((choice) => ({ ...choice, chosen: choice.id === "stash" })),
    });
    expect(host.querySelector('[data-status-filter="dirty"]')?.getAttribute("aria-pressed")).toBe("true");
    const menu = host.querySelector<HTMLButtonElement>(".filter-more")!;
    expect(menu.title).toContain("Stashes");
    act(() => menu.click());
    const items = [...host.querySelectorAll<HTMLButtonElement>('[role="menuitemcheckbox"]')];
    expect(items.map((item) => item.textContent)).toEqual(["Other branches (1)", "Stashes (0)", "Diverged (0)"]);
    expect(items[1]?.getAttribute("aria-checked")).toBe("true");
    act(() => {
      items[2]?.dispatchEvent(new MouseEvent("click", { bubbles: true, ctrlKey: true }));
      host.querySelector<HTMLButtonElement>(".filter-clear")?.click();
    });
    expect(client.sent).toEqual([
      { kind: "toggleStatus", status: "diverged", additive: true },
      { kind: "clearStatuses" },
    ]);
  });

  it("offers the hidden repositories only while there are any", () => {
    expect(draw().host.querySelector(".filter-hidden")).toBeNull();
    act(() => root?.unmount());

    const { client, host } = draw({
      hidden: { label: "2 hidden", help: "Show them", showing: false },
    });
    act(() => host.querySelector<HTMLButtonElement>(".filter-hidden")?.click());
    expect(client.sent).toEqual([{ kind: "showHidden", on: true }]);
  });
});
