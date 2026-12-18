import type { Phrase } from "@/client/generated/host/commands";

/** A sentence from Rust whose marked words are drawn as code or emphasis. */
export function PhraseText({ phrase }: { phrase: Phrase }) {
  return (
    <>
      {phrase.map((span, at) =>
        span.mark === "code" ? (
          <code key={at}>{span.text}</code>
        ) : span.mark === "strong" ? (
          <strong key={at}>{span.text}</strong>
        ) : (
          span.text
        ),
      )}
    </>
  );
}
