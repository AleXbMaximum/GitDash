#!/usr/bin/env node
// Writes mac/Shared/Icons.xcassets: every Lucide icon the interface in app/src imports, as a
// template SVG, so that both apps draw the same glyphs. Run it after app/src imports a new icon:
//
//   node mac/scripts/icons.mjs
//
// The drawings come from the lucide-react package in app/node_modules, under the ISC license:
// Copyright (c) for portions of Lucide are held by Cole Bemis 2013-2022 as part of Feather (MIT).
// All other copyright (c) for Lucide are held by Lucide Contributors 2022.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const lucide = path.join(root, "app/node_modules/lucide-react/dist/esm");
const output = path.join(root, "mac/Shared/Icons.xcassets");

function sources(directory) {
  return fs.readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    const full = path.join(directory, entry.name);
    if (entry.isDirectory()) return entry.name === "node_modules" ? [] : sources(full);
    return /\.tsx?$/.test(entry.name) ? [full] : [];
  });
}

const imported = new Set();
for (const file of sources(path.join(root, "app/src"))) {
  const text = fs.readFileSync(file, "utf8");
  for (const match of text.matchAll(/import\s*\{([^}]*)\}\s*from\s*"lucide-react"/g)) {
    for (const name of match[1].split(",")) {
      const bare = name.trim();
      if (bare && !bare.startsWith("type ")) imported.add(bare);
    }
  }
}

// Every export name, aliases included, to the file that draws it.
const files = new Map();
const index = fs.readFileSync(path.join(lucide, "lucide-react.mjs"), "utf8");
for (const match of index.matchAll(/export \{([^}]*)\} from '\.\/icons\/([\w-]+)\.mjs'/g)) {
  for (const alias of match[1].matchAll(/default as (\w+)/g)) files.set(alias[1], match[2]);
}

const drawings = new Map();
for (const name of [...imported].sort()) {
  const file = files.get(name);
  if (!file) throw new Error(`lucide-react has no icon named ${name}`);
  drawings.set(file, name);
}

const attribute = (key, value) =>
  `${key.replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`)}="${String(value).replace("currentColor", "#000")}"`;

function svg(file) {
  const source = fs.readFileSync(path.join(lucide, "icons", `${file}.mjs`), "utf8");
  const literal = source.match(/const __iconNode = (\[[\s\S]*?\]);\n/);
  if (!literal) throw new Error(`cannot read the drawing of ${file}`);
  const nodes = new Function(`return ${literal[1]}`)();
  const children = nodes.map(([tag, attributes]) => {
    const pairs = Object.entries(attributes).filter(([key]) => key !== "key");
    return `  <${tag} ${pairs.map(([key, value]) => attribute(key, value)).join(" ")}/>`;
  });
  return [
    '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">',
    ...children,
    "</svg>",
    "",
  ].join("\n");
}

const json = (value) => `${JSON.stringify(value, null, 2)}\n`;
fs.rmSync(output, { recursive: true, force: true });
fs.mkdirSync(output, { recursive: true });
fs.writeFileSync(path.join(output, "Contents.json"), json({ info: { author: "xcode", version: 1 } }));
for (const file of [...drawings.keys()].sort()) {
  const set = path.join(output, `${file}.imageset`);
  fs.mkdirSync(set);
  fs.writeFileSync(path.join(set, `${file}.svg`), svg(file));
  fs.writeFileSync(
    path.join(set, "Contents.json"),
    json({
      images: [{ filename: `${file}.svg`, idiom: "universal" }],
      info: { author: "xcode", version: 1 },
      properties: { "preserves-vector-representation": true, "template-rendering-intent": "template" },
    }),
  );
}
console.log(`${drawings.size} icons in ${path.relative(root, output)}`);
