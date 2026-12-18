// The doors into the Rust client, one function per command and nothing else.

import { Channel } from "@tauri-apps/api/core";
import {
  commands,
  type Intent,
  type Patch,
  type PlatformEffect,
  type Settled,
} from "@/client/generated/host/commands";
import { ok } from "@/client/host/commandResult";

export function attach(
  onPatch: (patch: Patch) => void,
  onEffect: (effect: PlatformEffect) => void,
): Promise<Settled<null>> {
  const patches = new Channel<Patch>();
  const effects = new Channel<PlatformEffect>();
  patches.onmessage = onPatch;
  effects.onmessage = onEffect;
  return ok(commands.clientAttach(patches, effects));
}

export const send = (intent: Intent) => commands.clientSend(intent);
