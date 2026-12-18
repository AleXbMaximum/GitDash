import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

const stylesheet = readFileSync(
  new URL("./repository-list.css", import.meta.url),
  "utf8",
);

function declarationsWithin(source: string, selector: string): string {
  const selectorPattern = selector
    .split("\n")
    .map((line) =>
      line.trim().replace(/[.*+?^${}()|[\]\\]/g, "\\$&"),
    )
    .join("\\s*\\n\\s*");
  const match = new RegExp(`(?:^|\\n)\\s*${selectorPattern}\\s*\\{`).exec(
    source,
  );
  if (!match) throw new Error(`Missing CSS rule ${selector}`);
  const bodyStart = match.index + match[0].length;
  const end = source.indexOf("}", bodyStart);
  if (end < 0) throw new Error(`Unclosed CSS rule ${selector}`);
  return source
    .slice(bodyStart, end)
    .replace(/\s+/g, " ")
    .replace(/\(\s+/g, "(")
    .replace(/\s+\)/g, ")")
    .trim();
}

function declarations(selector: string): string {
  return declarationsWithin(stylesheet, selector);
}

function atRuleBlock(marker: string): string {
  const start = stylesheet.indexOf(marker);
  if (start < 0) throw new Error(`Missing CSS at-rule ${marker}`);
  const bodyStart = stylesheet.indexOf("{", start) + 1;
  let depth = 1;

  for (let index = bodyStart; index < stylesheet.length; index += 1) {
    if (stylesheet[index] === "{") depth += 1;
    if (stylesheet[index] === "}") depth -= 1;
    if (depth === 0) return stylesheet.slice(bodyStart, index);
  }

  throw new Error(`Unclosed CSS at-rule ${marker}`);
}

function declarationNames(body: string): string[] {
  return Array.from(body.matchAll(/(?:^|;)\s*([a-z-]+)\s*:/g)).flatMap(
    (match) => (match[1] === undefined ? [] : [match[1]]),
  );
}

describe("repository row column contract", () => {
  it("uses one explicit grid for identity, two-line activity, actions, and far-right Changes", () => {
    const row = declarations(".row");
    const resultRow = declarations(".row.row-has-result");

    expect(row).toContain("display: grid;");
    expect(row).toContain("14px minmax(320px, 1000px) 64px 190px 124px;");
    expect(resultRow).toContain(
      "14px minmax(200px, 500px) minmax(240px, 564px) 190px 124px;",
    );
  });

  it("puts fixed-position status and time above a full-width message", () => {
    const activity = declarations(".row-activity");
    const status = declarations(".row-activity-status");
    const result = declarations(".row-result");
    const resultSurface = declarations(".row-result > .result");
    const time = declarations(".row-time");

    expect(activity).toContain(
      "grid-template-rows: repeat(2, minmax(0, 1fr));",
    );
    expect(status).toContain(
      "grid-template-columns: minmax(0, 1fr) 12px 64px;",
    );
    expect(status).toContain("column-gap: 4px;");
    expect(result).toContain("justify-content: flex-start;");
    expect(resultSurface).toContain("width: 100%;");
    expect(resultSurface).toContain("max-width: 100%;");
    expect(time).toContain("width: 64px;");
    expect(time).toContain("min-width: 64px;");
    expect(time).toContain("max-width: 64px;");
    expect(time).toContain("text-align: left;");
  });

  it("fixes every non-text rail and bounds every variable text surface", () => {
    const checkbox = declarations(".row-check");
    const details = declarations(".row-details");
    const path = declarations(".row-path");
    const activity = declarations(".row-activity");
    const actions = declarations(".row-actions");
    const actionGlyph = declarations(".action-glyph");
    const actionIcon = declarations(".action-glyph > svg");
    const actionCount = declarations(".count-ahead,\n.count-behind");
    const changes = declarations(".change-summary-slot");
    const rowMini = declarations(".row .mini");
    const changesIcon = declarations(".change-summary-icon");

    expect(checkbox).toContain("width: 14px;");
    expect(checkbox).toContain("min-width: 14px;");
    expect(checkbox).toContain("max-width: 14px;");
    expect(details).toContain("min-width: 0;");
    expect(details).toContain("max-width: 100%;");
    expect(path).toContain("min-width: 0;");
    expect(path).toContain("max-width: 100%;");
    expect(activity).toContain("min-width: 0;");
    expect(activity).toContain("max-width: 100%;");
    expect(actions).toContain("width: 190px;");
    expect(actions).toContain("min-width: 190px;");
    expect(actions).toContain("max-width: 190px;");
    expect(actionGlyph).toContain("min-width: 0;");
    expect(actionGlyph).toContain("max-width: 100%;");
    expect(actionIcon).toContain("width: 15px;");
    expect(actionIcon).toContain("min-width: 15px;");
    expect(actionIcon).toContain("max-width: 15px;");
    expect(actionCount).toContain("min-width: 0;");
    expect(actionCount).toContain("max-width: 26px;");
    expect(changes).toContain("width: 124px;");
    expect(changes).toContain("min-width: 124px;");
    expect(changes).toContain("max-width: 124px;");
    expect(rowMini).toContain("width: 18px;");
    expect(rowMini).toContain("min-width: 18px;");
    expect(rowMini).toContain("max-width: 18px;");
    expect(changesIcon).toContain("width: 12px;");
    expect(changesIcon).toContain("min-width: 12px;");
    expect(changesIcon).toContain("max-width: 12px;");
  });

  it("reserves Changes and keeps each value group directly after its icon", () => {
    expect(declarations(".change-summary-slot")).toContain("width: 124px;");
    expect(declarations(".change-summary")).toContain("width: 100%;");
    expect(declarations(".change-summary-band")).toContain(
      "grid-template-columns: 12px minmax(0, 1fr);",
    );
    expect(declarations(".change-summary-band")).toContain("column-gap: 4px;");
    expect(declarations(".change-summary-values")).toContain("grid-column: 2;");
    expect(declarations(".change-summary-values")).toContain("display: flex;");
  });

  it("keeps the shared pin toggle compact and gives its pressed state a stable accent", () => {
    const pin = declarations(".repository-pin");
    const pressed = declarations(
      '.repository-pin[aria-pressed="true"],\n.repository-pin[aria-pressed="true"]:hover',
    );

    expect(pin).toContain("width: 18px;");
    expect(pin).toContain("min-width: 18px;");
    expect(pin).toContain("max-width: 18px;");
    expect(pin).toContain("height: 18px;");
    expect(pin).toContain("min-height: 18px;");
    expect(pin).toContain("max-height: 18px;");
    expect(pin).toContain("flex: none;");
    expect(pressed).toContain("color: var(--c-orange);");
  });

  it("indents only child identity without narrowing its shared information columns", () => {
    expect(declarations(".row-child")).not.toContain("padding-left:");
    expect(declarations(".row-child > .row-check")).toContain(
      "translateX(20px)",
    );
    expect(declarations(".row-child > .row-details")).toContain(
      "padding-left: 20px;",
    );
  });

  it("bounds variable group and workspace labels and fixes the footer command rail", () => {
    const group = declarations(".group-title");
    const groupCount = declarations(".group-count");
    const workspace = declarations(".chip-workspace");
    const workspaceMenu = declarations(".chip-workspace-menu");
    const chipCount = declarations(".workspacebar .chip-count");
    const filterChip = declarations(".workspacebar .chip-filter");
    const filterSort = declarations(".filter-sort");
    const filterHidden = declarations(".filter-hidden");
    const batch = declarations(".batch-actions");
    const batchCheckbox = declarations('.batch-actions input[type="checkbox"]');
    const batchLabel = declarations(".batch-action-label");
    const footerSelection = declarations(".footer-selection");

    expect(group).toContain("min-width: 80px;");
    expect(group).toContain("max-width: min(60vw, 420px);");
    expect(group).toContain("margin: 0;");
    expect(group).toContain("text-overflow: ellipsis;");
    expect(groupCount).toContain("width: 32px;");
    expect(groupCount).toContain("min-width: 32px;");
    expect(groupCount).toContain("max-width: 32px;");
    expect(workspace).toContain("min-width: 96px;");
    expect(workspace).toContain("max-width: 220px;");
    expect(workspaceMenu).toContain("width: 22px;");
    expect(workspaceMenu).toContain("min-width: 22px;");
    expect(workspaceMenu).toContain("max-width: 22px;");
    expect(chipCount).toContain("width: 28px;");
    expect(chipCount).toContain("min-width: 28px;");
    expect(chipCount).toContain("max-width: 28px;");
    expect(filterChip).toContain("min-width: 64px;");
    expect(filterChip).toContain("max-width: 132px;");
    expect(filterSort).not.toContain("width:");
    expect(declarations(".filter-statuses .chip-filter")).toContain("width: max-content;");
    expect(declarations(".chip-count")).not.toContain("width:");
    expect(declarations(".chip-filter")).toContain("gap: var(--space-xs);");
    expect(filterHidden).toContain("width: 96px;");
    expect(filterHidden).toContain("min-width: 96px;");
    expect(filterHidden).toContain("max-width: 96px;");
    expect(batch).toContain(
      "grid-template-columns: 120px 104px 104px 104px 96px;",
    );
    expect(batch).toContain("width: 540px;");
    expect(batch).toContain("min-width: 540px;");
    expect(batch).toContain("max-width: 540px;");
    expect(batchCheckbox).toContain("width: 16px;");
    expect(batchCheckbox).toContain("min-width: 16px;");
    expect(batchCheckbox).toContain("max-width: 16px;");
    expect(batchLabel).toContain("min-width: 0;");
    expect(batchLabel).toContain("max-width: 100%;");
    expect(footerSelection).toContain("min-width: 88px;");
    expect(footerSelection).toContain("max-width: 112px;");
  });
});

describe("repository card layout contract", () => {
  it("keeps list-only separators and focus treatment inside the layout wrapper", () => {
    expect(
      declarations(".repository-items-list > .row:not(:last-child)::after"),
    ).toContain("left: 42px;");
    expect(
      declarations(".repository-items-list > .row:focus-visible"),
    ).toContain("outline-offset: -2px;");
    expect(stylesheet).not.toContain(
      ".content-list > section > .row:not(:last-child)::after",
    );
    expect(stylesheet).not.toContain(
      ".content-list > section > .row:focus-visible",
    );
  });

  it("uses a dense auto-fill grid with two, three, and four columns across the supported window", () => {
    const cards = declarations(".repository-items-cards");

    expect(cards).toContain("display: grid;");
    expect(cards).toContain(
      "grid-template-columns: repeat(auto-fill, minmax(296px, 1fr));",
    );
    expect(cards).toContain("align-items: start;");
    expect(cards).toContain("gap: 6px;");
    expect(cards).toContain("padding: 6px;");
    expect(cards).not.toContain("overflow");

    const columnsAt = (width: number) =>
      Math.floor((width - 2 * 6 + 6) / (296 + 6));
    const cardWidthAt = (width: number) => {
      const columns = columnsAt(width);
      return (width - 2 * 6 - (columns - 1) * 6) / columns;
    };

    expect(columnsAt(840)).toBe(2);
    expect(columnsAt(923)).toBe(3);
    expect(columnsAt(1440)).toBe(4);
    expect(cardWidthAt(840)).toBe(411);
    expect(cardWidthAt(923)).toBeCloseTo(299.67, 2);
    expect(cardWidthAt(1440)).toBe(352.5);
  });

  it("keeps every card at the same exact two-row height when a receipt appears", () => {
    const card = declarations(".repository-card");
    const details = declarations(".repository-card > .repository-card-details");
    const footer = declarations(".repository-card > .repository-card-footer");

    expect(card).toContain("display: grid;");
    expect(card).toContain("grid-template-columns: 14px minmax(0, 1fr);");
    expect(card).toContain("grid-template-rows: 40px 30px;");
    expect(card).toContain("column-gap: 6px;");
    expect(card).toContain("row-gap: 4px;");
    expect(card).toContain("height: 88px;");
    expect(card).toContain("min-height: 88px;");
    expect(card).toContain("max-height: 88px;");
    expect(card).toContain("padding: 6px;");
    expect(card).not.toContain("grid-template-areas:");
    expect(card).not.toContain("min-height: 128px;");
    expect(card).toContain("box-shadow: none;");
    expect(card).not.toContain("backdrop-filter:");
    expect(card).not.toContain("transform:");

    const exactHeight = 2 + 2 * 6 + 40 + 4 + 30;
    expect(exactHeight).toBe(88);

    expect(declarations(".repository-card > .repository-card-check")).toContain(
      "grid-column: 1;",
    );
    expect(details).toContain("grid-column: 2;");
    expect(details).toContain("grid-row: 1;");
    expect(details).toContain("height: 40px;");
    expect(details).toContain("max-height: 40px;");
    expect(details).toContain("overflow: hidden;");
    expect(footer).toContain("grid-column: 1 / -1;");
    expect(footer).toContain("grid-row: 2;");
    expect(footer).toContain("height: 30px;");
    expect(footer).toContain("max-height: 30px;");
    expect(footer).toContain("overflow: hidden;");
    expect(stylesheet).not.toContain(
      ".repository-card > .repository-card-receipt",
    );
    expect(stylesheet).not.toContain(".repository-card > .row-activity");
  });

  it("fits the complete footer exactly inside the 296px minimum card", () => {
    const footer = declarations(".repository-card > .repository-card-footer");
    const changes = declarations(
      ".repository-card-footer > .repository-card-change-summary",
    );
    const actions = declarations(
      ".repository-card-footer > .repository-card-actions",
    );

    expect(
      declarations(".repository-card > .repository-card-check"),
    ).toContain("width: 14px;");
    expect(footer).toContain("gap: 6px;");
    expect(footer).toContain("min-width: 0;");
    expect(changes).toContain("min-width: 0;");
    expect(changes).toContain("max-width: 110px;");
    expect(changes).toContain("flex: 1 1 110px;");
    expect(actions).toContain("width: 166px;");
    expect(actions).toContain("min-width: 166px;");
    expect(actions).toContain("max-width: 166px;");
    expect(actions).toContain("margin-left: auto;");

    const minimumInnerWidth = 296 - 2 * 6 - 2;
    expect(166 + 6 + 110).toBe(minimumInnerWidth);
  });

  it("keeps card actions labelled while narrowing only their card presentation", () => {
    const action = declarations(".repository-card .action");
    const details = declarations(".repository-card .action-framed");
    const remediation = declarations(".repository-card .state-exit");

    expect(action).toContain("width: 38px;");
    expect(action).toContain("min-width: 38px;");
    expect(action).toContain("max-width: 38px;");
    expect(details).toContain("width: 40px;");
    expect(details).toContain("border: 0;");
    expect(details).toContain(
      "border-inline-start: 1px solid var(--border-soft);",
    );
    expect(details).toContain("border-radius: 0;");
    expect(remediation).toContain("width: 122px;");
    expect(3 * 38 + 40 + 3 * 4).toBe(166);
    expect(122 + 40 + 4).toBe(166);
    expect(action).not.toContain("display: none;");
    expect(declarations(".action-label")).not.toContain("display: none;");
  });

  it("bounds heading and location text and keeps Pin at the quiet trailing edge", () => {
    const heading = declarations(".repository-card-heading");
    const title = declarations(".repository-card-title");
    const location = declarations(".repository-card-location");
    const path = declarations(".repository-card-path");
    const pin = declarations(".repository-card-heading > .repository-pin");

    expect(heading).toContain("flex-wrap: nowrap;");
    expect(heading).toContain("height: 18px;");
    expect(heading).toContain("max-height: 18px;");
    expect(heading).toContain("overflow: hidden;");
    expect(title).toContain("min-width: 64px;");
    expect(title).toContain("overflow: hidden;");
    expect(title).toContain("text-overflow: ellipsis;");
    expect(title).toContain("white-space: nowrap;");
    expect(location).toContain(
      "grid-template-columns: 18px minmax(0, 1fr) 64px;",
    );
    expect(location).toContain("height: 18px;");
    expect(location).toContain("max-height: 18px;");
    expect(location).toContain("overflow: hidden;");
    expect(path).toContain("min-width: 0;");
    expect(path).toContain("text-overflow: ellipsis;");
    expect(pin).toContain("order: 99;");
    expect(pin).toContain("margin-left: auto;");
  });

  it("replaces path and time with a receipt inside the fixed location row", () => {
    const receipt = declarations(
      ".repository-card-location > .repository-card-receipt",
    );

    expect(receipt).toContain("grid-column: 2 / -1;");
    expect(receipt).toContain("display: flex;");
    expect(receipt).toContain("min-width: 0;");
    expect(receipt).toContain("height: 18px;");
    expect(receipt).toContain("min-height: 18px;");
    expect(receipt).toContain("max-height: 18px;");
    expect(receipt).toContain("overflow: hidden;");
    expect(stylesheet).not.toContain(
      ".repository-card > .repository-card-receipt",
    );
  });

  it("keeps focus rings visible inside the clipped fixed-height tracks", () => {
    const focus = declarations(
      ".repository-card\n  :is(.mini, .chip-button, .action, .state-exit-button, .result-more):focus-visible",
    );

    expect(focus).toContain("outline-offset: -2px;");
  });

  it("uses a card-local child marker without carrying over the list indent", () => {
    expect(declarations(".repository-card-child")).toContain(
      "border-inline-start: 3px solid var(--border-strong);",
    );
    expect(
      declarations(".repository-card-child > .repository-card-check"),
    ).toContain("transform: none;");
    expect(
      declarations(".repository-card-child > .repository-card-details"),
    ).toContain("padding-left: 0;");
  });

  it("compresses card spacing only at short window heights", () => {
    const shortHeight = atRuleBlock("@media (max-height: 620px)");
    const cards = declarationsWithin(shortHeight, ".repository-items-cards");
    const card = declarationsWithin(shortHeight, ".repository-card");

    expect(declarationNames(cards)).toEqual(["gap", "padding"]);
    expect(declarationNames(card)).toEqual([
      "column-gap",
      "row-gap",
      "padding-top",
      "padding-bottom",
    ]);
    expect(card).not.toContain("min-height:");
    expect(card).not.toMatch(/(?:^| )height:/);
  });
});

describe("batch checkbox, quiet verbs and compact rows", () => {
  it("draws the tick without the system accent and gives it a 24px target in a 14px column", () => {
    const box = declarations(".batch-check");
    const input = declarations(".batch-check > input");

    expect(box).toContain("width: 14px;");
    expect(box).toContain("height: 14px;");
    expect(declarations(".batch-check::before")).toContain("inset: -5px;");
    // 4px of row padding to the left, 6px of the 8px column gap to the right: 24px across.
    expect(declarations(".row .batch-check::before")).toContain("inset: -5px -6px -5px -4px;");
    expect(input).toContain("appearance: none;");
    expect(input).not.toContain("accent-color");
    expect(declarations(".batch-check > input:is(:checked, :indeterminate)")).toContain(
      "border-color: var(--text-2);",
    );
    expect(stylesheet).not.toMatch(/accent-color:\s*auto/);
  });

  it("widens the activity tracks for a receipt and for nothing else", () => {
    // The remote-age mark fits the 64px time rail. A row that took the receipt's tracks for
    // it gave up a third of its identity line, and the branch name with it.
    expect(stylesheet.match(/minmax\(200px, 500px\)/g)).toHaveLength(1);
  });

  it("makes state badges give way before the name, and the branch last of all", () => {
    for (const line of [".row-details > .row-line:first-child", ".repository-card-heading"]) {
      expect(declarations(`${line} > :is(.chip, .badge)`)).toContain("flex: 0 1e12 auto;");
      expect(declarations(`${line} > .chip-owner`)).toContain("flex-shrink: 1e6;");
      expect(declarations(`${line} > .chip-button`)).toContain("flex-shrink: 1;");
    }
    expect(declarations(".row-title")).toContain("flex: 0 1e6 auto;");
    expect(declarations(".repository-card-title")).toContain("flex: 1 1e6 120px;");
    // A count cut short is a different count.
    expect(
      declarations(
        ".hover-card-trigger.count-badge,\n" +
          ".row-details > .row-line:first-child > .count-badge,\n" +
          ".repository-card-heading > .count-badge",
      ),
    ).toContain("flex: none;");
  });

  it("quiets only an enabled idle verb's icon, and restores it on hover or focus", () => {
    expect(declarations(".action-quiet:not(:disabled) > .action-glyph")).toBe(
      "color: var(--text-3);",
    );
    expect(
      declarations(
        ":is(.row, .repository-card):is(:hover, :focus-within) .action-quiet > .action-glyph,\n" +
          ".action-quiet:is(:hover, :focus-visible) > .action-glyph",
      ),
    ).toBe("color: inherit;");
  });

  it("folds the location line beside the identity line only under the compact list root", () => {
    expect(declarations(".content-list-compact .row")).toContain("min-height: 28px;");
    expect(declarations(".content-list-compact .row-details")).toContain(
      "flex-direction: row;",
    );
    expect(declarations(".content-list-compact .row-details > .row-line:last-child")).toContain(
      "flex: 1 1 0;",
    );
    expect(
      declarations(".content-list-compact :is(.action-label, .state-exit-solution)"),
    ).toContain("clip-path: inset(50%);");
    expect(stylesheet).not.toContain(".content-list-compact .repository-card");
  });
});
