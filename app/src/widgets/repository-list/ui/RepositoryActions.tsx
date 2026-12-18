import { ArrowDown, ArrowDownUp, ArrowUp, PanelsTopLeft } from "lucide-react";
import {
  isIdle,
  type RepositoryItemProps,
} from "@/widgets/repository-list/model/RepositoryListControllers";
import type { RepositoryPresentation } from "@/widgets/repository-list/ui/RepositoryIdentity";
import { ActionButton, StateExitAction } from "@/widgets/repository-list/ui/row/RowActions";

/** What can be done to one repository: its transfer verbs or its one way out, and Details. */
export function RepositoryActions({
  item: { row },
  controllers,
  requests,
  presentation,
  className,
}: RepositoryItemProps & {
  presentation: RepositoryPresentation;
  /** Kept explicit so the row's fixed trailing column remains inspectable in tests. */
  className: string;
}) {
  const { client } = controllers;
  const idle = isIdle(controllers);
  const { exit, transfer, detailsHelp } = row.actions;
  const kind = row.canUpdate ? "remote" : "remediation";

  return (
    <div
      className={`${className}${presentation === "card" ? ` repository-card-actions-${kind}` : ""}`}
      role="group"
      aria-label={`Actions for ${row.rel}`}
    >
      {exit ? (
        <StateExitAction
          exit={exit}
          enabled={idle}
          onClick={() =>
            exit.kind === "resolve"
              ? client.send({ kind: "resolve", path: row.path })
              : requests[exit.kind](row.path)
          }
        />
      ) : null}
      {transfer ? (
        <>
          <ActionButton
            icon={<ArrowDownUp size={15} />}
            title="Sync"
            quiet={transfer.sync.quiet}
            help={transfer.sync.help}
            enabled={transfer.sync.available && idle}
            onClick={() => client.send({ kind: "sync", path: row.path, generation: row.transferGeneration })}
          />
          <ActionButton
            icon={<ArrowUp size={15} />}
            title="Push"
            tint="blue"
            quiet={transfer.push.quiet}
            count={
              transfer.push.count > 0 ? (
                <span className="count-ahead">{transfer.push.count}</span>
              ) : null
            }
            help={transfer.push.help}
            enabled={transfer.push.available && idle}
            onClick={() => client.send({ kind: "push", path: row.path, generation: row.transferGeneration })}
          />
          <ActionButton
            icon={<ArrowDown size={15} />}
            title="Pull"
            tint={transfer.pull.count > 0 ? "orange" : undefined}
            quiet={transfer.pull.quiet}
            count={
              transfer.pull.count > 0 ? (
                <span className="count-behind">{transfer.pull.count}</span>
              ) : null
            }
            help={transfer.pull.help}
            enabled={transfer.pull.available && idle}
            onClick={() => client.send({ kind: "pull", path: row.path, generation: row.transferGeneration })}
          />
        </>
      ) : null}
      <ActionButton
        icon={<PanelsTopLeft size={18} />}
        framed
        title="Details"
        help={detailsHelp}
        enabled
        onClick={() => client.send({ kind: "openDetails", path: row.path })}
      />
    </div>
  );
}
