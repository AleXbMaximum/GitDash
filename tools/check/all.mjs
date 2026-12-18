#!/usr/bin/env node
// The one local gate before a change is done, since there is no CI: the engine, the workspace,
// both interfaces and the surface ledger. The Swift steps need Xcode and run only on macOS; the
// ledger check reads source text and runs everywhere. Every step runs even after one fails, so a
// single pass names every failure.

import { spawnSync } from "node:child_process";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "..", "..");
const app = join(repo, "app");
const mac = process.platform === "darwin";
const npm = process.platform === "win32" ? "npm.cmd" : "npm";

// core/ is its own workspace; a moved target directory keeps it apart, as mac/scripts/build.sh does.
const coreEnv = process.env.CARGO_TARGET_DIR
  ? { CARGO_TARGET_DIR: `${process.env.CARGO_TARGET_DIR}-core` }
  : {};

// A check never touches the keychain: the app is signed ad hoc here.
const adHoc = { GITDASH_SIGN_IDENTITY: "-" };

const steps = [
  ["engine tests", "cargo", ["test"], join(repo, "core"), coreEnv],
  ["workspace tests", "cargo", ["test", "--workspace"], repo],
  ["architecture and ledger", npm, ["run", "check"], app],
  ["interface tests", npm, ["test"], app],
  ["Windows type-check", npm, ["run", "check:windows"], app],
  ...(mac
    ? [
        ["Swift tests", "zsh", ["mac/scripts/build.sh", "test"], repo],
        ["Mac app", "zsh", ["mac/scripts/build.sh", "app", "debug"], repo, adHoc],
      ]
    : []),
  ["whitespace", "git", ["diff", "--check"], repo],
];

const results = [];
for (const [name, command, args, cwd, env = {}] of steps) {
  console.log(`\n▸ ${name}: ${command} ${args.join(" ")}`);
  const started = Date.now();
  const run = spawnSync(command, args, {
    cwd,
    env: { ...process.env, ...env },
    stdio: "inherit",
    shell: process.platform === "win32",
  });
  const seconds = ((Date.now() - started) / 1000).toFixed(1);
  results.push({ name, ok: run.status === 0, seconds, error: run.error?.message });
}

console.log("\nSummary");
for (const { name, ok, seconds, error } of results) {
  console.log(`  ${ok ? "pass" : "FAIL"}  ${name} (${seconds} s)${error ? `: ${error}` : ""}`);
}
if (!mac) console.log("  skipped  Swift tests and the Mac app (macOS only)");
process.exit(results.every((result) => result.ok) ? 0 : 1);
