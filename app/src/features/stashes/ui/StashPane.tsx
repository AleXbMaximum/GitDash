// The stash — one of the left column's sources.
//
// It answers the same question the change list answers for the working tree — *which files* —
// in the same shape: the stack on top, and the selected entry's files as a tree below it,
// each one clickable through to its diff. What it says and what its buttons do are Rust's.

import { useEffect, type KeyboardEvent as ReactKeyboardEvent } from "react";
import { Inbox, TriangleAlert } from "lucide-react";
import type { DetailsAct, Intent, StashesView } from "@/client/generated/host/commands";
import { Placeholder } from "@/shared/ui/feedback/Feedback";
import { PathTree } from "@/entities/change/ui/PathTree";

export function StashPane({
  view,
  free,
  stashTarget,
  diffTarget,
  send,
  inDetails,
  onFocusDiff,
  onSelect,
}: {
  /** `null` until this opening of Details has asked for its stash. */
  view: StashesView | null;
  /** Nothing runs, so the stash may be changed. */
  free: boolean;
  stashTarget: string | null;
  diffTarget: string | null;
  send: (intent: Intent) => void;
  inDetails: (act: DetailsAct) => void;
  onFocusDiff: (key: string) => void;
  onSelect: (sha: string) => void;
}) {
  const rows = view?.rows ?? [];
  const selected = rows.find((row) => row.sha === stashTarget) ?? null;
  const loaded = view?.loaded ?? false;

  useEffect(() => {
    // Read only now: every stash entry costs an extra `stash show`
    if (!loaded) {
      if (!view?.loading) inDetails({ kind: "loadStashes" });
      return;
    }
    // Open on the newest entry rather than on nothing. There is no useful empty state here:
    // the column would be a stack of entries above a blank half, and the pane beside it
    // would be asking you to pick the thing you were always going to pick first.
    const first = rows[0];
    if (first && stashTarget === null) send({ kind: "showStash", sha: first.sha });
  }, [view?.opening, loaded, stashTarget]); // eslint-disable-line react-hooks/exhaustive-deps

  if (view === null) {
    return <div className="source-body" />;
  }
  const { words } = view;

  return (
    <div className="source-body">
      <div className="source-actions">
        {!free ? <span className="spin">◌</span> : null}
        <span className="spacer" />
        {rows.length > 0 && view.error === null ? (
          <button
            type="button"
            className="link link-danger"
            disabled={!free}
            title={words.dropAllHint}
            onClick={() => inDetails({ kind: "askDropAllStashes" })}
          >
            Drop all…
          </button>
        ) : null}
        <button
          type="button"
          className="link"
          disabled={!view.canPush || !free}
          title={words.pushHint}
          onClick={() => inDetails({ kind: "askStashPush" })}
        >
          Stash changes…
        </button>
      </div>

      <div
        className="stash-list"
        role="list"
        aria-label="Stash entries"
        onKeyDown={(event) => navigateStashes(event, onSelect)}
      >
        {view.error !== null ? (
          <Placeholder
            icon={<TriangleAlert size={22} />}
            title={words.unreadable}
            description={view.error}
            action={
              <div className="placeholder-actions">
                <button
                  type="button"
                  className="btn"
                  disabled={view.loading}
                  onClick={() => inDetails({ kind: "loadStashes" })}
                >
                  Retry
                </button>
              </div>
            }
          />
        ) : !loaded ? (
          <Placeholder icon={<span className="spin">◌</span>} title={words.reading} />
        ) : rows.length === 0 ? (
          <Placeholder icon={<Inbox size={22} />} title={words.empty} />
        ) : (
          rows.map((row) => (
            <div
              key={row.sha}
              className={`stash${stashTarget === row.sha ? " stash-active" : ""}`}
              role="listitem"
              aria-current={stashTarget === row.sha ? "true" : undefined}
              tabIndex={(selected?.sha ?? rows[0]?.sha) === row.sha ? 0 : -1}
              data-stash-sha={row.sha}
              // Picking an entry is what fills the wide pane beside it. The sha rather than the
              // index, because dropping any entry renumbers every one below it.
              onClick={() => onSelect(row.sha)}
            >
              <div className="stash-line">
                <span className="stash-ref">{row.reference}</span>
                <span className="stash-message" title={row.message}>
                  {row.message}
                </span>
                <span className="spacer" />
                <span className="stash-date">{row.date}</span>
              </div>
              {/* Each button stops the click here: the row itself selects the entry, and an
                  Apply that also changed what the pane beside it was showing would move the
                  ground under the very thing you pressed */}
              <div className="stash-line" onClick={(e) => e.stopPropagation()}>
                <button
                  type="button"
                  className="link"
                  disabled={!free}
                  title={row.applyHint}
                  onClick={() => inDetails({ kind: "moveStash", action: "apply", sha: row.sha })}
                >
                  Apply
                </button>
                <button
                  type="button"
                  className="link"
                  disabled={!free}
                  title={row.popHint}
                  onClick={() => inDetails({ kind: "moveStash", action: "pop", sha: row.sha })}
                >
                  Pop
                </button>
                <button
                  type="button"
                  className="link link-danger"
                  disabled={!free}
                  title={row.dropHint}
                  onClick={() => inDetails({ kind: "askDropStash", sha: row.sha })}
                >
                  Drop…
                </button>
                <span className="spacer" />
                <span className="stash-files" title={row.filesHint}>
                  {row.filesSummary}
                </span>
              </div>
            </div>
          ))
        )}
      </div>

      {/* The selected entry uses the same file-tree model as the working tree so its complete
          contents remain readable and individually selectable. */}
      {selected ? (
        <div className="source-scroll">
          <div className="pane-title">
            <span className="pane-title-text">In {selected.reference}</span>
            <span className="pane-count">{selected.files.length}</span>
          </div>
          <PathTree
            files={selected.files}
            tree={selected.tree}
            active={diffTarget}
            onPick={onFocusDiff}
          />
        </div>
      ) : (
        <div className="source-scroll" />
      )}
    </div>
  );
}

function navigateStashes(
  event: ReactKeyboardEvent<HTMLDivElement>,
  onSelect: (sha: string) => void,
) {
  if (
    event.altKey ||
    event.ctrlKey ||
    event.metaKey ||
    event.shiftKey ||
    event.nativeEvent.isComposing ||
    (event.target instanceof HTMLElement && event.target.closest("button"))
  ) {
    return;
  }
  const rows = Array.from(
    event.currentTarget.querySelectorAll<HTMLElement>("[data-stash-sha]"),
  );
  const current = event.target instanceof HTMLElement
    ? event.target.closest<HTMLElement>("[data-stash-sha]")
    : null;
  const at = current ? rows.indexOf(current) : -1;
  if (at < 0) return;
  const to =
    event.key === "Home"
      ? 0
      : event.key === "End"
        ? rows.length - 1
        : event.key === "ArrowUp"
          ? Math.max(0, at - 1)
          : event.key === "ArrowDown"
            ? Math.min(rows.length - 1, at + 1)
            : -1;
  const pick = (row: HTMLElement) => {
    if (row.dataset.stashSha) onSelect(row.dataset.stashSha);
  };
  if (to >= 0) {
    event.preventDefault();
    event.stopPropagation();
    const row = rows[to]!;
    row.focus();
    pick(row);
    return;
  }
  if ((event.key === "Enter" || event.key === " ") && !event.repeat) {
    event.preventDefault();
    event.stopPropagation();
    pick(current!);
  }
}
