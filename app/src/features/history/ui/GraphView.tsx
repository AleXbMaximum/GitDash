// The commit graph: coloured lanes, ref badges and columns, one row per commit.
//
// Clicking a row expands it into the full commit — message, author, per-file churn as a
// tree. Right-clicking a row or a branch badge is where the history actions live; every
// mutating one goes through a dialog that names the exact commit or branch and spells out
// what will happen, and only then reaches the engine. The engine side enforces the same
// shape: exactly one --repo per history operation, never a batch.

import {
  Fragment,
  useCallback,
  type KeyboardEvent as ReactKeyboardEvent,
  type UIEvent,
} from "react";
import { GitCommitHorizontal } from "lucide-react";
import type {
  GraphView as GraphState,
  HistoryView,
} from "@/client/generated/host/commands";
import type { ClientView, CommitGraph } from "@/entities/client/model/ClientView";
import { Placeholder } from "@/shared/ui/feedback/Feedback";
import { CommitGraphRow } from "@/features/history/ui/CommitGraphRow";
import { CommitPanel } from "@/features/history/ui/CommitPanel";

export function GraphView({
  drawn,
  view,
  graph,
  client,
}: {
  drawn: CommitGraph;
  view: HistoryView | null;
  graph: GraphState;
  client: Pick<ClientView, "send" | "inDetails">;
}) {
  const { rows, lanes, words } = drawn;
  const expanded = view?.expanded ?? null;
  const menu = view?.menu ?? null;
  const menuOf = (sha: string) => (menu?.sha === sha ? menu : null);
  // One function for every render, which is what keeps the memoised rows memoised.
  const toggle = useCallback(
    (sha: string) => client.inDetails({ kind: "toggleCommit", sha }),
    [client],
  );
  const grow = (all: boolean) => client.send({ kind: "growGraph", all });
  const headOutside = drawn.pinned;
  const navigationShas = [
    ...(headOutside ? [headOutside.sha] : []),
    ...rows.map((row) => row.sha),
  ];
  const focusableSha =
    expanded && navigationShas.includes(expanded) ? expanded : (navigationShas[0] ?? null);
  const panel = (sha: string) => (
    <CommitPanel id={`commit-${sha}-details`} view={view} />
  );

  return (
    <div className="pane">
      <div className="pane-title">
        <span className="pane-title-text">Commit graph</span>
        <span className="pane-count">{rows.length}</span>
        <span className="pane-suffix">
          {graph.complete ? words.whole : words.partial}
        </span>
      </div>
      <div
        className="pane-scroll"
        role="list"
        aria-label="Commit graph"
        onKeyDown={(event) => navigateGraph(event, toggle)}
        onScroll={(event) => {
          if (!graph.growing && !graph.complete && nearEnd(event)) grow(false);
        }}
      >
        {headOutside ? (
          // The real row component, so the pinned commit keeps every gesture the others
          // have — its menus are the only doors to create-branch, tag and publish while
          // HEAD is out here. An empty lane cell and the strip below it keep the pin from
          // reading as the newest commit or drawing a lane it is not part of.
          <div className="graph-pin">
            <CommitGraphRow
              row={headOutside}
              lanes={1}
              active={expanded === headOutside.sha}
              detailId={`commit-${headOutside.sha}-details`}
              tabIndex={focusableSha === headOutside.sha ? 0 : -1}
              menu={menuOf(headOutside.sha)}
              client={client}
              toggle={toggle}
            />
            {expanded === headOutside.sha ? panel(headOutside.sha) : null}
            <div className="graph-pin-note">{words.pinned}</div>
          </div>
        ) : null}
        {rows.length === 0 ? (
          <Placeholder icon={<GitCommitHorizontal size={22} />} title={words.empty} />
        ) : (
          <div className="graph-list">
            {rows.map((row) => (
              <Fragment key={row.sha}>
                <CommitGraphRow
                  row={row}
                  lanes={lanes}
                  active={expanded === row.sha}
                  detailId={`commit-${row.sha}-details`}
                  tabIndex={focusableSha === row.sha ? 0 : -1}
                  menu={menuOf(row.sha)}
                  client={client}
                  toggle={toggle}
                />
                {expanded === row.sha ? panel(row.sha) : null}
              </Fragment>
            ))}
            {/* `growing ||` because the two are momentarily both true at the end of
                a growth that reached the end: completeness is judged on the page in hand,
                and the spinner must stay up until the deeper one lands rather than blink
                out at the press. */}
            {graph.growing || !graph.complete ? (
              <div className="graph-more">
                {graph.growing ? (
                  <>
                    <span className="spin" />
                    <span>{words.reading}</span>
                  </>
                ) : (
                  <>
                    <button type="button" className="link" onClick={() => grow(false)}>
                      Load more
                    </button>
                    <button
                      type="button"
                      className="link"
                      title={words.loadAllHint}
                      onClick={() => grow(true)}
                    >
                      Load all
                    </button>
                  </>
                )}
              </div>
            ) : null}
          </div>
        )}
      </div>

    </div>
  );
}

function navigateGraph(event: ReactKeyboardEvent<HTMLDivElement>, toggle: (sha: string) => void) {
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
    event.currentTarget.querySelectorAll<HTMLElement>("[data-graph-sha]"),
  );
  const current = event.target instanceof HTMLElement
    ? event.target.closest<HTMLElement>("[data-graph-sha]")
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
  if (to >= 0) {
    event.preventDefault();
    event.stopPropagation();
    const row = rows[to]!;
    row.focus();
    if (to !== at) toggle(row.dataset.graphSha!);
    return;
  }
  if ((event.key === "Enter" || event.key === " ") && !event.repeat) {
    event.preventDefault();
    event.stopPropagation();
    toggle(current!.dataset.graphSha!);
  }
}

/// Reading further back as the end comes into view, which is what makes the graph feel
/// endless rather than capped at a number nobody chose.
///
/// The threshold is a screenful rather than the exact bottom: asking only once the last row
/// is reached means every deep scroll ends in a visible stall.
function nearEnd({ currentTarget: el }: UIEvent<HTMLDivElement>): boolean {
  return el.scrollHeight - el.scrollTop - el.clientHeight < el.clientHeight;
}
