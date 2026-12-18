// Where the core/ engine's Cargo output goes when a script builds it from app/.
//
// Cargo chooses its configuration by working directory, not by manifest. Run from app/, it reads
// the root `.cargo/config.toml`, whose target directory belongs to the root workspace, so a
// `--manifest-path ../core/Cargo.toml` build would land there instead of core/target, where
// Builder's cleanup and the host's development fallback look. CARGO_TARGET_DIR still wins, as it
// does for every other cargo invocation.

import { execFileSync } from "node:child_process";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "..", "..");

export const engineManifest = join(repo, "core", "Cargo.toml");
export const engineTargetDir = process.env.CARGO_TARGET_DIR || join(repo, "core", "target");

// `npm run bindings` step: the engine's ts-rs export and contract tests.
if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  const separator = args.indexOf("--");
  const cargoArgs = separator === -1 ? args : args.slice(0, separator);
  const testArgs = separator === -1 ? [] : args.slice(separator);
  try {
    execFileSync(
      "cargo",
      [
        ...cargoArgs,
        "--manifest-path",
        engineManifest,
        "--target-dir",
        engineTargetDir,
        ...testArgs,
      ],
      { stdio: "inherit", shell: false },
    );
  } catch (error) {
    process.exit(typeof error?.status === "number" ? error.status : 1);
  }
}
