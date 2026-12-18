import { MinusCircle } from "lucide-react";
import type { RepositoryItemProps } from "@/widgets/repository-list/model/RepositoryListControllers";
import { RepositoryActions } from "@/widgets/repository-list/ui/RepositoryActions";
import { RepositoryIdentity } from "@/widgets/repository-list/ui/RepositoryIdentity";
import {
  RepositoryItemFrame,
  type RepositoryKeyboardTarget,
} from "@/widgets/repository-list/ui/RepositoryItemFrame";
import { ChangeSummary, LastCommitTime } from "@/widgets/repository-list/ui/row/RowIndicators";

/** The card presentation of a skipped repository and its one safe remediation, when any. */
export function SkippedRepositoryCard({
  keyboardTarget,
  ...shared
}: RepositoryItemProps & { keyboardTarget?: RepositoryKeyboardTarget }) {
  const { item, controllers } = shared;
  const { row, place } = item;
  return (
    <RepositoryItemFrame
      {...shared}
      className={`repository-card repository-card-skipped${place.child ? " repository-card-child" : ""}`}
      keyboardTarget={keyboardTarget}
    >
      <MinusCircle size={14} className="icon-muted repository-card-check" />

      <RepositoryIdentity
        {...shared}
        className="repository-card-details"
        presentation="card"
        locationAccessory={<LastCommitTime commit={row.lastCommit} />}
      />

      <div className="repository-card-footer">
        <div className="repository-card-change-summary">
          <ChangeSummary row={row} client={controllers.client} />
        </div>
        <RepositoryActions {...shared} className="repository-card-actions" presentation="card" />
      </div>
    </RepositoryItemFrame>
  );
}
