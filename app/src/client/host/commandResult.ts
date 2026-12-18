// Every generated Tauri command returns the same tagged result. This turns it into the
// rejecting promise the callers actually want.
//
// It sits with the host adapters rather than with the engine client because nothing about it
// is engine-specific: storage, desktop, window, terminal and agent all return the same shape.

/**
 * Deliberately not exported: `client/generated/host/commands.ts` already owns this shape as
 * a public name, and a second hand-written one would be a second thing to keep in step.
 */
type Outcome<T, E> = { status: "ok"; data: T } | { status: "error"; error: E };

/** Convert the generated tagged result into the rejecting promise used by service callers. */
export async function ok<T>(call: Promise<Outcome<T, string>>): Promise<T> {
  const result = await call;
  if (result.status === "error") throw new Error(result.error);
  return result.data;
}
