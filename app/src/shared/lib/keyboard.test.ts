/**
 * @vitest-environment happy-dom
 */

import { afterEach, describe, expect, it } from "vitest";
import {
  accelShortcutLabel,
  acceleratorLabel,
  isTextEditingTarget,
  matchesAccelShortcut,
  revealLabel,
} from "@/shared/lib/keyboard";
import {
  configurePresentationPlatform,
  type RuntimePlatform,
} from "@/shared/platform/PresentationPlatform";

function shortcut(
  key: string,
  overrides: Partial<KeyboardEventInit & { altGraph: boolean }> = {},
): KeyboardEvent {
  const event = new KeyboardEvent("keydown", { key, ctrlKey: true, ...overrides });
  if (overrides.altGraph) {
    Object.defineProperty(event, "getModifierState", {
      value: (modifier: string) => modifier === "AltGraph",
    });
  }
  return event;
}

describe.each(["windows"] satisfies RuntimePlatform[])(
  "%s application accelerators",
  (runtimePlatform) => {
    it("requires Shift and Alt to match explicitly", () => {
      expect(matchesAccelShortcut(shortcut("p"), "p", {}, runtimePlatform)).toBe(true);
      expect(
        matchesAccelShortcut(shortcut("P", { shiftKey: true }), "p", {}, runtimePlatform),
      ).toBe(false);
      expect(
        matchesAccelShortcut(
          shortcut("P", { shiftKey: true }),
          "p",
          { shift: true },
          runtimePlatform,
        ),
      ).toBe(true);
      expect(
        matchesAccelShortcut(shortcut("p", { altKey: true }), "p", {}, runtimePlatform),
      ).toBe(false);
    });

    it("rejects the wrong primary modifier, repeat, composition, and AltGraph", () => {
      expect(
        matchesAccelShortcut(
          shortcut("p", { metaKey: true, ctrlKey: false }),
          "p",
          {},
          runtimePlatform,
        ),
      ).toBe(false);
      expect(
        matchesAccelShortcut(shortcut("p", { repeat: true }), "p", {}, runtimePlatform),
      ).toBe(false);
      expect(
        matchesAccelShortcut(shortcut("p", { isComposing: true }), "p", {}, runtimePlatform),
      ).toBe(false);
      const legacyIme = shortcut("p");
      Object.defineProperty(legacyIme, "keyCode", { value: 229 });
      expect(matchesAccelShortcut(legacyIme, "p", {}, runtimePlatform)).toBe(false);
      expect(
        matchesAccelShortcut(shortcut("p", { altGraph: true }), "p", {}, runtimePlatform),
      ).toBe(false);
    });
  },
);

describe("platform shortcut presentation", () => {
  afterEach(() => {
    configurePresentationPlatform("other");
  });

  it.each([
    ["windows", "Ctrl+", "Ctrl+P", "Ctrl+Shift+P", "Show in Explorer"],
    ["other", "Shortcut+", "Shortcut+P", "Shortcut+Shift+P", "Show in file manager"],
  ] as const)(
    "uses %s runtime semantics independently from the visual language",
    (runtimePlatform, accel, plain, shifted, reveal) => {
      expect(acceleratorLabel(runtimePlatform)).toBe(accel);
      expect(accelShortcutLabel("p", false, runtimePlatform)).toBe(plain);
      expect(accelShortcutLabel("p", true, runtimePlatform)).toBe(shifted);
      expect(revealLabel(runtimePlatform)).toBe(reveal);
    },
  );

  it("does not guess a primary modifier before the host platform is known", () => {
    const control = shortcut("p");
    const command = shortcut("p", { metaKey: true, ctrlKey: false });

    expect(matchesAccelShortcut(control, "p")).toBe(false);
    expect(matchesAccelShortcut(command, "p")).toBe(false);
  });

  it.each([["windows", "Ctrl+P"]] as const)(
    "reads a newly configured %s runtime instead of a frozen module value",
    (platform, label) => {
      configurePresentationPlatform(platform);

      expect(accelShortcutLabel("p")).toBe(label);
    },
  );

  it("distinguishes text editors from repository selection checkboxes", () => {
    const search = document.createElement("input");
    search.type = "search";
    const checkbox = document.createElement("input");
    checkbox.type = "checkbox";
    expect(isTextEditingTarget(search)).toBe(true);
    expect(isTextEditingTarget(checkbox)).toBe(false);
  });
});
