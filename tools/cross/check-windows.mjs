#!/usr/bin/env node
// Type-checks the engine and the whole host workspace for Windows, from any machine.
//
// On Windows this is a plain `cargo check`. Elsewhere it checks `x86_64-pc-windows-msvc`
// without a Windows SDK or C toolchain, which needs two stand-ins, both outside what a type-check
// covers:
//
// - aws-lc-sys (reached through reqwest's rustls) compiles C in its build script. A `--config`
//   override replaces that script's output with the cfg that selects its pregenerated, prefixed
//   bindings, so the Rust side still type-checks against them. The key is the crate's `links`
//   value, read from cargo metadata so a version bump cannot silently skip the override.
// - tauri-build compiles the Windows resource file with `llvm-rc`. A stand-in first on PATH
//   only creates the file named after `/fo`.
//
// Anything that cannot be checked is reported as UNVERIFIED with its name, and the command fails.

import { execFileSync, spawnSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const TARGET = "x86_64-pc-windows-msvc";
const repo = resolve(dirname(fileURLToPath(import.meta.url)), "..", "..");
const sidecar = join(repo, "app", "src-tauri", "binaries", `gitdash-engine-${TARGET}.exe`);

// Kept apart from each workspace's own output, so a host build never reuses Windows artifacts.
const targetDir = (workspaceDefault) =>
  join(process.env.CARGO_TARGET_DIR || workspaceDefault, "windows-check");
const coreTargetDir = targetDir(join(repo, "core", "target"));
const workspaceTargetDir = targetDir(join(repo, "app", "src-tauri", "target"));

const unverified = [];
const notCovered = [];

function cargo(args, env = process.env) {
  console.log(`\n> cargo ${args.join(" ")}`);
  const result = spawnSync("cargo", args, { cwd: repo, env, stdio: "inherit", shell: false });
  if (result.error?.code === "ENOENT") {
    console.error("Cargo is unavailable. Install Rust: https://rustup.rs");
    process.exit(1);
  }
  return result.status === 0;
}

// The Mac app's bridge is a workspace member that no Windows build includes.
const hostWorkspace = ["--workspace", "--exclude", "gitdash-bridge"];

function finish() {
  console.log("");
  for (const item of notCovered) console.log(`NOT COVERED by a type-check: ${item}`);
  if (unverified.length > 0) {
    for (const item of unverified) console.error(`UNVERIFIED: ${item}`);
    process.exit(1);
  }
  console.log(`VERIFIED ${TARGET}: core (all targets) and the host workspace (all targets).`);
}

if (process.platform === "win32") {
  if (!existsSync(sidecar)) {
    unverified.push(
      `host workspace: the engine sidecar is missing (${sidecar}); run npm run engine`,
    );
  }
  if (!cargo(["check", "--manifest-path", "core/Cargo.toml", "--all-targets"])) {
    unverified.push("core");
  }
  if (unverified.length === 0 && !cargo(["check", ...hostWorkspace, "--all-targets"])) {
    unverified.push("host workspace");
  }
  finish();
} else {
  let installed = "";
  try {
    installed = execFileSync("rustup", ["target", "list", "--installed"], { encoding: "utf8" });
  } catch {
    unverified.push(`${TARGET}: rustup could not list the installed targets`);
    finish();
  }
  if (!installed.split(/\r?\n/).includes(TARGET)) {
    unverified.push(`${TARGET}: the Rust target is not installed (rustup target add ${TARGET})`);
    finish();
  }

  const scratch = mkdtempSync(join(tmpdir(), "gitdash-windows-check-"));
  const createdSidecar = !existsSync(sidecar);
  try {
    if (
      !cargo([
        "check",
        "--manifest-path",
        "core/Cargo.toml",
        "--all-targets",
        "--target",
        TARGET,
        "--target-dir",
        coreTargetDir,
      ])
    ) {
      unverified.push("core");
    }

    const metadata = JSON.parse(
      execFileSync(
        "cargo",
        ["metadata", "--format-version", "1", "--filter-platform", TARGET, "--locked"],
        { cwd: repo, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 },
      ),
    );
    const resolvedIds = new Set(metadata.resolve.nodes.map((node) => node.id));
    const awsLc = metadata.packages.filter(
      (entry) => entry.name === "aws-lc-sys" && resolvedIds.has(entry.id),
    );
    const overrides = [];
    for (const entry of awsLc) {
      if (!entry.links) {
        unverified.push(`aws-lc-sys ${entry.version}: it declares no links key to override`);
        continue;
      }
      overrides.push(
        `[target.${TARGET}.${entry.links}]`,
        'rustc-cfg = ["universal_prefixed"]',
        'include = "unused-by-a-type-check"',
        'libcrypto = "unused"',
        'root = "unused"',
        'conf = ""',
        "",
      );
      notCovered.push(`aws-lc-sys ${entry.version} C sources (build script output overridden)`);
    }
    const config = join(scratch, "windows-check.toml");
    writeFileSync(config, overrides.join("\n"));

    const stubDir = join(scratch, "bin");
    const stub = join(stubDir, "llvm-rc");
    mkdirSync(stubDir);
    writeFileSync(
      stub,
      [
        "#!/bin/sh",
        "while [ $# -gt 0 ]; do",
        '  case "$1" in',
        '    /fo|-fo) shift; : > "$1" ;;',
        '    /fo*) : > "${1#/fo}" ;;',
        "  esac",
        "  shift",
        "done",
        "",
      ].join("\n"),
    );
    chmodSync(stub, 0o755);
    notCovered.push("the Windows resource file (llvm-rc replaced by a stand-in)");

    if (createdSidecar) writeFileSync(sidecar, "");

    if (unverified.length === 0) {
      const env = { ...process.env, PATH: `${stubDir}${delimiter}${process.env.PATH}` };
      const args = ["check", ...hostWorkspace, "--all-targets", "--target", TARGET];
      args.push("--target-dir", workspaceTargetDir, "--config", config);
      if (!cargo(args, env)) unverified.push("host workspace");
    }
  } finally {
    if (createdSidecar) rmSync(sidecar, { force: true });
    rmSync(scratch, { recursive: true, force: true });
  }
  finish();
}
