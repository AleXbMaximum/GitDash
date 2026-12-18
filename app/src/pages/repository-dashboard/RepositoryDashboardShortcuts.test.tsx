/**
 * @vitest-environment happy-dom
 */

import { act, useSyncExternalStore } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { client, appStore as applicationStore } from "@/test-support/storeHarness";
import { dashboardControllers } from "@/app/bootstrap/ApplicationRoot";
import {
  WINDOW_COMMANDS,
  type DialogContent,
  type PlanView,
} from "@/client/generated/host/commands";
import {
  dashboardCommandForKeyboardEvent,
  RepositoryDashboardPage,
} from "@/pages/repository-dashboard/RepositoryDashboardPage";
import { configurePresentationPlatform } from "@/shared/platform/PresentationPlatform";
import { toAct, toClose } from "@/test-support/countdowns";
import { row } from "@/test-support/clientFixture";

(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean })
  .IS_REACT_ACT_ENVIRONMENT = true;

let root: Root | null = null;
let host: HTMLElement | null = null;

function key(keyValue: string, shiftKey = false): KeyboardEvent {
  return new KeyboardEvent("keydown", {
    key: keyValue,
    shiftKey,
    ctrlKey: true,
    bubbles: true,
    cancelable: true,
  });
}

const selected = row({ rel: "selected" });
const unselected = row({ rel: "unselected" });

const AUTO_STASH_QUESTION = {
  kind: "confirm" as const,
  confirmation: {
    title: "Turn on auto stash?",
    message: "It stashes and restores your changes.",
    actions: [{ label: "Turn on", danger: false }],
    noDefault: false,
    dismiss: "Cancel",
  },
};

function Page() {
  useSyncExternalStore(applicationStore.subscribe, applicationStore.getSnapshot);
  return <RepositoryDashboardPage controllers={dashboardControllers} />;
}

function mountDashboard(): HTMLElement {
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  act(() => root?.render(<Page />));
  return host;
}

const dialogs = () => document.querySelectorAll('[role="alertdialog"]');

beforeEach(() => {
  configurePresentationPlatform("windows");
  client.open(null);
  client.list([selected, unselected]);
  client.showListing({
    batchGeneration: 42,
    batchCommands: [
      { command: "application.push", scope: "pushable", available: true, reason: null },
      { command: "application.push-all-visible", scope: "allPushable", available: true, reason: null },
      { command: "application.save-or-sync", scope: "selected", available: true, reason: null },
    ],
    targets: {
      selected: [selected.path],
      pushable: [selected.path],
      allVisible: [selected.path, unselected.path],
      allPushable: [selected.path, unselected.path],
      workspace: [],
    },
  });
  client.sent.length = 0;
});

afterEach(() => {
  if (root) act(() => root?.unmount());
  root = null;
  host = null;
  document.body.replaceChildren();
  configurePresentationPlatform("other");
  vi.restoreAllMocks();
});

describe("dashboard semantic shortcuts", () => {
  it("maps exact DOM chords to their semantic ids", () => {
    expect(dashboardCommandForKeyboardEvent(key("p"))).toBe(WINDOW_COMMANDS.push);
    expect(dashboardCommandForKeyboardEvent(key("P", true))).toBe(
      WINDOW_COMMANDS.pushAllVisible,
    );
    expect(
      dashboardCommandForKeyboardEvent(
        new KeyboardEvent("keydown", {
          key: "p",
          ctrlKey: true,
          altKey: true,
        }),
      ),
    ).toBeNull();
    expect(dashboardCommandForKeyboardEvent(key("Enter"))).toBeNull();
  });

  it("sends the command with its drawn generation", () => {
    mountDashboard();
    act(() => void document.dispatchEvent(key("p")));
    act(() => void document.dispatchEvent(key("P", true)));
    act(() => void document.dispatchEvent(key("s")));

    expect(client.sent).toEqual([
      { kind: "batch", command: "application.push", generation: 42 },
      { kind: "batch", command: "application.push-all-visible", generation: 42 },
      { kind: "batch", command: "application.save-or-sync", generation: 42 },
    ]);
  });

  it("does nothing where Rust named no targets", () => {
    client.showListing({
      batchCommands: [],
      targets: {
        selected: [],
        pushable: [],
        allVisible: [],
        allPushable: [],
        workspace: [],
      },
    });
    mountDashboard();
    act(() => void document.dispatchEvent(key("p")));
    expect(client.sent).toEqual([]);
  });

  it("asks Rust to select all and none", () => {
    mountDashboard();
    act(() => void document.dispatchEvent(key("a")));
    act(() => void document.dispatchEvent(key("A", true)));
    expect(client.sent).toEqual([
      { kind: "selectVisible", on: true },
      { kind: "selectVisible", on: false },
    ]);
  });

  it("does not let a dashboard mutation pass through an open dialog or Details", () => {
    mountDashboard();

    act(() => client.showDialog("autoStash", AUTO_STASH_QUESTION));
    expect(dialogs()).toHaveLength(1);
    act(() => void document.dispatchEvent(key("P", true)));

    act(() => client.showDialog(null));
    act(() => client.open(selected.path));
    act(() => void document.dispatchEvent(key("P", true)));
    expect(client.sent).toEqual([]);
  });

  it("leaves mutation shortcuts with the focused editor and suppresses them while scanning", () => {
    const mounted = mountDashboard();
    const search = mounted.querySelector<HTMLInputElement>(".search input")!;

    act(() => {
      search.focus();
      search.dispatchEvent(key("p"));
    });
    act(() => {
      search.blur();
      client.showCatalog({ scanning: true });
    });
    act(() => void document.dispatchEvent(key("p")));
    expect(client.sent).toEqual([]);
  });
});

describe("a dialog that Rust wrote", () => {
  const button = (label: string) =>
    [...document.querySelectorAll("button")].find((b) => b.textContent?.trim() === label)!;

  it("answers by its number, once, without also closing it", () => {
    mountDashboard();
    act(() => client.showDialog("autoStash", AUTO_STASH_QUESTION));
    act(() => button("Turn on").click());
    expect(client.sent).toEqual([
      { kind: "answerDialog", number: expect.any(Number), attempt: expect.any(Number), texts: [], choice: 0 },
    ]);
  });

  it("sends the text of a prompt, and only closes when it is dismissed", () => {
    mountDashboard();
    const prompt = (number: string) => ({
      kind: "prompt" as const,
      prompt: {
        title: `New workspace ${number}`,
        message: "Give it a name.",
        fields: [{ label: null, placeholder: "name", initial: "Mine", required: true }],
        actions: [{ label: "Create", hint: null, disabled: false }],
      },
    });
    act(() => client.showDialog("newWorkspace", prompt("one")));
    act(() => button("Create").click());
    act(() => client.showDialog("newWorkspace", prompt("two")));
    act(() => button("Cancel").click());

    expect(client.sent).toEqual([
      { kind: "answerDialog", number: expect.any(Number), attempt: expect.any(Number), texts: ["Mine"], choice: 0 },
      { kind: "closeDialog", number: expect.any(Number), attempt: expect.any(Number) },
    ]);
  });
});

describe("a Push or Sync plan", () => {
  const planned = (over: Partial<PlanView> = {}): DialogContent => ({
    kind: "plan",
    plan: {
      title: "Push selected?",
      note: null,
      sections: [
        {
          heading: null,
          writes: true,
          entries: [
            {
              path: selected.path,
              name: "selected",
              fact: "1 commit",
              detail: "to origin:refs/heads/main",
              receipt: null,
            },
          ],
        },
      ],
      footnote: "Nothing else is written.",
      action: "Push 1 commit",
      dismiss: "Cancel",
      ...over,
    },
  });
  const press = (init: string) => {
    const focused = document.activeElement as HTMLElement;
    const event = new KeyboardEvent("keydown", { key: init, bubbles: true, cancelable: true });
    act(() => {
      if (focused.dispatchEvent(event) && init === "Enter") focused.click();
    });
  };
  const wait = (seconds: number) => {
    for (let second = 0; second < seconds; second += 1) {
      act(() => vi.advanceTimersByTime(1_000));
    }
  };
  const answer = { kind: "answerDialog", number: expect.any(Number), attempt: expect.any(Number), texts: [], choice: 0 };
  const close = { kind: "closeDialog", number: expect.any(Number), attempt: expect.any(Number) };

  beforeEach(() => {
    vi.useFakeTimers();
    mountDashboard();
  });
  afterEach(() => {
    act(() => client.showDialog(null));
    vi.useRealTimers();
  });

  it("draws what Rust wrote, and only the parts it wrote", () => {
    act(() => client.showDialog("push", planned(), toAct(3)));
    const dialog = dialogs()[0]!;
    expect(dialog.className).toContain("dialog-plan");
    for (const text of [
      "Push selected?",
      "1 commit",
      "to origin:refs/heads/main",
      "Nothing else is written.",
      "Starts on its own in 3s",
    ]) {
      expect(dialog.textContent).toContain(text);
    }
    expect(dialog.querySelector(".plan-section-title"), "a lone group needs no name").toBeNull();
    expect(dialog.querySelector(".plan-note")).toBeNull();

    const blocked = planned({
      note: "Fetched first.",
      sections: [
        {
          heading: "Fetch failed",
          writes: false,
          entries: [
            {
              path: "/code/x",
              name: "x",
              fact: "",
              detail: "",
              receipt: {
                path: "/code/x",
                rel: "x",
                status: "failed",
                tone: "failed",
                message: "could not read from remote",
                count: 0,
                headOid: "",
                gitSays: "fatal: no route",
                reason: null,
                advice: null,
                act: null,
                help: "could not read from remote\n\nClick to see what git said",
              },
            },
          ],
        },
      ],
      action: null,
      dismiss: "Close",
    });
    act(() => client.showDialog("push", blocked));
    const replaced = dialogs()[0]!;
    expect(replaced.textContent).toContain("Fetched first.");
    expect(replaced.querySelector(".plan-section-blocked")?.textContent).toContain("Fetch failed1");
    expect(replaced.textContent).toContain("could not read from remote");
    expect(replaced.querySelector(".result-more"), "what git said stays reachable").not.toBeNull();
    expect([...replaced.querySelectorAll("button")].map((b) => b.textContent)).toContain("Close");
  });

  it("answers once, whether Enter or the countdown comes first", () => {
    act(() => client.showDialog("push", planned(), toAct(3)));
    press("Enter");
    wait(5);
    expect(client.sent).toEqual([answer]);

    client.sent.length = 0;
    act(() => client.showDialog("push", planned(), toAct(3)));
    wait(2);
    expect(client.sent).toEqual([]);
    wait(4);
    expect(client.sent).toEqual([answer]);
  });

  it("is cancelled by Escape, and no countdown outlives that", () => {
    act(() => client.showDialog("push", planned(), toAct(3)));
    press("Escape");
    wait(5);
    expect(client.sent).toEqual([close]);
  });

  it("is held by any other input until the user decides", () => {
    act(() => client.showDialog("push", planned(), toAct(3)));
    wait(1);
    press("a");
    wait(10);
    expect(client.sent).toEqual([]);
    expect(dialogs()[0]?.textContent).not.toContain("Starts on its own");
  });

  it("neither counts nor answers while Rust says it is not ready", () => {
    act(() => {
      client.show({ run: "fetching" });
      client.showDialog("push", planned(), toAct(3), false);
    });
    expect(dialogs()[0]?.textContent).not.toContain("Starts on its own");
    wait(5);
    const push = [...dialogs()[0]!.querySelectorAll("button")].find((button) =>
      button.textContent?.startsWith("Push 1 commit"),
    )!;
    expect(push.getAttribute("aria-disabled") ?? push.disabled).toBeTruthy();
    act(() => push.click());
    expect(client.sent).toEqual([]);
  });

  it("stays held when Rust was busy for a moment", () => {
    act(() => client.showDialog("push", planned(), toAct(3)));
    press("a");
    act(() => client.changeDialog({ ready: false, countdown: null }));
    act(() => client.changeDialog({ ready: true }));
    wait(10);
    expect(client.sent).toEqual([]);
  });

  it("can be answered or closed again after an answer that came too early", () => {
    act(() => client.showDialog("push", planned(), toAct(3)));
    press("Enter");
    const refused = (attempt: number) => {
      act(() => client.changeDialog({ attempt, ready: false, countdown: null }));
      act(() => client.changeDialog({ ready: true }));
    };
    refused(1);
    act(() => {
      const push = [...dialogs()[0]!.querySelectorAll("button")].at(-1)!;
      push.click();
      push.click();
    });
    expect(client.sent).toEqual([answer, answer]);

    refused(2);
    press("Escape");
    expect(client.sent).toEqual([answer, answer, close]);
  });

  it("stays open with nothing to press unless it is a report that says it closes", () => {
    act(() => client.showDialog("push", planned({ action: null, dismiss: "Close" })));
    wait(10);
    expect(client.sent).toEqual([]);

    const report: DialogContent = {
      kind: "confirm",
      confirmation: {
        title: "x is already up to date",
        message: "Nothing needs to be pushed.",
        actions: [],
        noDefault: false,
        dismiss: "Close",
      },
    };
    act(() => client.showDialog("push", report, toClose(3)));
    expect(dialogs()[0]?.className).not.toContain("dialog-plan");
    expect(dialogs()[0]?.textContent).toContain("Closes automatically in 3s");
    wait(3);
    expect(client.sent).toEqual([close]);
  });
});
