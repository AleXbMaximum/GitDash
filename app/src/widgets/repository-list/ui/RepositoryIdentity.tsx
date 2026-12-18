import { EyeOff, Folder, Pin } from "lucide-react";
import type { ReactNode } from "react";
import { BranchMenu } from "@/entities/repository/ui/BranchMenu";
import { ownerColor } from "@/shared/lib/color";
import { revealLabel } from "@/shared/lib/keyboard";
import { Badge } from "@/shared/ui/feedback/Feedback";
import {
  isIdle,
  type RepositoryItemProps,
} from "@/widgets/repository-list/model/RepositoryListControllers";
import { AgentBadge, RepositoryBadge } from "@/widgets/repository-list/ui/row/RowIndicators";

export type RepositoryPresentation = "row" | "card";

/** Identity, path and state badges shared by list rows and cards. */
export function RepositoryIdentity({
  item: { row, place },
  controllers,
  requests,
  presentation,
  className,
  locationAccessory,
  locationReplacement,
}: RepositoryItemProps & {
  presentation: RepositoryPresentation;
  /** Kept explicit so the row's direct-column contract remains inspectable in tests. */
  className: string;
  /** Card-only metadata placed after the path; rows leave this absent and retain their DOM. */
  locationAccessory?: ReactNode;
  /** Transient Card content that replaces path metadata without unmounting Reveal. */
  locationReplacement?: ReactNode;
}) {
  const { client, effects } = controllers;
  const { account, signedOut } = row;
  const lineClass = presentation === "row" ? "row-line" : "repository-card-line";
  const titleClass = presentation === "row" ? "row-title" : "repository-card-title";
  const pathClass = presentation === "row" ? "row-path" : "repository-card-path";
  const pinControl = (
    <button
      type="button"
      className="mini repository-pin"
      aria-label={place.pinHelp}
      aria-pressed={place.pinned}
      title={place.pinHelp}
      onClick={(event) => {
        event.stopPropagation();
        client.send({ kind: "pin", path: row.path, on: !place.pinned });
      }}
    >
      <Pin size={11} aria-hidden="true" />
    </button>
  );

  return (
    <div className={className}>
      <div
        className={`${lineClass}${presentation === "card" ? " repository-card-heading" : ""}`}
      >
        {account && place.showsAccount ? (
          <span
            className={`chip${row.canUpdate ? " chip-owner" : ""}`}
            style={row.canUpdate ? { color: ownerColor(account.palette) } : undefined}
            title={account.help}
          >
            {account.label}
          </span>
        ) : null}
        {presentation === "row" ? pinControl : null}
        {place.hidden ? <EyeOff size={11} className="icon-muted" /> : null}
        <span className={titleClass} title={row.title}>
          {row.title}
        </span>
        <BranchMenu
          picker={row.branch}
          idle={isIdle(controllers)}
          checkout={(branch) => client.send({ kind: "checkout", path: row.path, branch })}
          createBranch={() => requests.createBranch(row.path)}
        />
        {/* Shown per repository, not only on the account heading: under folder grouping and
            among pinned repositories, one list mixes accounts, so the heading cannot say which
            rows can actually reach their remote. */}
        {signedOut ? (
          <Badge text={signedOut.text} color="orange" title={signedOut.help} />
        ) : null}
        {row.badges.map((badge) =>
          badge.kind === "unpushedBranches" && !place.leads ? null : (
            <RepositoryBadge
              key={badge.kind}
              badge={badge}
              // A card can be separated from its main checkout by another grid column, so its
              // badge always names the parent.
              underParent={presentation === "row" && place.child}
            />
          ),
        )}
        <AgentBadge mark={client.agentMark(row.path)} />
        {!row.canUpdate ? (
          <span className="chip" title={row.skip}>
            {row.skip}
          </span>
        ) : null}
        {presentation === "card" ? pinControl : null}
      </div>

      <div
        className={`${lineClass}${presentation === "card" ? " repository-card-location" : ""}`}
      >
        <button
          type="button"
          className="mini"
          title={revealLabel()}
          onClick={(event) => {
            event.stopPropagation();
            void effects.revealInFiles(row.path);
          }}
        >
          <Folder size={12} />
        </button>
        {locationReplacement ?? (
          <span className={pathClass} title={row.path}>
            {row.rel}
          </span>
        )}
        {locationReplacement === undefined || locationReplacement === null
          ? locationAccessory
          : null}
      </div>
    </div>
  );
}
