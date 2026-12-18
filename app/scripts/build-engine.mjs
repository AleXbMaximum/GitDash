// Build the core/ engine and place the artifact in src-tauri/binaries/ as a Tauri sidecar.
//
// Why bundle it rather than have the app look somewhere external: this way the app installed
// on a machine and the engine it calls always come out of the same build.
//
// Why a **sidecar** (`externalBin`) rather than a plain resource: Tauri installs a sidecar beside
// the host binary, where the host starts it.
//
// Why the name is `gitdash-engine` and not `gitdash`: the app binary is `GitDash` (see the
// [[bin]] section in src-tauri/Cargo.toml), and a sidecar is copied in beside it with its
// target-triple suffix stripped. Windows NTFS is case-insensitive, so
// `gitdash` and `GitDash` are the *same filename* there — the sidecar would overwrite the
// application, and the app would then find itself where it expected the engine.

import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, existsSync, rmSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { engineManifest, engineTargetDir } from "./engine-cargo.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const outDir = join(here, "..", "src-tauri", "binaries");
const exeSuffix = process.platform === "win32" ? ".exe" : "";

/// The triple the artifact has to be tagged with. Tauri exports TAURI_ENV_TARGET_TRIPLE when
/// it drives this as part of a build; standing on its own, the host triple is the answer.
let rustcDetails;
try {
  rustcDetails = execFileSync("rustc", ["-vV"], { encoding: "utf8" });
} catch (error) {
  if (error?.code === "ENOENT") {
    console.error("Rust is unavailable. Install it from https://rustup.rs");
  } else {
    console.error("Rust is installed, but its host target could not be determined.");
  }
  process.exit(1);
}

const hostLine = rustcDetails.split("\n").find((line) => line.startsWith("host: "));
if (!hostLine) {
  console.error("Rust did not report a host target.");
  process.exit(1);
}
const hostTriple = hostLine.slice(6).trim();
const triple = process.env.TAURI_ENV_TARGET_TRIPLE || hostTriple;

// Cross-compiling puts the artifact under target/<triple>/release instead of target/release.
const cross = triple !== hostTriple;
const cargoArgs = [
  "build",
  "--release",
  "--manifest-path",
  engineManifest,
  "--target-dir",
  engineTargetDir,
];
if (cross) cargoArgs.push("--target", triple);

console.log(`Building the engine… (${triple})`);
try {
  execFileSync("cargo", cargoArgs, {
    stdio: "inherit",
    // cargo is an .exe on Windows and needs no shell; a shell would only mangle paths
    // containing spaces
    shell: false,
  });
} catch (error) {
  if (error?.code === "ENOENT") {
    console.error("Cargo is unavailable. Install Rust: https://rustup.rs");
  } else {
    console.error("The engine failed to build. Review the Cargo error above.");
  }
  process.exit(1);
}

// Honour CARGO_TARGET_DIR — otherwise a machine that sets it globally builds fine and then
// reports the artifact missing, which reads like a cargo bug rather than a lookup mistake.
const built = join(engineTargetDir, ...(cross ? [triple] : []), "release", `gitdash${exeSuffix}`);
if (!existsSync(built)) {
  console.error(`cargo reported success, but the artifact is missing: ${built}`);
  process.exit(1);
}

mkdirSync(outDir, { recursive: true });

// The engine used to be copied in unsuffixed, as a resource. Left behind it would be picked
// up by nothing and quietly go stale, so clear it out on the way past.
for (const stale of ["gitdash", "gitdash.exe"]) {
  rmSync(join(outDir, stale), { force: true });
}

const dest = join(outDir, `gitdash-engine-${triple}${exeSuffix}`);
copyFileSync(built, dest);

console.log(`Engine in place: ${dest}`);
