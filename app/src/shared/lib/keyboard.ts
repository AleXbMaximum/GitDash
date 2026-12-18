import {
  getPresentationPlatform,
  type RuntimePlatform,
} from "@/shared/platform/PresentationPlatform";

const NON_TEXT_INPUT_TYPES: ReadonlySet<string> = new Set([
  "button",
  "checkbox",
  "color",
  "file",
  "hidden",
  "image",
  "radio",
  "range",
  "reset",
  "submit",
]);

export function isTextEditingTarget(target: EventTarget | null): boolean {
  return (
    (target instanceof HTMLInputElement && !NON_TEXT_INPUT_TYPES.has(target.type)) ||
    target instanceof HTMLTextAreaElement ||
    (target instanceof HTMLElement && target.isContentEditable)
  );
}

/** Ctrl is the accelerator; AltGr arrives as Ctrl+Alt and is text input, not a shortcut. */
export function isAccel(
  event: KeyboardEvent,
  runtimePlatform: RuntimePlatform = getPresentationPlatform().runtimePlatform,
): boolean {
  if (runtimePlatform !== "windows") return false;
  if (event.getModifierState("AltGraph")) return false;
  return event.ctrlKey && !event.metaKey;
}

export interface AccelShortcutOptions {
  shift?: boolean;
  alt?: boolean;
}

/** Match one exact window accelerator without accepting a Shift- or Alt-modified cousin. */
export function matchesAccelShortcut(
  event: KeyboardEvent,
  key: string,
  options: AccelShortcutOptions = {},
  runtimePlatform: RuntimePlatform = getPresentationPlatform().runtimePlatform,
): boolean {
  // An IME's keydown can report `isComposing` false while its keyCode is still the legacy 229.
  if (
    event.isComposing ||
    event.keyCode === 229 ||
    event.repeat ||
    event.getModifierState("AltGraph")
  ) {
    return false;
  }
  return (
    isAccel(event, runtimePlatform) &&
    event.shiftKey === (options.shift ?? false) &&
    event.altKey === (options.alt ?? false) &&
    event.key.toLowerCase() === key.toLowerCase()
  );
}

export function accelShortcutLabel(
  key: string,
  shift = false,
  runtimePlatform: RuntimePlatform = getPresentationPlatform().runtimePlatform,
): string {
  return `${acceleratorLabel(runtimePlatform)}${shift ? "Shift+" : ""}${key.toUpperCase()}`;
}

export function acceleratorLabel(
  runtimePlatform: RuntimePlatform = getPresentationPlatform().runtimePlatform,
): string {
  return runtimePlatform === "windows" ? "Ctrl+" : "Shortcut+";
}

export function revealLabel(
  runtimePlatform: RuntimePlatform = getPresentationPlatform().runtimePlatform,
): string {
  return runtimePlatform === "windows" ? "Show in Explorer" : "Show in file manager";
}
