// The diff pane: every changed file's body in one scroll, the change list as its index.
//
// Colouring only: no side-by-side comparison, no intra-line highlighting, no staging of
// individual hunks. What this answers is "what did I just change", not "be a git client for
// me"; every one of those additions would turn this popup into a different piece of
// software.

import { useEffect, useRef } from "react";
import { File, TriangleAlert } from "lucide-react";
import { DiffBody } from "@/entities/change/ui/DiffBody";
import type { DiffPaneWords, FileDiffEntry } from "@/client/generated/host/commands";
import { Badge, Placeholder } from "@/shared/ui/feedback/Feedback";

export function DiffView({
  entries,
  isLoading,
  error = null,
  onRetry,
  target,
  focusStamp,
  onEdit,
  words,
  churn,
}: {
  entries: FileDiffEntry[] | null;
  /** The pane's own sentences and the lines added and removed over every file, from Rust. */
  words: DiffPaneWords;
  churn: string;
  isLoading: boolean;
  /** Why the last read produced no diff; only consulted while `entries` is null. */
  error?: string | null;
  onRetry?: () => void;
  target: string | null;
  /** Bumped on every click in the change list, so a repeat click scrolls again */
  focusStamp: number;
  onEdit?: (file: string) => void;
}) {
  /// One element per file section, keyed as the change list is, so a click in the change list can
  /// scroll straight to it
  const sections = useRef(new Map<string, HTMLElement>());

  /// The scroll still owed for the current target. Scrolling on every render instead would
  /// mean each stage / unstage — which reloads the diffs — yanks the pane back to wherever
  /// was last clicked; this scrolls once per click, waiting only for the section to exist.
  const pending = useRef<string | null>(null);
  useEffect(() => {
    pending.current = target;
  }, [target, focusStamp]);
  useEffect(() => {
    if (!pending.current) return;
    const el = sections.current.get(pending.current);
    if (el) {
      el.scrollIntoView({ block: "start" });
      pending.current = null;
    }
  });

  return (
    <div className="pane">
      <div className="pane-title">
        <span className="pane-title-text">Diff</span>
        {entries && entries.length > 0 ? (
          <span className="pane-count">{entries.length}</span>
        ) : null}
        {churn ? <span className="pane-churn">{churn}</span> : null}
        <span className="spacer" />
        {isLoading ? <span className="spin">◌</span> : null}
      </div>
      <div className="pane-scroll">
        {entries === null ? (
          isLoading ? (
            <Placeholder icon={<span className="spin">◌</span>} title="Reading the diff…" />
          ) : (
            <Placeholder
              icon={<TriangleAlert size={22} />}
              title={words.failed}
              description={error ?? (onRetry ? words.noReason : undefined)}
              action={
                onRetry ? (
                  <div className="placeholder-actions">
                    <button type="button" className="btn" onClick={onRetry}>
                      Retry
                    </button>
                  </div>
                ) : undefined
              }
            />
          )
        ) : entries.length === 0 ? (
          <Placeholder
            icon={<File size={22} />}
            title="No changes"
            description={words.clean}
          />
        ) : (
          entries.map((entry) => {
            const key = entry.key;
            return (
              <section
                key={key}
                className={`diff-file${target === key ? " diff-file-active" : ""}`}
                ref={(el) => {
                  if (el) sections.current.set(key, el);
                  else sections.current.delete(key);
                }}
              >
                <div className="diff-file-header">
                  <span className="diff-file-name" title={entry.file}>
                    {entry.file}
                  </span>
                  {entry.staged ? (
                    <Badge
                      text="staged"
                      color="green"
                      title={entry.words.stagedHelp ?? undefined}
                    />
                  ) : null}
                  <span className="spacer" />
                  {entry.words.churn ? (
                    <span className="pane-churn">{entry.words.churn}</span>
                  ) : null}
                  {onEdit ? (
                    <button
                      type="button"
                      className="link"
                      onClick={() => onEdit(entry.file)}
                    >
                      Edit working copy
                    </button>
                  ) : null}
                </div>
                <DiffBody text={entry.text} words={entry.words} />
              </section>
            );
          })
        )}
      </div>
    </div>
  );
}
