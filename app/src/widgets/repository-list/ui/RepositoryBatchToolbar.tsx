import {
  Archive,
  ArrowDown,
  ArrowDownUp,
  ArrowUp,
  CloudDownload,
  type LucideIcon,
} from "lucide-react";
import { WINDOW_COMMANDS, type BatchButton } from "@/client/generated/host/commands";
import type { ClientView } from "@/entities/client/model/ClientView";

export function RepositoryBatchToolbar({ client, idle }: { client: ClientView; idle: boolean }) {
  const { batch, batchGeneration: generation } = client.listing;
  const { progress } = client.operations;

  const button = (
    { label, help, available }: BatchButton,
    Icon: LucideIcon,
    onClick: () => void,
    primary = false,
  ) => (
    <button
      type="button"
      className={`btn${primary ? " btn-primary" : ""}`}
      disabled={!available || !idle}
      title={help}
      onClick={onClick}
    >
      <Icon size={13} />
      <span className="batch-action-label">{label}</span>
    </button>
  );

  return (
    <div className={`footer${progress ? " footer-busy" : ""}`}>
      <span className="sr-only" role="status">
        {progress?.announcement ?? ""}
      </span>
      {progress ? (
        <>
          {progress.bar ? (
            <progress
              className="progress"
              value={progress.bar.done}
              max={progress.bar.total}
            />
          ) : null}
          <span className="mono-num footer-status">{progress.text}</span>
          <button
            type="button"
            className="link link-danger"
            disabled={!progress.stop.available}
            title={progress.stop.help}
            onClick={() => client.send({ kind: "cancelOperation" })}
          >
            {progress.stop.label}
          </button>
        </>
      ) : (
        <>
          {/* This reads out the scope of the bottom-bar buttons — a number to be read,
                not decoration */}
          <span
            className="mono-num footer-status footer-selection"
            title={batch.selection}
          >
            {batch.selection}
          </span>
          <button
            type="button"
            className="link"
            title={batch.selectAllHelp}
            onClick={() => client.send({ kind: "selectVisible", on: true })}
          >
            Select all
          </button>
          <button
            type="button"
            className="link"
            title={batch.selectNoneHelp}
            onClick={() => client.send({ kind: "selectVisible", on: false })}
          >
            Select none
          </button>
        </>
      )}

      <span className="spacer" />

      <div className="batch-actions">
        <label
          className={`check-inline${batch.autoStash ? " check-inline-on" : ""}${
            !idle ? " check-inline-disabled" : ""
          }`}
          title={batch.autoStashHelp}
        >
          <input
            type="checkbox"
            checked={batch.autoStash}
            disabled={!idle}
            onChange={(event) =>
              client.send({ kind: "setAutoStash", on: event.target.checked })
            }
          />
          <Archive size={13} />
          <span className="batch-action-label">Auto stash</span>
        </label>

        {/* The icon deliberately avoids circular arrows. Circular arrows read as "refresh",
            and a fetch is not a refresh — it is a network round trip; the rescan in the
            header is the refresh. A cloud with a down arrow says "go ask the remote" while
            staying distinct from Pull's bare down arrow: the cloud is remote state, the bare
            arrow brings commits in. */}
        {button(batch.fetch, CloudDownload, () =>
          client.send({ kind: "fetchSelection", generation }),
        )}
        {button(batch.push, ArrowUp, () =>
          client.send({ kind: "batch", command: WINDOW_COMMANDS.push, generation }),
        )}
        {button(batch.sync, ArrowDownUp, () =>
          client.send({ kind: "batch", command: WINDOW_COMMANDS.saveOrSync, generation }),
        )}
        {button(
          batch.pull,
          ArrowDown,
          () => client.send({ kind: "batch", command: WINDOW_COMMANDS.pull, generation }),
          true,
        )}
      </div>
    </div>
  );
}
