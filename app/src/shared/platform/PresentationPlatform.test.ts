import { afterEach, describe, expect, it } from "vitest";
import {
  IOS27_VISUAL_LANGUAGE,
  configurePresentationPlatform,
  createPresentationPlatform,
  getPresentationPlatform,
  type RuntimePlatform,
} from "@/shared/platform/PresentationPlatform";

describe("presentation platform", () => {
  afterEach(() => {
    configurePresentationPlatform("other");
  });

  it("starts from a safe runtime-neutral state", () => {
    expect(getPresentationPlatform()).toEqual({
      runtimePlatform: "other",
      visualLanguage: IOS27_VISUAL_LANGUAGE,
    });
  });

  it.each(["windows", "other"] satisfies RuntimePlatform[])(
    "keeps the iOS 27 visual language independent from the %s runtime",
    (runtimePlatform) => {
      expect(createPresentationPlatform(runtimePlatform)).toEqual({
        runtimePlatform,
        visualLanguage: IOS27_VISUAL_LANGUAGE,
      });
    },
  );

  it.each(["windows", "other"] satisfies RuntimePlatform[])(
    "stores the host-authoritative %s runtime without changing the visual language",
    (runtimePlatform) => {
      configurePresentationPlatform(runtimePlatform);

      expect(getPresentationPlatform()).toEqual({
        runtimePlatform,
        visualLanguage: IOS27_VISUAL_LANGUAGE,
      });
    },
  );
});
