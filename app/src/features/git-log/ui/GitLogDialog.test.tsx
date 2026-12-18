/**
 * @vitest-environment happy-dom
 */

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import { GitLogDialog } from "@/features/git-log/ui/GitLogDialog";
import type { EngineLogEntry } from "@/client/generated/host/commands";

(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean })
  .IS_REACT_ACT_ENVIRONMENT = true;

const roots: Root[] = [];

function mount(node: React.ReactNode): HTMLElement {
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  roots.push(root);
  act(() => root.render(node));
  return host;
}

afterEach(() => {
  while (roots.length > 0) {
    const root = roots.pop();
    if (root) act(() => root.unmount());
  }
  document.body.replaceChildren();
});

const entry = (command: string, detail: string | null): EngineLogEntry => ({
  at: 1,
  arguments: [command],
  millis: 4,
  ok: true,
  git: [],
  notes: detail ?? "",
  out: "",
  row: {
    time: "12:00:01 AM",
    command: `gitdash ${command}`,
    hint: "",
    detail,
    gitCount: null,
    duration: "4ms",
  },
});

const words = {
  title: "Git output",
  message: "",
  tracing: "Trace git commands",
  clear: "Clear",
  empty: "Nothing yet",
  close: "Close",
};

describe("GitLogDialog rows", () => {
  it("disables inert rows and exposes disclosure state only for rows with detail", () => {
    const entries = [entry("--status", null), entry("--fetch", "fetched")];
    const host = mount(
      <GitLogDialog
        words={words}
        entries={entries}
        tracing={false}
        send={vi.fn()}
        onDismiss={() => {}}
      />,
    );
    const rows = host.querySelectorAll<HTMLButtonElement>(".gitlog-line");
    const disclosure = rows[0];
    const inert = rows[1];

    expect(disclosure?.disabled).toBe(false);
    expect(disclosure?.getAttribute("aria-expanded")).toBe("false");
    expect(inert?.disabled).toBe(true);
    expect(inert?.hasAttribute("aria-expanded")).toBe(false);

    act(() => disclosure?.click());
    expect(disclosure?.getAttribute("aria-expanded")).toBe("true");
    expect(host.querySelector(".gitlog-detail")?.textContent).toBe("fetched");
  });
});
