// One updatable repository row and its action rail.
//
// The structure of a row: **what this is on the left, how it is doing in the middle, when
// it last moved, and what can be done to it on the right**. Identity and change state use
// two lines; operation activity, actions and change state keep fixed trailing columns.
//
//   ☑  [ExampleOrg] AtlasMaps [main]   ✓             2w ago   ⇅ ↑2 ↓ ◫   📄 N2 A2 M5 R4 D1
//      Financial/AtlasMaps/Dev      main: pushed 1 commit              ☰ +12 −3
//
// Top left is identity, bottom left is location (the local relative path — that is this
// row's only unique identifier, it is what distinguishes `AtlasMaps/Dev` from
// `AtlasMaps/Release`, and it is what the search box really matches against), and the
// row of labelled buttons on the right is what can be done.
//
// The activity column's second line belongs to the latest receipt. Without one it may carry a
// quiet note instead, when the row's picture of the remote is too old to take at its word
// ("remote checked 3d ago", "no fetch on record"); a receipt always replaces it.

import type { RepositoryItemProps } from "@/widgets/repository-list/model/RepositoryListControllers";
import { BatchCheckbox } from "@/widgets/repository-list/ui/BatchCheckbox";
import { RepositoryActions } from "@/widgets/repository-list/ui/RepositoryActions";
import { RepositoryIdentity } from "@/widgets/repository-list/ui/RepositoryIdentity";
import {
  RepositoryItemFrame,
  type RepositoryKeyboardTarget,
} from "@/widgets/repository-list/ui/RepositoryItemFrame";
import { RepositoryActivity } from "@/widgets/repository-list/ui/row/RepositoryActivity";
import { ChangeSummary } from "@/widgets/repository-list/ui/row/RowIndicators";

export function RepositoryRow({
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
      className={`row${result ? " row-has-result" : ""}${place.child ? " row-child" : ""}${place.selected ? "" : " row-batch-excluded"}`}
      keyboardTarget={keyboardTarget}
    >
      <BatchCheckbox
        className="row-check"
        checked={place.selected}
        disabled={place.outsideStatusHelp !== null}
        onChange={(on) => client.send({ kind: "select", path: row.path, on })}
        label={place.outsideStatusHelp ?? `Include ${row.rel} in batch operations`}
      />

      <RepositoryIdentity {...shared} className="row-details" presentation="row" />

      {/* A row has no pane to switch to, so the only door its receipt can offer is sign-in. */}
      <RepositoryActivity
        row={row}
        result={result}
        acts={
          signIn !== null
            ? { signIn: () => client.send({ kind: "signIn", account: signIn }) }
            : undefined
        }
      />

      <RepositoryActions {...shared} className="row-actions" presentation="row" />

      {/* Changes belongs after the operation controls. The slot stays permanent even when the
          semantic accessory is absent, so every preceding column remains fixed across rows. */}
      <div className="change-summary-slot">
        <ChangeSummary row={row} client={client} />
      </div>
    </RepositoryItemFrame>
  );
}
