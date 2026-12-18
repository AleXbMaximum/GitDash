import fs from "node:fs";
import { fileURLToPath } from "node:url";
import { expect, vi } from "vitest";

/**
 * Records today's TypeScript rules as input/output cases for the Rust port.
 *
 * Every topic computes its results from the real functions and compares them with
 * `shared/rules/tests/recorded/<topic>.json`; `RECORD=1` rewrites the file instead.
 * The wire encoding is documented in that folder's README.
 */

export type Wire = null | boolean | number | string | Wire[] | { [key: string]: Wire };

/** Ambient inputs a rule reads besides its arguments. */
export interface CaseContext {
  /** The clock in Unix seconds, for rules that read `Date.now()`. */
  now?: number;
  /** The presentation platform the shortcut labels are written for. */
  platform?: string;
  /** The IANA time zone local-time formatting runs in. */
  timeZone?: string;
}

export interface CaseSpec {
  fn: string;
  name: string;
  args: unknown[];
  context?: CaseContext;
}

// eslint-disable-next-line @typescript-eslint/no-explicit-any
export type Handlers = Record<string, (...args: any[]) => unknown>;

export interface TopicOptions {
  /** Facts about how results are projected, written into the file for the reader. */
  notes?: string[];
  /** Applies a case's ambient inputs before it runs. */
  before?: (context: CaseContext | undefined) => void;
  /** Restores ambient inputs once every case has run. */
  after?: () => void;
}

interface RecordedCase {
  fn: string;
  name: string;
  context?: CaseContext;
  args: Wire[];
  result: Wire;
}

interface RecordedFile {
  source: string;
  notes?: string[];
  cases: RecordedCase[];
}

const RECORDED_DIR = fileURLToPath(
  new URL("../../../../shared/rules/tests/recorded/", import.meta.url),
);

/** Encode a value as plain JSON using the rules in the recorded folder's README. */
export function toWire(value: unknown): Wire {
  if (value === undefined) return { $undefined: true };
  if (value === null || typeof value === "boolean" || typeof value === "string") return value;
  if (typeof value === "number") {
    if (!Number.isFinite(value)) return { $number: String(value) };
    return value;
  }
  if (value instanceof Set) {
    return [...value].map(toWire).sort((a, b) => {
      const left = JSON.stringify(a);
      const right = JSON.stringify(b);
      return left < right ? -1 : left > right ? 1 : 0;
    });
  }
  if (value instanceof Map) {
    return [...value.entries()].map(([key, entry]) => [toWire(key), toWire(entry)]);
  }
  if (Array.isArray(value)) return value.map(toWire);
  if (typeof value === "object") {
    const out: { [key: string]: Wire } = {};
    for (const [key, entry] of Object.entries(value)) {
      if (entry !== undefined) out[key] = toWire(entry);
    }
    return out;
  }
  throw new Error(`cannot record a ${typeof value} value`);
}

export function recordedFilePath(topic: string): string {
  return `${RECORDED_DIR}${topic}.json`;
}

async function compute(
  specs: readonly CaseSpec[],
  handlers: Handlers,
  options: TopicOptions,
): Promise<RecordedCase[]> {
  const cases: RecordedCase[] = [];
  const seen = new Set<string>();
  try {
    for (const spec of specs) {
      const key = `${spec.fn}\u0000${spec.name}`;
      if (seen.has(key)) throw new Error(`duplicate recorded case: ${spec.fn} / ${spec.name}`);
      seen.add(key);
      const handler = handlers[spec.fn];
      if (!handler) throw new Error(`no handler for recorded function ${spec.fn}`);
      options.before?.(spec.context);
      let result: Wire;
      try {
        result = toWire(await handler(...spec.args));
      } catch (error) {
        if (error instanceof Error && error.message.startsWith("cannot record")) throw error;
        result = { $throws: error instanceof Error ? error.message : String(error) };
      }
      const recorded: RecordedCase = {
        fn: spec.fn,
        name: spec.name,
        args: spec.args.map(toWire),
        result,
      };
      if (spec.context) recorded.context = spec.context;
      cases.push(orderKeys(recorded));
    }
  } finally {
    options.after?.();
  }
  return cases;
}

function orderKeys(recorded: RecordedCase): RecordedCase {
  return {
    fn: recorded.fn,
    name: recorded.name,
    ...(recorded.context ? { context: recorded.context } : {}),
    args: recorded.args,
    result: recorded.result,
  };
}

function render(file: RecordedFile): string {
  const header = [`  "source": ${JSON.stringify(file.source)}`];
  if (file.notes) header.push(`  "notes": ${JSON.stringify(file.notes)}`);
  const lines = file.cases.map((entry) => `    ${JSON.stringify(entry)}`).join(",\n");
  return `{\n${header.join(",\n")},\n  "cases": [\n${lines}\n  ]\n}\n`;
}

/**
 * Compare today's results with the recorded file, or rewrite it when `RECORD=1`.
 * A mismatch names each differing case so a changed rule is easy to find.
 *
 * Cases of a function that is not in `handlers` are left as they are: that rule has moved to
 * Rust, whose tests read the same file.
 */
export async function verifyTopic(
  topic: string,
  source: string,
  specs: readonly CaseSpec[],
  handlers: Handlers,
  options: TopicOptions = {},
): Promise<void> {
  const cases = await compute(specs, handlers, options);
  const path = recordedFilePath(topic);
  const recorded = fs.existsSync(path)
    ? (JSON.parse(fs.readFileSync(path, "utf8")) as RecordedFile)
    : null;
  if (process.env.RECORD === "1") {
    const moved = recorded?.cases.filter(({ fn }) => !(fn in handlers)) ?? [];
    const { notes } = options;
    fs.mkdirSync(RECORDED_DIR, { recursive: true });
    fs.writeFileSync(
      path,
      render({ source, ...(notes ? { notes } : {}), cases: [...cases, ...moved] }),
    );
    return;
  }
  if (recorded === null) throw new Error(`${path} is missing; run with RECORD=1 to create it`);
  expect(recorded.source).toBe(source);
  expect(recorded.notes).toEqual(options.notes);
  const byKey = new Map(
    recorded.cases
      .filter(({ fn }) => fn in handlers)
      .map((entry) => [`${entry.fn} / ${entry.name}`, entry]),
  );
  const differing: string[] = [];
  for (const entry of cases) {
    const key = `${entry.fn} / ${entry.name}`;
    const expected = byKey.get(key);
    if (!expected || JSON.stringify(expected) !== JSON.stringify(entry)) differing.push(key);
    byKey.delete(key);
  }
  differing.push(...[...byKey.keys()].map((key) => `${key} (no longer generated)`));
  expect(
    differing,
    "recorded cases that differ from today's rules (RECORD=1 rewrites them)",
  ).toEqual([]);
}

/** A fixed instant every clock-reading topic shares: 2026-01-15T12:00:00Z. */
export const FIXED_NOW = 1_768_478_400;

/** The sort order `localeCompare` gives depends on the default locale; recorded in en-US. */
export function requireEnglishCollation(): void {
  const locale = new Intl.Collator().resolvedOptions().locale;
  if (!locale.toLowerCase().startsWith("en")) {
    throw new Error(
      `recorded sort orders assume an English default locale, but this process uses ${locale}; ` +
        "run with LC_ALL=en_US.UTF-8",
    );
  }
}

/**
 * Freeze `Date.now()` and pick the local time zone for each case from its context. Cases
 * that name no context run at {@link FIXED_NOW} in UTC, so a rule that reads the clock without
 * saying so still records deterministically.
 */
export function ambientClock(): Pick<TopicOptions, "before" | "after"> {
  const originalZone = process.env.TZ;
  return {
    before(context) {
      vi.useFakeTimers({ toFake: ["Date"] });
      vi.setSystemTime((context?.now ?? FIXED_NOW) * 1000);
      process.env.TZ = context?.timeZone ?? "UTC";
    },
    after() {
      vi.useRealTimers();
      if (originalZone === undefined) delete process.env.TZ;
      else process.env.TZ = originalZone;
    },
  };
}
