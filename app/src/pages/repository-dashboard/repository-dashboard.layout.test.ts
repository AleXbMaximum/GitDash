import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

const stylesheet = readFileSync(
  new URL("./repository-dashboard.css", import.meta.url),
  "utf8",
);
const tauriConfig = JSON.parse(
  readFileSync(
    new URL("../../../src-tauri/tauri.conf.json", import.meta.url),
    "utf8",
  ),
) as {
  app: {
    windows: Array<{
      width?: number;
      minWidth?: number;
      maxWidth?: number;
    }>;
  };
};

function declarations(selector: string): string {
  const marker = `${selector} {`;
  const start = stylesheet.indexOf(marker);
  if (start < 0) throw new Error(`Missing CSS rule ${selector}`);
  const bodyStart = start + marker.length;
  const end = stylesheet.indexOf("}", bodyStart);
  if (end < 0) throw new Error(`Unclosed CSS rule ${selector}`);
  return stylesheet.slice(bodyStart, end).replace(/\s+/g, " ").trim();
}

describe("dashboard window width contract", () => {
  it("keeps the native window and application canvas on the same finite range", () => {
    const window = tauriConfig.app.windows[0];
    const app = declarations(".app");

    expect(window).toMatchObject({
      width: 1100,
      minWidth: 840,
      maxWidth: 1440,
    });
    expect(window?.minWidth).toBeLessThanOrEqual(window?.width ?? 0);
    expect(window?.width).toBeLessThanOrEqual(window?.maxWidth ?? 0);
    expect(app).toContain("width: 100%;");
    expect(app).toContain("min-width: 840px;");
    expect(app).toContain("max-width: 1440px;");
  });

  it("bounds every variable header text surface while keeping icon controls fixed", () => {
    const scope = declarations(".header-scope");
    const note = declarations(".scan-note");
    const search = declarations(".search");
    const headerIcon = declarations(".header > .icon-btn");
    const rescan = declarations(".header > .btn.btn-small");
    const searchInput = declarations(".search input");

    expect(scope).toContain("min-width: 112px;");
    expect(scope).toContain("max-width: 220px;");
    expect(note).toContain("min-width: 64px;");
    expect(note).toContain("max-width: 240px;");
    expect(search).toContain("min-width: 180px;");
    expect(search).toContain("max-width: 240px;");
    expect(headerIcon).toContain("width: var(--control-height-small);");
    expect(headerIcon).toContain("min-width: var(--control-height-small);");
    expect(headerIcon).toContain("max-width: var(--control-height-small);");
    expect(rescan).toContain("width: 96px;");
    expect(rescan).toContain("min-width: 96px;");
    expect(rescan).toContain("max-width: 96px;");
    expect(searchInput).toContain("min-width: 0;");
    expect(searchInput).toContain("max-width: 100%;");
  });
});
