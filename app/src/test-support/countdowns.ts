// The two ways a dialog ends by itself, in the words Rust uses for them.

import type { DialogCountdown } from "@/shared/ui/dialog/Dialog";

export const toAct = (seconds: number): DialogCountdown => ({
  seconds,
  then: "act",
  text: "Starts on its own in {left}s — press now to start; any other input holds it.",
});

export const toClose = (seconds: number): DialogCountdown => ({
  seconds,
  then: "close",
  text: "Closes automatically in {left}s — any other input keeps it open.",
});
