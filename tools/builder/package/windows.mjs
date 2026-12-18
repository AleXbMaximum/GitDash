// Self-contained Builder entry point for a clean Windows checkout or hosted runner.
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "../../..");
const app = join(root, "app");
const config = JSON.parse(readFileSync(join(app, "src-tauri", "tauri.conf.json"), "utf8"));
const { version } = config;
if (process.platform !== "win32" || process.arch !== "x64") {
  throw new Error("The Windows package requires an x64 Windows host.");
}
if (!/^\d+\.\d+\.\d+$/.test(version) || config.productName !== "GitDash" ||
    JSON.parse(readFileSync(join(app, "package.json"), "utf8")).version !== version) {
  throw new Error("Unexpected product name or release version.");
}
const env = { ...process.env };
delete env.TAURI_ENV_TARGET_TRIPLE;
delete env.CARGO_TARGET_DIR;
delete env.RUSTFLAGS;
delete env.CARGO_ENCODED_RUSTFLAGS;
const options = { cwd: app, env, stdio: "inherit" };
execFileSync("cmd.exe", ["/d", "/c", "npm run engine"], options);
const beforeBuild = Date.now();
execFileSync(process.execPath, [
  join(app, "node_modules", "@tauri-apps", "cli", "tauri.js"),
  "build", "--bundles", "nsis", "--", "--locked",
], options);

const setup = join(app, "src-tauri", "target", "release", "bundle", "nsis",
  `GitDash_${version}_x64-setup.exe`);
const { size, mtimeMs } = statSync(setup);
if (size === 0 || mtimeMs < beforeBuild - 2000) throw new Error("Missing or stale NSIS package.");
const dest = join(root, "tools", "builder", "out", "installers");
mkdirSync(dest, { recursive: true });
const output = join(dest, `GitDash-${version}-windows-x64-setup.exe`);
copyFileSync(setup, output);
console.log(output);
