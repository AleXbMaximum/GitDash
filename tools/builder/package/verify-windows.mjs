// Compare against the exact payload Tauri 2.12.5 sends to NSIS. Tauri changes the
// first bundle marker for packaging and then restores the original build on disk.
// See tauri-bundler/src/bundle.rs (patch_binary and bundle_project).
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { createHash } from "node:crypto";
import assert from "node:assert/strict";

const [release, installed] = process.argv.slice(2);
const hash = (bytes) => createHash("sha256").update(bytes).digest("hex");
for (const name of ["GitDash.exe", "gitdash-engine.exe"]) {
  const expected = readFileSync(join(release, name));
  if (name === "GitDash.exe") {
    const marker = expected.indexOf("__TAURI_BUNDLE_TYPE_VAR_UNK");
    assert.ok(marker >= 0, "Tauri bundle marker missing from the original application");
    expected.write("__TAURI_BUNDLE_TYPE_VAR_NSS", marker, "ascii");
  }
  const actual = hash(readFileSync(join(installed, name)));
  assert.equal(actual, hash(expected), `Installed ${name} differs from the expected NSIS payload`);
  console.log(name, actual);
}
