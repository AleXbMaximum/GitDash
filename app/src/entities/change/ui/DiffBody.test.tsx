import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { DiffBody } from "@/entities/change/ui/DiffBody";
import { diffWords } from "@/test-support/diffWords";

// The notes and the cut are Rust's, and tested there (`change::diff::tests`). Here only that the
// text is drawn by kind of line, and that a note stands in for it.
describe("DiffBody", () => {
  it("classifies patch lines and shows the cut Rust sends", () => {
    const html = renderToStaticMarkup(
      <DiffBody
        text={"@@ -1 +1 @@\n-old\n+new\n same"}
        words={diffWords({ cut: "… truncated" })}
      />,
    );

    expect(html).toContain('class="diff-line diff-hunk"');
    expect(html).toContain('class="diff-line diff-del"');
    expect(html).toContain('class="diff-line diff-add"');
    expect(html).toContain('class="diff-line diff-ctx"');
    expect(html).toContain("… truncated");
  });

  it("shows the note instead of the text", () => {
    const html = renderToStaticMarkup(
      <DiffBody text="" words={diffWords({ note: "Binary file" })} />,
    );
    expect(html).toContain("Binary file");
    expect(html).not.toContain("diff-line");
  });

  it("renders New-file text as an empty-baseline addition patch", () => {
    const html = renderToStaticMarkup(
      <DiffBody
        text={"@@ -0,0 +1,2 @@\n+one\n+two\n"}
        words={diffWords()}
      />,
    );

    expect(html).toContain('class="diff-line diff-hunk"');
    expect(html.match(/class="diff-line diff-add"/g)).toHaveLength(2);
    expect(html).toContain("+one");
    expect(html).toContain("+two");
  });
});
