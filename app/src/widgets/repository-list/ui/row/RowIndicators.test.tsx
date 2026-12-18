import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { ChangeSummary as Changes } from "@/client/generated/host/commands";
import { badge, drawnClient, row } from "@/test-support/clientFixture";
import { changeSummary } from "@/test-support/repositoryListFixture";
import { ChangeSummary, RepositoryBadge } from "@/widgets/repository-list/ui/row/RowIndicators";


const summary = (changes: Partial<Changes> | null) =>
  renderToStaticMarkup(
    <ChangeSummary
      row={row({ changes: changes && changeSummary(changes) })}
      client={drawnClient()}
    />,
  );

const labels = (html: string, className: string): string[] =>
  [...html.matchAll(new RegExp(`class="${className}"[^>]*>([^<]*)<\\/span>`, "g"))].map(
    (match) => match[1]!,
  );

describe("repository state badges", () => {
  it("draws a count as an icon and a number and keeps the words for the hover", () => {
    const html = renderToStaticMarkup(
      <RepositoryBadge
        underParent={false}
        badge={badge("stashes", "2", {
          help: "2 stashes. Show them",
          card: { title: "2 stashes", lines: [], note: null },
        })}
      />,
    );
    expect(html).toContain('aria-label="2 stashes. Show them"');
    expect(html).toMatch(/<\/svg>2<\/button>$/);
    expect(html).not.toContain(">2 stashes<");
  });

  it("names a work tree's main checkout unless it is drawn right above", () => {
    const tree = badge("linkedWorkTree", "work tree of app", { shortText: "work tree" });
    const draw = (underParent: boolean) =>
      renderToStaticMarkup(<RepositoryBadge badge={tree} underParent={underParent} />);
    expect(draw(true)).toContain(">work tree</span>");
    expect(draw(false)).toContain(">work tree of app</span>");
  });
});

describe("working-tree summary", () => {
  it("omits the accessory entirely for a clean repository", () => {
    expect(summary(null)).toBe("");
  });

  it("renders the file partition above text churn in fixed semantic slots", () => {
    const html = summary({
      categories: [
        { category: "new", text: "N3" },
        { category: "modified", text: "M5" },
      ],
      added: "+65",
      removed: "−29",
    });

    expect(labels(html, "change-summary-files-new")).toEqual(["N3"]);
    expect(labels(html, "change-summary-files-modified")).toEqual(["M5"]);
    expect(labels(html, "change-summary-additions")).toEqual(["+65"]);
    expect(labels(html, "change-summary-deletions")).toEqual(["−29"]);
    expect(html).toContain('aria-label="Files help. Show Changes"');
    expect(html).toContain('aria-label="Lines help. Show content diff"');
    const order = [
      "change-summary-file-icon",
      "change-summary-values change-summary-file-values",
      "change-summary-text-icon",
      "change-summary-values change-summary-text-values",
    ].map((part) => html.indexOf(part));
    expect(order).not.toContain(-1);
    expect(order).toEqual([...order].sort((a, b) => a - b));
  });

  it("keeps the line column in place when there is nothing in it", () => {
    const html = summary({ added: null, removed: null });
    expect(html).not.toContain("change-summary-additions");
    expect(html).not.toContain("change-summary-deletions");
    expect(html).toContain("change-summary-values change-summary-text-values");
  });

  it("keeps unknown line counts apart from none", () => {
    const html = summary({ added: null, removed: null, linesUnknown: true });
    expect(labels(html, "change-summary-unknown")).toEqual(["—"]);
  });

  it("marks an incomplete rename partition on the icon", () => {
    expect(summary({})).not.toContain("change-summary-warning");
    expect(summary({ renamesIncomplete: true })).toContain("change-summary-warning");
  });
});
