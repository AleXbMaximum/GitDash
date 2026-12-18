import { Channel } from "@tauri-apps/api/core";
import { commands, type TerminalHandle } from "@/client/generated/host/commands";
import { ok } from "@/client/host/commandResult";

// A remount must not let a delayed open replace a more recent attachment.
let opening = Promise.resolve();

export function open(
  repo: string,
  columns: number,
  rows: number,
  nativeCliProviderId: string | null,
  onOutput: (text: string) => void,
  mount: number,
): Promise<TerminalHandle> {
  const output = new Channel<string>();
  output.onmessage = onOutput;
  const result = opening.then(() => ok(commands.termOpen(repo, columns, rows, mount, nativeCliProviderId, output)));
  opening = result.then(() => {}, () => {});
  return result;
}

export const detach = (handle: TerminalHandle) => commands.termDetach(handle);
export const write = (handle: TerminalHandle, data: string) => commands.termWrite(handle, data);
export const resize = (handle: TerminalHandle, columns: number, rows: number) =>
  commands.termResize(handle, columns, rows);
