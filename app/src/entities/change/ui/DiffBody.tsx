import type { DiffWords } from "@/client/generated/host/commands";

/** The text is the engine's; the note and the cut are Rust's (`gitdash_rules::change::diff`). */
export function DiffBody({ text, words }: { text: string; words: DiffWords }) {
  if (words.note !== null) {
    return <div className="diff-note">{words.note}</div>;
  }
  return (
    <div className="diff-body">
      <div className="diff">
        {text.split("\n").map((line, index) => (
          <div key={index} className={`diff-line diff-${lineKind(line)}`}>
            {line === "" ? " " : line}
          </div>
        ))}
        {words.cut !== null ? <div className="diff-truncated">{words.cut}</div> : null}
      </div>
    </div>
  );
}

/**
 * Additions and deletions get a background rather than only a text colour. On a full screen
 * of monospace, direction should not require staring at the leftmost column throughout.
 */
function lineKind(line: string): string {
  if (line.startsWith("@@")) return "hunk";
  if (line.startsWith("+")) return "add";
  if (line.startsWith("-")) return "del";
  return "ctx";
}
