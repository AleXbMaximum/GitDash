/** `other` is an unsupported host, a test, or the moment before the host has answered. */
export const RUNTIME_PLATFORMS = ["windows", "other"] as const;

export type RuntimePlatform = (typeof RUNTIME_PLATFORMS)[number];

export const IOS27_VISUAL_LANGUAGE = "ios27" as const;

export type VisualLanguage = typeof IOS27_VISUAL_LANGUAGE;

/**
 * Presentation has two independent inputs: the operating system owns native behavior, while
 * GitDash's iOS 27-inspired visual language is shared wherever the host can render it faithfully.
 */
export interface PresentationPlatform {
  readonly runtimePlatform: RuntimePlatform;
  readonly visualLanguage: VisualLanguage;
}

/** Build the immutable presentation description for one host-authoritative runtime. */
export function createPresentationPlatform(
  runtimePlatform: RuntimePlatform,
): PresentationPlatform {
  return {
    runtimePlatform,
    visualLanguage: IOS27_VISUAL_LANGUAGE,
  };
}

let presentationPlatform = createPresentationPlatform("other");

/** Configure once the native host reports the runtime; the safe pre-bootstrap state is `other`. */
export function configurePresentationPlatform(runtimePlatform: RuntimePlatform): void {
  presentationPlatform = createPresentationPlatform(runtimePlatform);
}

export function getPresentationPlatform(): PresentationPlatform {
  return presentationPlatform;
}
