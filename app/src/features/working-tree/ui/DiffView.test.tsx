import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { DiffView } from "@/features/working-tree/ui/DiffView";
import { diffWords, paneWords } from "@/test-support/diffWords";

describe("untracked diff summaries", () => {
  it("shows empty-baseline churn and the new file body by default", () => {
    const html = renderToStaticMarkup(
      <DiffView
        entries={[
          {
            key: "work:new/code.ts",
            staged: false,
            file: "new/code.ts",
            text: "@@ -0,0 +1,3 @@\n+one\n+two\n+three\n",
            words: diffWords({ churn: "+3" }),
          },
          {
            key: "work:new/image.bin",
            staged: false,
            file: "new/image.bin",
            text: "",
            words: diffWords({ churn: "+3", note: "Binary file — no text diff" }),
          },
        ]}
        words={paneWords}
        churn="+6"
        isLoading={false}
        target={null}
        focusStamp={0}
      />,
    );

    expect(html.match(/class="pane-churn">\+3<\/span>/g)).toHaveLength(2);
    expect(html).toContain('class="pane-churn">+6</span>');
    expect(html).toContain('class="diff-line diff-hunk"');
    expect(html.match(/class="diff-line diff-add"/g)).toHaveLength(3);
    expect(html).toContain("+one");
    expect(html).toContain("+three");
    expect(html).toContain("Binary file — no text diff");
    expect(html).not.toContain("preview not loaded");
  });
});
