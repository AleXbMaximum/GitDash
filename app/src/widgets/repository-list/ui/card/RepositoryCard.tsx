import { ResultLabel, ResultStatusMark } from "@/entities/operation/ui/ResultLabel";
import type { RepositoryItemProps } from "@/widgets/repository-list/model/RepositoryListControllers";
import { BatchCheckbox } from "@/widgets/repository-list/ui/BatchCheckbox";
import { RepositoryActions } from "@/widgets/repository-list/ui/RepositoryActions";
import { RepositoryIdentity } from "@/widgets/repository-list/ui/RepositoryIdentity";
import {
  RepositoryItemFrame,
  type RepositoryKeyboardTarget,
} from "@/widgets/repository-list/ui/RepositoryItemFrame";
import { ChangeSummary, LastCommitTime } from "@/widgets/repository-list/ui/row/RowIndicators";

/** The card presentation of one updatable repository; behavior stays in the shared item UI. */
export function RepositoryCard({
  keyboardTarget,
  ...shared
}: RepositoryItemProps & { keyboardTarget?: RepositoryKeyboardTarget }) {
  const { item, controllers } = shared;
  const { row, place } = item;
  const { client, operations } = controllers;
  const { signIn } = row;
  const result = operations.resultFor(row.path);

  return (
    <RepositoryItemFrame
      {...shared}
      className={`repository-card${result ? " repository-card-has-result" : ""}${place.child ? " repository-card-child" : ""}${place.selected ? "" : " repository-card-batch-excluded"}`}
      keyboardTarget={keyboardTarget}
    >
      <BatchCheckbox
        className="repository-card-check"
        checked={place.selected}
        disabled={place.outsideStatusHelp !== null}
        onChange={(on) => client.send({ kind: "select", path: row.path, on })}
        label={place.outsideStatusHelp ?? `Include ${row.rel} in batch operations`}
      />

      <RepositoryIdentity
        {...shared}
        className="repository-card-details"
        presentation="card"
        locationAccessory={<LastCommitTime commit={row.lastCommit} />}
        locationReplacement={
          result ? (
            <div className="repository-card-receipt">
              <ResultStatusMark result={result} />
              <ResultLabel
                result={result}
                showStatus={false}
                acts={
                  signIn !== null
                    ? { signIn: () => client.send({ kind: "signIn", account: signIn }) }
                    : undefined
                }
              />
            </div>
          ) : undefined
        }
      />

      <div className="repository-card-footer">
        <div className="repository-card-change-summary">
          <ChangeSummary row={row} client={client} />
        </div>
        <RepositoryActions {...shared} className="repository-card-actions" presentation="card" />
      </div>
    </RepositoryItemFrame>
  );
}
