import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { DiffPreviewView } from "@/client/generated/host/commands";
import { diffWords } from "@/test-support/diffWords";
import {
  ChangesPreview,
  ContentDiffPreview,
} from "@/widgets/repository-list/ui/row/ChangePreview";

describe("repository-row change previews", () => {
  it("names the changed files by category, with what it could not show", () => {
    const html = renderToStaticMarkup(
      <ChangesPreview
        card={{
          count: 240,
          groups: [
            {
              category: "renamed",
              title: "Renamed",
              total: 239,
              files: [
                {
                  letter: "R",
                  path: "old/name.ts → new/name.ts",
                  label: "Renamed · staged + working tree",
                },
              ],
              more: "238 more renamed files",
            },
            {
              category: "new",
              title: "New",
              total: 1,
              files: [{ letter: "N", path: "new-file.ts", label: "New" }],
              more: null,
            },
          ],
          warning: "Rename detection stopped early",
          note: "Moves can be detected after staging",
        }}
      />,
    );

    expect(html).toContain('Changes</span><span class="change-preview-count">240');
    expect(html).toContain("old/name.ts → new/name.ts");
    expect(html).toContain("Renamed · staged + working tree");
    expect(html).toContain("238 more renamed files");
    expect(html).toContain('change-new">N</span>');
    expect(html).toContain(
      '<div class="change-preview-footer change-preview-error">Rename detection stopped early',
    );
    expect(html).toContain("Moves can be detected after staging");
  });

  /** As Rust sends a row's preview (`features/working_tree/preview.rs`). */
  const ready = (over: Partial<DiffPreviewView>): DiffPreviewView => ({
    path: "/code/x",
    phase: "ready",
    message: null,
    count: 0,
    files: [],
    footer: null,
    reading: "Reading a bounded diff preview…",
    none: "No textual diff is available.",
    ...over,
  });

  it("renders staged and working diff sides and discloses the preview limit", () => {
    const html = renderToStaticMarkup(
      <ContentDiffPreview
        preview={ready({
          count: 1,
          files: [
            {
              title: "src/old.ts → src/new.ts",
              staged: true,
              text: "@@ -1 +1 @@\n-old\n+new\n",
              words: diffWords({
                churn: "+1 −1",
                stagedHelp: "The indexed side — this is what a commit would include",
              }),
            },
            {
              title: "src/old.ts → src/new.ts",
              staged: false,
              text: "@@ -1 +1 @@\n-old\n+new\n",
              words: diffWords({ churn: "+2" }),
            },
          ],
          footer: "Previewing 1 of 9 files — open Details for the larger diff view",
        })}
      />,
    );

    expect(html).toContain("src/old.ts → src/new.ts");
    expect(html).toContain(">staged</span>");
    expect(html).toContain("The indexed side — this is what a commit would include");
    expect(html).toContain("diff-line diff-del");
    expect(html).toContain("diff-line diff-add");
    expect(html).toContain("Previewing 1 of 9 files");
  });

  it("renders New-file text in the lazy content preview without staging it", () => {
    const html = renderToStaticMarkup(
      <ContentDiffPreview
        preview={ready({
          files: [
            {
              title: "new/file.ts",
              staged: false,
              text: "@@ -0,0 +1,2 @@\n+one\n+two\n",
              words: diffWords({ churn: "+2" }),
            },
          ],
        })}
      />,
    );

    expect(html).toContain("new/file.ts");
    expect(html.match(/class="diff-line diff-add"/g)).toHaveLength(2);
    expect(html).toContain("+one");
    expect(html).not.toContain("preview not loaded");
  });

  it("keeps a failed diff distinct from an empty diff", () => {
    const failed = renderToStaticMarkup(
      <ContentDiffPreview
        preview={ready({ phase: "error", message: "Git could not read the diff" })}
      />,
    );
    const empty = renderToStaticMarkup(
      <ContentDiffPreview
        preview={ready({})}
      />,
    );

    expect(failed).toContain("Git could not read the diff");
    expect(empty).toContain("No textual diff is available");
  });
});
