import { MinusCircle } from "lucide-react";
import type { RepositoryItemProps } from "@/widgets/repository-list/model/RepositoryListControllers";
import { RepositoryActions } from "@/widgets/repository-list/ui/RepositoryActions";
import { RepositoryIdentity } from "@/widgets/repository-list/ui/RepositoryIdentity";
import {
  RepositoryItemFrame,
  type RepositoryKeyboardTarget,
} from "@/widgets/repository-list/ui/RepositoryItemFrame";
import { RepositoryActivity } from "@/widgets/repository-list/ui/row/RepositoryActivity";
import { ChangeSummary } from "@/widgets/repository-list/ui/row/RowIndicators";

/// The same skeleton and list position as an updatable row, only dimmed throughout. Update
/// eligibility is a state of this repository, not a reason to move it elsewhere in the list.
///
/// The rail carries no transfer verbs, so it holds only Details and, where the reason for the
/// skip leaves one thing to do, that one exit.
export function SkippedRepositoryRow({
  keyboardTarget,
  ...shared
}: RepositoryItemProps & { keyboardTarget?: RepositoryKeyboardTarget }) {
  const { item, controllers } = shared;
  const { row, place } = item;
  return (
    <RepositoryItemFrame
      {...shared}
      className={`row row-skipped${place.child ? " row-child" : ""}`}
      keyboardTarget={keyboardTarget}
    >
      <MinusCircle size={14} className="icon-muted row-check" />

      <RepositoryIdentity {...shared} className="row-details" presentation="row" />

      <RepositoryActivity row={row} />

      {/* Details lines up with the end of the other rows, and the exit takes the place the
          transfer verbs occupy there. */}
      <RepositoryActions
        {...shared}
        className="row-actions row-actions-skipped"
        presentation="row"
      />

      <div className="change-summary-slot">
        <ChangeSummary row={row} client={controllers.client} />
      </div>
    </RepositoryItemFrame>
  );
}
