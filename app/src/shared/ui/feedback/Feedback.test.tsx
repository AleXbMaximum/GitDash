import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { Placeholder } from "@/shared/ui/feedback/Feedback";

describe("Placeholder", () => {
  it("carries no live-region role unless the caller says it changes by itself", () => {
    expect(renderToStaticMarkup(<Placeholder icon={null} title="Empty" />)).not.toContain("role=");
  });

  it("announces a failure as an alert and progress as a status", () => {
    expect(renderToStaticMarkup(<Placeholder icon={null} title="Failed" role="alert" />)).toContain(
      '<div class="placeholder" role="alert">',
    );
    expect(renderToStaticMarkup(<Placeholder icon={null} title="Busy" role="status" />)).toContain(
      '<div class="placeholder" role="status">',
    );
  });
});
