import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { ResultLabel, ResultStatusMark } from "@/entities/operation/ui/ResultLabel";
import { receipt } from "@/test-support/clientFixture";

describe("operation result label", () => {
  it("keeps the established inline status-plus-message label by default", () => {
    const html = renderToStaticMarkup(<ResultLabel result={receipt()} />);

    expect(html).toContain('<span class="result-glyph">✓</span>');
    expect(html).toContain('<span class="result-text">main: pushed 1 commit to origin</span>');
  });

  it("can render only the message without losing the receipt reading affordance", () => {
    const html = renderToStaticMarkup(
      <ResultLabel result={receipt({ gitSays: "remote: accepted" })} showStatus={false} />,
    );

    expect(html).toContain('class="result result-ok result-more"');
    expect(html).toContain('<span class="result-text">main: pushed 1 commit to origin</span>');
    expect(html).not.toContain('class="result-glyph"');
    expect(html).toContain('<span class="result-hint" aria-hidden="true">⋯</span>');
  });

  it("exports the same tone mark for a two-line owner", () => {
    const html = renderToStaticMarkup(<ResultStatusMark result={receipt()} />);

    expect(html).toContain('class="result-status-mark result-ok" aria-hidden="true"');
    expect(html).toContain('<span class="result-glyph">✓</span>');
  });
});
