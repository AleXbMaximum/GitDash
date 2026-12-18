// The work trees — the third of the left column's sources.
//
// The other two answer "which files": the working tree's changes, or a set put away. This one
// answers the question above them, *which tree*, and it belongs in the same column because
// picking a work tree is picking which set of changes the column is describing at all. What it
// says and what its buttons do are Rust's.

import { useEffect } from "react";
import { FolderPlus, GitBranch, Lock, TriangleAlert } from "lucide-react";
import type {
  DetailsAct,
  Intent,
  WorktreeRow,
  WorktreesView,
} from "@/client/generated/host/commands";
import { revealInFiles } from "@/client/host/desktop";
import { revealLabel } from "@/shared/lib/keyboard";
import { Badge, Placeholder } from "@/shared/ui/feedback/Feedback";

export function WorktreePane({
  view,
  free,
  send,
  inDetails,
}: {
  /** `null` until this opening of Details has asked for its work trees. */
  view: WorktreesView | null;
  /** Nothing runs, so a tree may be added or removed. */
  free: boolean;
  send: (intent: Intent) => void;
  inDetails: (act: DetailsAct) => void;
}) {
  const loaded = view?.loaded ?? false;
  useEffect(() => {
    if (!loaded && !view?.loading) inDetails({ kind: "loadWorktrees" });
  }, [view?.opening, loaded]); // eslint-disable-line react-hooks/exhaustive-deps

  if (view === null) {
    return <div className="source-body" />;
  }
  const { words } = view;

  return (
    <div className="source-body">
      <div className="source-actions">
        {view.loading || !free ? <span className="spin">◌</span> : null}
        {words.prune !== null ? (
          <button
            type="button"
            className="link"
            disabled={!free}
            title={words.pruneHint}
            onClick={() => inDetails({ kind: "pruneWorktrees" })}
          >
            {words.prune}
          </button>
        ) : null}
        <span className="spacer" />
        <button
          type="button"
          className="link"
          disabled={!free}
          title={words.addHint}
          onClick={() => inDetails({ kind: "askAddWorktree" })}
        >
          Add work tree…
        </button>
      </div>

      <div className="source-scroll">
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
                  onClick={() => inDetails({ kind: "loadWorktrees" })}
                >
                  Retry
                </button>
              </div>
            }
          />
        ) : !loaded ? (
          <Placeholder icon={<span className="spin">◌</span>} title={words.listing} />
        ) : view.rows.length === 0 ? (
          <Placeholder
            icon={<GitBranch size={22} />}
            title={words.alone}
            description={words.aloneHint}
          />
        ) : (
          view.rows.map((row) => (
            <WorktreeLine
              key={row.path}
              row={row}
              mainHint={words.mainHint}
              addFolderHint={words.addFolderHint}
              free={free}
              send={send}
              inDetails={inDetails}
            />
          ))
        )}
      </div>
    </div>
  );
}

function WorktreeLine({
  row,
  mainHint,
  addFolderHint,
  free,
  send,
  inDetails,
}: {
  row: WorktreeRow;
  mainHint: string;
  addFolderHint: string;
  free: boolean;
  send: (intent: Intent) => void;
  inDetails: (act: DetailsAct) => void;
}) {
  const outside = row.outsideFolder;
  return (
    <div className={`worktree${row.here ? " worktree-here" : ""}`}>
      <div className="worktree-line">
        <span className="chip" title={row.branch}>
          {row.branch}
        </span>
        {/* Not "main": beside a branch chip that usually reads "main" too, the row said the
            same word twice for two different things. */}
        {row.main ? <Badge text="original checkout" color="gray" title={mainHint} /> : null}
        {row.here ? <Badge text="you are here" color="teal" /> : null}
        {row.lockedHint !== null ? (
          <span className="worktree-flag" title={row.lockedHint}>
            <Lock size={11} />
          </span>
        ) : null}
        {row.staleHint !== null ? (
          <Badge text="stale" color="orange" title={row.staleHint} />
        ) : null}
        <span className="spacer" />
        {row.removeHint !== null ? (
          <button
            type="button"
            className="link link-danger"
            disabled={!free}
            title={row.removeHint}
            onClick={() => inDetails({ kind: "askRemoveWorktree", path: row.path })}
          >
            Remove…
          </button>
        ) : null}
      </div>
      <div className="worktree-line worktree-line-sub">
        <button
          type="button"
          className="mini"
          title={revealLabel()}
          onClick={() => void revealInFiles(row.path)}
        >
          <FolderPlus size={12} />
        </button>
        <span className="worktree-path" title={row.path}>
          {row.path}
        </span>
        {outside !== null ? (
          <button
            type="button"
            className="link"
            title={addFolderHint}
            onClick={() => send({ kind: "addFolder", path: outside })}
          >
            Add its folder
          </button>
        ) : null}
      </div>
    </div>
  );
}
