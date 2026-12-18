import {
  AlignLeft,
  File,
  Folders,
  GitBranch,
  Layers,
  TriangleAlert,
  type LucideIcon,
} from "lucide-react";
import { useEffect } from "react";
import type {
  AgentMark,
  Badge as RepositoryBadgeView,
  BadgeKind,
  CountCard,
  LastCommit,
  Row,
} from "@/client/generated/host/commands";
import type { ClientView } from "@/entities/client/model/ClientView";
import { Badge, type BadgeColor } from "@/shared/ui/feedback/Feedback";
import { HoverCard } from "@/shared/ui/hover-card/HoverCard";
import { ChangesPreview, ContentDiffPreview } from "@/widgets/repository-list/ui/row/ChangePreview";

const BADGES: Record<BadgeKind, { color: BadgeColor; icon?: LucideIcon }> = {
  linkedWorkTree: { color: "teal" },
  workTrees: { color: "teal", icon: Folders },
  unpushedBranches: { color: "orange", icon: GitBranch },
  sequencer: { color: "orange" },
  stashes: { color: "purple", icon: Layers },
  unusualUpstream: { color: "indigo" },
  readOnly: { color: "gray" },
};

/**
 * One mark on a repository's first line.
 *
 * The line's width belongs to the repository name and the branch, so a count is an icon and a
 * number, never a sentence, and hovering or pressing it opens the list of what it counts.
 */
export function RepositoryBadge({
  badge,
  underParent,
}: {
  badge: RepositoryBadgeView;
  /** Drawn right below the repository it belongs to, which then needs no naming. */
  underParent: boolean;
}) {
  const { color, icon: Icon } = BADGES[badge.kind];
  if (!badge.card) {
    const text = (underParent ? badge.shortText : null) ?? badge.text;
    return <Badge text={text} color={color} title={badge.help} />;
  }
  return (
    <HoverCard
      className={`badge badge-${color} count-badge`}
      panelClassName="change-preview-card count-card"
      label={badge.help}
      content={<CountList card={badge.card} />}
    >
      {Icon ? <Icon size={11} aria-hidden="true" /> : null}
      {badge.text}
    </HoverCard>
  );
}

function CountList({ card }: { card: CountCard }) {
  return (
    <div className="change-preview">
      <div className="change-preview-title">{card.title}</div>
      <div className="change-preview-scroll">
        <ul className="count-card-list">
          {card.lines.map(({ name, state }) => (
            <li key={`${name}\n${state}`} className="count-card-row">
              {name ? <span className="count-card-name">{name}</span> : null}
              {state ? <span className="count-card-state">{state}</span> : null}
            </li>
          ))}
        </ul>
      </div>
      {card.note ? <div className="change-preview-footer">{card.note}</div> : null}
    </div>
  );
}

/// What an agent is doing here. An idle conversation has no mark and draws nothing.
export function AgentBadge({ mark }: { mark: AgentMark | undefined }) {
  if (mark === undefined) return null;
  return (
    <Badge
      text={mark.text}
      color={mark.activity === "running" ? "purple" : "red"}
      title={mark.title}
    />
  );
}

/** One semantic commit age shared by every repository row's upper activity line. */
export function LastCommitTime({ commit }: { commit: LastCommit }) {
  return (
    <time
      className={`row-time${commit.stale ? " row-time-stale" : ""}`}
      dateTime={commit.unix > 0 ? new Date(commit.unix * 1000).toISOString() : undefined}
      aria-label={commit.help}
      title={commit.help}
    >
      {commit.text}
    </time>
  );
}

/// The compact working-tree aggregate after the operation controls: how broad the change is,
/// then how much text it changes.
export function ChangeSummary({ row, client }: { row: Row; client: ClientView }) {
  const { changes } = row;
  // A clean repository has no status accessory. Its parent keeps this far-right layout slot,
  // so activity and actions do not move when a non-empty summary appears.
  if (!changes) return null;

  const FilesIcon = changes.renamesIncomplete ? TriangleAlert : File;
  return (
    <div className="change-summary" role="group" aria-label={`Working-tree summary for ${row.rel}`}>
      <HoverCard
        className="change-summary-band change-summary-file-band"
        panelClassName="change-preview-card change-preview-files-card"
        label={`${changes.filesHelp}. Show Changes`}
        content={<ChangesPreview card={changes.card} />}
      >
        <FilesIcon
          className={`change-summary-icon change-summary-file-icon${changes.renamesIncomplete ? " change-summary-warning" : ""}`}
          size={11}
          aria-hidden="true"
        />
        <span className="change-summary-values change-summary-file-values">
          {changes.categories.map(({ category, text }) => (
            <span key={category} className={`change-summary-files-${category}`} aria-hidden="true">
              {text}
            </span>
          ))}
        </span>
      </HoverCard>
      <HoverCard
        className="change-summary-band change-summary-text-band"
        panelClassName="change-preview-card change-preview-content-card"
        label={`${changes.linesHelp}. Show content diff`}
        content={<ContentDiffDisclosure path={row.path} client={client} />}
      >
        <AlignLeft
          className="change-summary-icon change-summary-text-icon"
          size={11}
          aria-hidden="true"
        />
        <span className="change-summary-values change-summary-text-values">
          {changes.added !== null ? (
            <span className="change-summary-additions" aria-hidden="true">
              {changes.added}
            </span>
          ) : null}
          {changes.removed !== null ? (
            <span className="change-summary-deletions" aria-hidden="true">
              {changes.removed}
            </span>
          ) : null}
          {changes.linesUnknown ? (
            <span className="change-summary-unknown" aria-hidden="true">
              —
            </span>
          ) : null}
        </span>
      </HoverCard>
    </div>
  );
}

/** Mounted only while the line-count card is open, so refreshes continue without background reads. */
function ContentDiffDisclosure({ path, client }: { path: string; client: ClientView }) {
  const preview = client.diffPreview(path);
  const gone = preview === undefined;
  useEffect(() => {
    // Asked on opening, which is also the retry after a failed preview, and again when a newer
    // record of the repository drops the preview under the open card.
    client.send({ kind: "loadDiffPreview", path });
  }, [client, path, gone]);
  return <ContentDiffPreview preview={preview} />;
}
