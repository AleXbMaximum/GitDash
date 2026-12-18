/**
 * @vitest-environment happy-dom
 */

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { AgentPane as AgentPaneView, Intent } from "@/client/generated/host/commands";
import { AgentDrafts } from "@/features/agent-chat/model/AgentDrafts";
import { AgentPane } from "@/features/agent-chat/ui/AgentPane";
import { configurePresentationPlatform } from "@/shared/platform/PresentationPlatform";

vi.mock("@/features/agent-chat/ui/AgentShell", () => ({
  AgentShell: ({ children }: { children: React.ReactNode }) => <div>{children}</div>,
}));

(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean })
  .IS_REACT_ACT_ENVIRONMENT = true;

const roots: Root[] = [];

beforeEach(() => configurePresentationPlatform("windows"));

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
  configurePresentationPlatform("other");
});

const pane = (streaming: boolean): AgentPaneView => ({
  path: "/code/x",
  provider: "test",
  label: "Test Agent",
  streaming,
  picker: { title: "", items: [], configure: null, add: "" },
  tiers: null,
  projectSettings: null,
  newConversation: { enabled: true, title: "" },
  version: null,
  problem: null,
  composer: { label: "Ask", placeholder: "", stopTitle: "", sendTitle: "" },
});

function drawn(draft: string, streaming = false) {
  const sent: Intent[] = [];
  const drafts = new AgentDrafts(() => {});
  drafts.setDraft("/code/x", draft);
  const host = mount(
    <AgentPane
      pane={pane(streaming)}
      config={null}
      blocks={[]}
      drafts={drafts}
      send={(intent) => void sent.push(intent)}
    />,
  );
  const textarea = host.querySelector<HTMLTextAreaElement>("textarea")!;
  const asked = (kind: Intent["kind"]) => sent.filter((intent) => intent.kind === kind);
  return { drafts, textarea, asked };
}

describe("agent composer keyboard submission", () => {
  it("sends once for an exact accelerator Enter and ignores repeats and IME confirmation", () => {
    const { textarea, asked } = drawn("review this");
    const accelerator = { ctrlKey: true };

    act(() => {
      textarea.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Enter", bubbles: true, ...accelerator }),
      );
      textarea.dispatchEvent(
        new KeyboardEvent("keydown", {
          key: "Enter",
          bubbles: true,
          repeat: true,
          ...accelerator,
        }),
      );
      textarea.dispatchEvent(
        new KeyboardEvent("keydown", {
          key: "Enter",
          bubbles: true,
          isComposing: true,
          ...accelerator,
        }),
      );
    });

    expect(asked("sendAgent")).toEqual([
      { kind: "sendAgent", path: "/code/x", prompt: "review this" },
    ]);
  });

  it("keeps a draft written while an answer is streaming", () => {
    const { drafts, textarea, asked } = drawn("next question", true);
    act(() => {
      textarea.dispatchEvent(
        new KeyboardEvent("keydown", {
          key: "Enter",
          bubbles: true,
          ctrlKey: true,
        }),
      );
    });
    expect(asked("sendAgent")).toEqual([]);
    expect(drafts.draft("/code/x")).toBe("next question");
  });

  it("leaves repeated and legacy-composition Escape to their current owner", () => {
    for (const streaming of [false, true]) {
      const { drafts, textarea, asked } = drawn("keep this", streaming);
      textarea.focus();
      const legacyCompositionEscape = new KeyboardEvent("keydown", {
        key: "Escape",
        bubbles: true,
      });
      Object.defineProperty(legacyCompositionEscape, "keyCode", { value: 229 });

      act(() => {
        textarea.dispatchEvent(
          new KeyboardEvent("keydown", { key: "Escape", bubbles: true, repeat: true }),
        );
        textarea.dispatchEvent(legacyCompositionEscape);
      });
      expect(drafts.draft("/code/x"), `streaming: ${streaming}`).toBe("keep this");
      expect(asked("stopAgent"), `streaming: ${streaming}`).toEqual([]);
      expect(document.activeElement).toBe(textarea);
    }
  });
});
