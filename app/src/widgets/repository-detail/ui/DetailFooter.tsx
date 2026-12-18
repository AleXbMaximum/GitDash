import { WINDOW_COMMANDS } from "@/client/generated/host/commands";
import {
  ArrowDown,
  ArrowDownUp,
  ArrowUp,
  CodeXml,
  ExternalLink,
  Folder,
  Globe,
  Terminal,
} from "lucide-react";
import type { KeyboardEvent as ReactKeyboardEvent } from "react";
import type {
  DetailsView,
  DockChoice,
  DockTab,
  Exit,
  ExitKind,
  FrameTransfer,
} from "@/client/generated/host/commands";
import type { RepositoryRequests } from "@/entities/operation/model/RepositoryRequests";
import { ResultLabel } from "@/entities/operation/ui/ResultLabel";
import { revealLabel } from "@/shared/lib/keyboard";
import { Menu, MenuItem } from "@/shared/ui/menu/Menu";
import type { RepositoryDetailControllers } from "@/widgets/repository-detail/model/RepositoryDetailControllers";

export function DetailFooter({
  details,
  idle,
  controllers,
  requests,
  onClose,
}: {
  details: DetailsView;
  idle: boolean;
  controllers: RepositoryDetailControllers;
  requests: RepositoryRequests;
  onClose: () => void;
}) {
  const { client, operations, desktop, effects } = controllers;
  const { dock, frame, path } = details;
  const { webAddress, webAddressHelp, signIn } = client.row(path);
  const result = details.receipt ?? operations.resultFor(path);
  const pickDock = (tab: DockTab) => client.send({ kind: "pickDock", tab });

  return (
    <>
      {/* One row, grouped by what each control actually affects: what is visible inside
            this sheet · what just happened · where else to open the repository · what moves
            commits · dismiss. Grammar distinguishes the dock pane ("Terminal") from the
            external application ("Open in ▸ Terminal"). */}
      <div className="sheet-footer">
        <div
          className="segmented"
          role="tablist"
          aria-label="The panel below"
          onKeyDown={(event) => moveDockTab(event, frame.dockTabs, dock.tab, pickDock)}
        >
          {frame.dockTabs.map(({ id, title, help }) => (
            <button
              key={id}
              type="button"
              role="tab"
              aria-selected={dock.tab === id}
              tabIndex={dock.tab === id ? 0 : -1}
              title={help}
              className={dock.open && dock.tab === id ? "on" : ""}
              onClick={() => pickDock(id)}
            >
              {title}
            </button>
          ))}
        </div>

        {/* The action just taken in the popup wins. The one on the list may be a batch
              result from minutes ago, whereas the question here is "what happened when I
              just clicked that" */}
        {/* Mounted before there is a receipt, so that its text arriving is announced; the visible
            label beside it appears together with its text and so could not be. Keyed by
            repository: stepping to another one must not read out its old receipt as news. */}
        <span key={path} className="sr-only" role="status">
          {result?.message}
        </span>
        {result ? (
          <ResultLabel
            result={result}
            // Resolve and Stash are shortcuts to controls beside this receipt; Sign in opens the
            // same dialog as the account's heading in the list.
            acts={{
              resolve: () => client.send({ kind: "resolve", path }),
              openStash: () => client.send({ kind: "showSource", source: "stash" }),
              ...(signIn !== null ? { signIn: () => client.send({ kind: "signIn", account: signIn }) } : {}),
            }}
          />
        ) : null}

        <span className="spacer" />

        {/* Four equal buttons for one idea — "open this somewhere else" — spent four slots
              on the least-used controls in the sheet and gave them the same weight as Push. */}
        {/* The class goes on Menu, which puts it on the button it renders itself. Left
              off, that button keeps the browser's own chrome and draws a pale border around
              the styled span inside it. */}
        <Menu
          align="end"
          className="btn"
          title="Open this repository somewhere else"
          trigger={
            <>
              <ExternalLink size={13} /> Open in
            </>
          }
        >
          <MenuItem
            disabled={!desktop.hasEditor}
            title={desktop.hasEditor ? "Open this folder in VS Code" : "VS Code not found"}
            onClick={() => void effects.openInEditor(path)}
          >
            <CodeXml size={13} /> VS Code
          </MenuItem>
          <MenuItem
            disabled={!desktop.hasTerminal}
            title="Open your terminal application here — the Terminal pane above stays in this window"
            onClick={() => void effects.openInTerminal(path)}
          >
            <Terminal size={13} /> Terminal
          </MenuItem>
          <MenuItem onClick={() => void effects.revealInFiles(path)}>
            <Folder size={13} /> {revealLabel().split(" ").pop()}
          </MenuItem>
          <MenuItem
            disabled={webAddress === null}
            title={webAddressHelp}
            onClick={() => webAddress !== null && void effects.openWebAddress(webAddress)}
          >
            <Globe size={13} /> Remote
          </MenuItem>
        </Menu>

        {frame.actions.kind === "exit" ? (
          <ExitActions
            exit={frame.actions}
            idle={idle}
            onAct={(kind) =>
              kind === "resolve"
                ? client.send({ kind, path })
                : requests[kind](path)
            }
          />
        ) : (
          <TransferActions
            transfer={frame.actions}
            idle={idle}
            act={(kind) => client.send({
              kind: "detailTransfer",
              generation: details.transferGeneration,
              opening: details.number,
              command: WINDOW_COMMANDS[kind === "sync" ? "saveOrSync" : kind] })}
          />
        )}
        {/* Plain, not primary. The most emphasised control in a window should be the one
              you most want, and "stop looking at this" is not it — it was outranking Push
              while Escape and a click outside already do the same thing. */}
        <button
          type="button"
          className="btn"
          title="Close (Escape)"
          onClick={onClose}
        >
          Close
        </button>
      </div>
    </>
  );
}

/** Why the three routine verbs are gone, and the one way on, where this state has one. */
function ExitActions({
  exit,
  idle,
  onAct,
}: {
  exit: Exit;
  idle: boolean;
  onAct: (kind: ExitKind) => void;
}) {
  const { action } = exit;
  return (
    <div className="detail-exit" role="group" aria-label={exit.accessibleName}>
      <span className="detail-exit-copy">
        <strong>{exit.title}</strong>
        <span>{exit.explanation}</span>
        {exit.solution !== null ? (
          <span className="detail-exit-solution">{exit.solution}</span>
        ) : null}
      </span>
      {action ? (
        <button
          type="button"
          className="btn detail-exit-action"
          disabled={!idle}
          title={action.help ?? undefined}
          onClick={() => onAct(action.id)}
        >
          {action.id === "resolve" ? <ArrowDownUp size={13} /> : <ArrowUp size={13} />}{" "}
          {action.label}
        </button>
      ) : null}
    </div>
  );
}

function TransferActions({
  transfer,
  idle,
  act,
}: {
  transfer: FrameTransfer;
  idle: boolean;
  act: (kind: "pull" | "sync" | "push") => void;
}) {
  return (
    <>
      <button
        type="button"
        className="btn"
        disabled={!idle}
        title={transfer.pullHelp}
        onClick={() => act("pull")}
      >
        <ArrowDown size={13} /> Pull
      </button>
      <button
        type="button"
        className="btn"
        disabled={!idle}
        title={transfer.syncHelp}
        onClick={() => act("sync")}
      >
        <ArrowDownUp size={13} /> Sync
      </button>
      <button
        type="button"
        className="btn"
        // Not gated on read-only, for the reason spelled out at the row's Push button
        disabled={!idle || !transfer.canPush}
        title={transfer.pushHelp}
        onClick={() => act("push")}
      >
        <ArrowUp size={13} /> Push{transfer.toPush > 0 ? ` (${transfer.toPush})` : ""}
      </button>
    </>
  );
}

function moveDockTab(
  event: ReactKeyboardEvent<HTMLDivElement>,
  tabs: readonly DockChoice[],
  current: DockTab,
  pick: (tab: DockTab) => void,
) {
  if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
  const from = tabs.findIndex(({ id }) => id === current);
  const to =
    event.key === "Home"
      ? 0
      : event.key === "End"
        ? tabs.length - 1
        : event.key === "ArrowLeft"
          ? (from - 1 + tabs.length) % tabs.length
          : event.key === "ArrowRight"
            ? (from + 1) % tabs.length
            : -1;
  if (to < 0) return;
  event.preventDefault();
  event.stopPropagation();
  const tab = tabs[to]!.id;
  // Keyboard roving selects a different tab, but landing on the already-selected tab is
  // only focus movement. `pickDock(current)` is the pointer contract for pressing a tab a
  // second time and deliberately closes the dock; Home/End must never inherit that toggle.
  if (tab !== current) pick(tab);
  const buttons = event.currentTarget.querySelectorAll<HTMLButtonElement>('[role="tab"]');
  buttons[to]?.focus();
}
