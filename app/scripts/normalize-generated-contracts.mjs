// The Rust generators intentionally own TypeScript structure, but their pretty-printers can
// leave horizontal whitespace at a wrapped line boundary. Normalize that mechanical detail as
// the final bindings step so regenerated contracts are stable on every platform.

import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, extname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const generatedRoot = resolve(here, "..", "src", "client", "generated");
const generatedFiles = [];

function collect(directory) {
  for (const entry of readdirSync(directory, { withFileTypes: true })) {
    const target = join(directory, entry.name);
    if (entry.isDirectory()) collect(target);
    else if (extname(entry.name) === ".ts") generatedFiles.push(target);
  }
}

collect(generatedRoot);

let changed = 0;
for (const file of generatedFiles.sort()) {
  const source = readFileSync(file, "utf8");
  const normalized = source
    .replace(/\r\n?/g, "\n")
    .split("\n")
    .map((line) => line.replace(/[\t ]+$/u, ""))
    .join("\n");
  if (normalized === source) continue;
  writeFileSync(file, normalized, "utf8");
  changed += 1;
}

console.log(
  `Normalized ${generatedFiles.length} generated TypeScript contracts (${changed} changed).`,
);
