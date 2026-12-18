// The Git output pane: what GitDash actually ran.
//
// Every other surface in this window reports outcomes — a row is behind, a push was
// refused, a merge stopped. This one reports *commands*, because when an outcome is
// surprising the next question is always the same: what did it run, against which
// repository, and what did git say back.
//
// Two levels, and the second is off by default. Every engine invocation is recorded for
// free — the argv is assembled in this process, so there is nothing to pay for. The git
// commands behind it cost one stderr line per git process, and a scan of three hundred
// repositories is several thousand of them, so `--trace-git` rides along only while this
// switch is on.

import { useState } from "react";
import type { EngineLogEntry, GitLogWords, Intent } from "@/client/generated/host/commands";
import { DialogShell, useDialogKeyboardOwnership } from "@/shared/ui/dialog/Dialog";

export function GitLogDialog({
  words,
  entries,
  tracing,
  send,
  onDismiss,
}: {
  words: GitLogWords;
  entries: readonly EngineLogEntry[];
  tracing: boolean;
  send: (intent: Intent) => void;
  onDismiss: () => void;
}) {
  // The entry object, not its timestamp: two calls issued in the same tick — the staged
  // and unstaged diff reads always are — record the same reading, and a shared number
  // expanded both rows at once. Entries are pushed once and never mutated, so reference
  // equality is unique per call and stable across renders.
  const [expanded, setExpanded] = useState<EngineLogEntry | null>(null);
  useDialogKeyboardOwnership(onDismiss);
  // Newest first: the reason you opened this is the thing that just happened.
  const newestFirst = [...entries].reverse();

  return (
    <DialogShell title={words.title} onDismiss={onDismiss} dismissOnBackdrop={false}>
      <div className="dialog-message">{words.message}</div>
      <div className="gitlog-controls">
        <label className="gitlog-toggle">
          <input
            type="checkbox"
            checked={tracing}
            onChange={(e) => send({ kind: "setGitTracing", on: e.target.checked })}
          />
          {words.tracing}
        </label>
        <span className="spacer" />
        <button type="button" className="link" onClick={() => send({ kind: "clearGitLog" })}>
          {words.clear}
        </button>
      </div>

      <div className="gitlog">
        {newestFirst.length === 0 ? (
          <div className="gitlog-empty">{words.empty}</div>
        ) : (
          newestFirst.map((entry, index) => (
            <GitLogRow
              key={`${entry.at}-${index}`}
              entry={entry}
              open={expanded === entry}
              onToggle={() => setExpanded(expanded === entry ? null : entry)}
            />
          ))
        )}
      </div>

      <div className="dialog-actions">
        <button type="button" className="btn btn-primary" onClick={onDismiss}>
          {words.close}
        </button>
      </div>
    </DialogShell>
  );
}

function GitLogRow({
  entry,
  open,
  onToggle,
}: {
  entry: EngineLogEntry;
  open: boolean;
  onToggle: () => void;
}) {
  const { row } = entry;
  const detail = row.detail !== null;
  return (
    <div className={`gitlog-entry${entry.ok ? "" : " gitlog-entry-failed"}`}>
      <button
        type="button"
        className="gitlog-line"
        title={row.hint}
        aria-expanded={detail ? open : undefined}
        disabled={!detail}
        onClick={detail ? onToggle : undefined}
      >
        <span className="gitlog-time">{row.time}</span>
        <span className="gitlog-command">{row.command}</span>
        <span className="spacer" />
        {row.gitCount !== null ? <span className="gitlog-count">{row.gitCount}</span> : null}
        <span className="gitlog-ms">{row.duration}</span>
      </button>
      {open && detail ? <pre className="gitlog-detail">{row.detail}</pre> : null}
    </div>
  );
}
