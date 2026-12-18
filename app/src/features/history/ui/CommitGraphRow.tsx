import { memo } from "react";
import type {
  DrawnRow,
  HistoryMenu as DrawnMenu,
  Line,
  RefBadge as Badge,
} from "@/client/generated/host/commands";
import { HoverCard } from "@/shared/ui/hover-card/HoverCard";
import { ContextMenu } from "@/shared/ui/menu/Menu";
import { HistoryMenu, type HistoryDoors } from "@/features/history/ui/HistoryMenus";

const LANE_WIDTH = 12;
const ROW_HEIGHT = 26;

const LANE_COLORS = [
  "var(--c-blue)",
  "var(--c-purple)",
  "var(--c-green)",
  "var(--c-orange)",
  "var(--c-teal)",
  "var(--c-pink)",
  "var(--c-indigo)",
  "var(--c-cyan)",
];

const laneColor = (line: Line) => LANE_COLORS[line.color % LANE_COLORS.length]!;

/// The one memoised component in this tree, and it earns the exception.
///
/// Everywhere else a list is bounded by how many repositories the user has, so re-rendering
/// all of it on every `touch()` is affordable — which is exactly why the store's design note
/// says nothing here is memoised. This list is not bounded by anything: scrolling asks for
/// more history, and "Load all" asks for every commit in the repository. Without this, typing
/// one character into the commit message box re-renders every row that has been loaded, and
/// the cost of the graph would be paid by a part of the window that has nothing to do with it.
///
/// It compares cheaply because a row that did not change keeps its object across pages.
///
/// `menu` is the menu Rust drew when it belongs to this row, so only that row is drawn again.
export const CommitGraphRow = memo(function CommitGraphRow({
  row,
  lanes,
  active,
  detailId,
  tabIndex,
  menu,
  client,
  toggle,
}: {
  row: DrawnRow;
  lanes: number;
  active: boolean;
  detailId: string;
  tabIndex: number;
  menu: DrawnMenu | null;
  client: HistoryDoors;
  toggle: (sha: string) => void;
}) {
  return (
    <ContextMenu
      className={active ? "graph-row-active" : undefined}
      menu={<HistoryMenu drawn={menu} client={client} sha={row.sha} reference={null} />}
    >
      {/* The whole row toggles the expansion; badges swallow their own clicks */}
      <div
        className="graph-cells"
        role="listitem"
        aria-current={active ? "true" : undefined}
        aria-expanded={active}
        aria-controls={active ? detailId : undefined}
        tabIndex={tabIndex}
        data-graph-sha={row.sha}
        onClick={() => toggle(row.sha)}
      >
        <LaneCell row={row} lanes={lanes} />
        <span className="graph-desc">
          <RefBadges row={row} menu={menu} client={client} />
          <span className="graph-subject" title={row.subject}>
            {row.subject}
          </span>
        </span>
        <span className="graph-time" title={row.timeHint}>
          {row.time}
        </span>
        <span className="graph-author" title={row.author}>
          {row.author}
        </span>
        <span className="graph-sha">{row.short}</span>
      </div>
    </ContextMenu>
  );
});

/// One row's slice of the lane picture. Lines are halved at the dot's row: `froms` bend
/// from the top edge into the dot, `tos` bend from the dot to the bottom edge, `through`
/// runs straight across — Rust's drawn row says which is which.
function LaneCell({ row, lanes }: { row: DrawnRow; lanes: number }) {
  const x = (line: Line) => line.lane * LANE_WIDTH + LANE_WIDTH / 2;
  const mid = ROW_HEIGHT / 2;
  const cx = x(row.lane);

  const bend = (x1: number, y1: number, x2: number, y2: number) =>
    x1 === x2
      ? `M ${x1} ${y1} L ${x2} ${y2}`
      : `M ${x1} ${y1} C ${x1} ${(y1 + y2) / 2}, ${x2} ${(y1 + y2) / 2}, ${x2} ${y2}`;

  return (
    <svg className="graph-lanes" width={lanes * LANE_WIDTH} height={ROW_HEIGHT}>
      {row.through.map((line) => (
        <line
          key={`t${line.lane}`}
          x1={x(line)}
          y1={0}
          x2={x(line)}
          y2={ROW_HEIGHT}
          stroke={laneColor(line)}
        />
      ))}
      {row.froms.map((line) => (
        <path
          key={`f${line.lane}`}
          d={bend(x(line), 0, cx, mid)}
          stroke={laneColor(line)}
          fill="none"
        />
      ))}
      {row.tos.map((line, index) => (
        <path
          key={`o${line.lane}-${index}`}
          d={bend(cx, mid, x(line), ROW_HEIGHT)}
          stroke={laneColor(line)}
          fill="none"
        />
      ))}
      {row.head ? (
        <circle cx={cx} cy={mid} r={5.5} fill="none" stroke={laneColor(row.lane)} />
      ) : null}
      <circle cx={cx} cy={mid} r={3} fill={laneColor(row.lane)} />
    </svg>
  );
}

function RefBadges({
  row,
  menu,
  client,
}: {
  row: DrawnRow;
  menu: DrawnMenu | null;
  client: HistoryDoors;
}) {
  const badge = (ref: Badge) => (
    <RefBadge key={ref.name} sha={row.sha} badge={ref} menu={menu} client={client} />
  );

  return (
    <>
      {row.refs.map(badge)}
      {row.moreRefs.length > 0 ? (
        // The card renders inside the row, so its clicks and keys would otherwise also
        // toggle the commit's expansion or move the row selection.
        <span
          className="graph-ref-more"
          onClick={(event) => event.stopPropagation()}
          onKeyDown={(event) => event.stopPropagation()}
        >
          <HoverCard
            className="graph-ref-more-trigger"
            panelClassName="graph-ref-more-card"
            label={row.moreHint}
            content={row.moreRefs.map(badge)}
          >
            <span className="graph-ref-label">+{row.moreRefs.length}</span>
          </HoverCard>
        </span>
      ) : null}
    </>
  );
}

function RefBadge({
  sha,
  badge,
  menu,
  client,
}: {
  sha: string;
  badge: Badge;
  menu: DrawnMenu | null;
  client: HistoryDoors;
}) {
  const { name: refName, label, kind, current } = badge;

  return (
    <ContextMenu
      // A chip that names a ref opens its actions on click; a chip that navigates switches
      // on click (see the workspace chip, which holds the other half of that bargain).
      openOnClick
      className={`graph-ref graph-ref-${kind}${current ? " graph-ref-current" : ""}`}
      targetProps={{
        tabIndex: 0,
        role: "button",
        "aria-label": `${refName} actions`,
      }}
      menu={<HistoryMenu drawn={menu} client={client} sha={sha} reference={refName} />}
    >
      {/* The wrapper above swallows the click and opens the menu; this stays a plain
          label so the whole badge is the target rather than only its text. */}
      <span className="graph-ref-label" title={`${refName} — click for actions`}>
        {label}
      </span>
    </ContextMenu>
  );
}
