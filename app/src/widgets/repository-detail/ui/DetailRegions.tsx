import type { KeyboardEvent as ReactKeyboardEvent, ReactElement } from "react";
import { Inbox } from "lucide-react";
import type { DetailsView, DockView, Intent } from "@/client/generated/host/commands";
import { AgentPane } from "@/features/agent-chat/ui/AgentPane";
import { FileEditor } from "@/features/file-editor/ui/FileEditor";
import { GraphView } from "@/features/history/ui/GraphView";
import { RecoveryBanner } from "@/features/history/ui/RecoveryBanner";
import { StashPane } from "@/features/stashes/ui/StashPane";
import { TerminalPane } from "@/features/terminal/ui/TerminalPane";
import { ChangesPane } from "@/features/working-tree/ui/ChangesPane";
import { CommitBox } from "@/features/working-tree/ui/CommitBox";
import { DiffView } from "@/features/working-tree/ui/DiffView";
import { WorktreePane } from "@/features/worktrees/ui/WorktreePane";
import { Placeholder } from "@/shared/ui/feedback/Feedback";
import type { RepositoryDetailControllers } from "@/widgets/repository-detail/model/RepositoryDetailControllers";

/** The dock keeps room for a usable prompt, and for some of the repository above it. */
const DOCK_MIN = 120;
const DOCK_MAX_FRACTION = 0.85;

interface RegionProps {
  details: DetailsView;
  controllers: RepositoryDetailControllers;
}

/// The left column: which files. The commit box below it goes with the working tree only.
///
/// Switches with no default arm, under an explicit return type on purpose — a fourth source
/// then fails to compile here rather than silently rendering the change list.
function renderSource({ details, controllers }: RegionProps): ReactElement {
  const { client, desktop, effects } = controllers;
  const focusDiff = (key: string) => client.send({ kind: "focusDiff", key });
  const showContent = () => client.send({ kind: "showTab", tab: "content" });
  switch (details.source) {
    case "changes":
      return (
        <ChangesPane
          path={details.path}
          client={client}
          busy={treeBusy(controllers)}
          diffTarget={details.diffs.target}
          onFocusDiff={focusDiff}
          hasEditor={desktop.hasEditor}
          openInEditor={effects.openInEditor}
          onEdit={(path) => {
            showContent();
            client.inDetails({ kind: "openFile", path });
          }}
          onDiscard={(action) => client.send({ kind: "inDetails", opening: details.number, act: { kind: "applyChange", action, discard: true } })}
          cleanNote={details.nothingLeft ?? undefined}
        />
      );
    case "stash":
      return (
        <StashPane
          view={client.stashes?.opening === details.number ? client.stashes : null}
          free={client.operations.free}
          stashTarget={details.stash}
          diffTarget={details.diffs.target}
          send={(intent) => client.send(intent)}
          inDetails={(act) => client.inDetails(act)}
          onFocusDiff={focusDiff}
          onSelect={(sha) => {
            showContent();
            client.send({ kind: "showStash", sha });
          }}
        />
      );
    case "worktrees":
      return (
        <WorktreePane
          view={client.worktrees?.opening === details.number ? client.worktrees : null}
          free={client.operations.free}
          send={(intent) => client.send(intent)}
          inDetails={(act) => client.inDetails(act)}
        />
      );
  }
}

/// The wide pane. `content` follows whatever the left column selected; `graph` is the history.
function renderTab({ details, controllers }: RegionProps): ReactElement {
  const { client, fileDraft } = controllers;
  switch (details.tab) {
    case "content":
      if (details.source === "changes" && client.fileEditor.shown) {
        return <FileEditor client={client} draft={fileDraft} />;
      }
      // A stash source with nothing picked is not a failure to read a diff, which is what
      // DiffView says about an absent one — it is a question waiting for an answer.
      if (details.source === "stash" && details.stash === null) {
        return (
          <Placeholder
            icon={<Inbox size={22} />}
            title={details.frame.stashPickTitle}
            description={details.frame.stashPickHint}
          />
        );
      }
      return (
        <DiffView
          entries={client.openDiffs}
          words={details.diffs.words}
          churn={details.diffs.churn}
          isLoading={details.diffs.loading}
          error={details.diffs.error}
          onRetry={() => client.send({ kind: "reloadDiffs" })}
          target={details.diffs.target}
          focusStamp={details.diffs.focusStamp}
          onEdit={
            details.source === "changes"
              ? (path) => client.inDetails({ kind: "openFile", path })
              : undefined
          }
        />
      );
    case "graph": {
      const drawn = client.commitGraph;
      if (drawn === null || drawn.opening !== details.number) return <div className="pane" />;
      const view = client.history?.opening === details.number ? client.history : null;
      return (
        <GraphView drawn={drawn} view={view} graph={details.graph} client={client} />
      );
    }
  }
}

/// The bottom dock: the agent and the terminal, full width.
///
/// Only the active tab is mounted. The terminal can afford that because its process lives in
/// the Rust host and reattaches with a replay of what it printed while nobody was looking —
/// so flipping to the agent and back finds the same session, without paying to keep a hidden
/// xterm alive.
export function Dock({
  dock,
  path,
  controllers,
}: {
  dock: DockView;
  path: string;
  controllers: Pick<RepositoryDetailControllers, "client" | "agent">;
}) {
  const { client, agent } = controllers;
  const send = (intent: Intent) => client.send(intent);
  const pane = client.agent.pane;
  const { terminal } = client;
  const setHeight = (height: number) =>
    client.send({
      kind: "setDockHeight",
      height: Math.round(Math.min(dockMaxHeight(), Math.max(DOCK_MIN, height))),
    });
  const drag = (e: React.MouseEvent) => {
    e.preventDefault();
    const startY = e.clientY;
    const startHeight = dock.height;
    const move = (m: MouseEvent) => setHeight(startHeight - (m.clientY - startY));
    const up = () => {
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
    };
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
  };

  if (!dock.open) return null;

  return (
    <div className="dock" style={{ height: dock.height }}>
      <div
        className="dock-grip"
        onMouseDown={drag}
        onKeyDown={(event) => resizeDockFromKeyboard(event, dock.height, setHeight)}
        role="separator"
        aria-orientation="horizontal"
        aria-label="Resize the dock"
        aria-valuemin={DOCK_MIN}
        aria-valuemax={dockMaxHeight()}
        aria-valuenow={dock.height}
        tabIndex={0}
      />
      {/* No bar of its own: the footer below carries the tabs, so the dock is the grip and
          the pane and nothing else. Two rows of controls stacked on top of each other was
          what made "Terminal" appear twice, forty pixels apart, meaning two different
          things. */}
      <div className="dock-body">
        {dock.tab === "agent" ? (
          pane !== null && pane.path === path ? (
            <AgentPane
              pane={pane}
              config={client.agent.config}
              blocks={client.transcript}
              drafts={agent}
              send={send}
            />
          ) : null
        ) : terminal !== null && terminal.path === path ? (
          // Keyed so that ending a session rebuilds the pane, which is what starts a new
          // shell — the terminal owns its own DOM and its session lives in the host, so
          // there is no prop to change that would mean "start over".
          <TerminalPane key={`${terminal.path}:${terminal.mount}`} view={terminal} send={send} />
        ) : null}
      </div>
    </div>
  );
}

/** Something holds the repositories, or a discard is under way. */
function treeBusy({ operations, client }: RepositoryDetailControllers): boolean {
  return operations.operationBusy || client.workingTree.busy;
}

export function DetailRegions(region: RegionProps) {
  const { details, controllers } = region;
  const { client, commitDraft, operations } = controllers;
  const history = client.history?.opening === details.number ? client.history : null;
  return (
    <>
      {/* Above both columns rather than inside one: a stopped merge or rebase is the state
          of the whole repository, not of the pane you happen to be looking at. It draws
          nothing at all when nothing is stopped. */}
      <RecoveryBanner
        recovery={history?.recovery ?? null}
        act={(act) => client.inDetails(act)}
      />
      <div className="split">
        <div className="split-left">
          <Choices
            label="Detail source"
            choices={details.frame.sources}
            chosen={details.source}
            pick={(source) => client.send({ kind: "showSource", source })}
          />
          {renderSource(region)}
          {details.source === "changes" ? (
            <CommitBox
              client={client}
              draft={commitDraft}
              busy={treeBusy(controllers)}
              detailBusy={operations.localBusy}
            />
          ) : null}
        </div>

        <div className="split-right">
          <Choices
            label="Detail view"
            choices={details.frame.tabs}
            chosen={details.tab}
            pick={(tab) => client.send({ kind: "showTab", tab })}
          />
          {renderTab(region)}
        </div>
      </div>
    </>
  );
}

function Choices<T extends string>({
  label,
  choices,
  chosen,
  pick,
}: {
  label: string;
  choices: readonly { id: T; title: string; shortcut: string }[];
  chosen: T;
  pick: (id: T) => void;
}) {
  return (
    <div
      className="segmented segmented-full"
      role="tablist"
      aria-label={label}
      onKeyDown={(event) => moveTab(event, choices, pick)}
    >
      {choices.map(({ id, title, shortcut }) => (
        <button
          key={id}
          type="button"
          role="tab"
          aria-selected={chosen === id}
          tabIndex={chosen === id ? 0 : -1}
          title={shortcut}
          className={chosen === id ? "on" : ""}
          onClick={() => pick(id)}
        >
          {title}
        </button>
      ))}
    </div>
  );
}

function moveTab<T extends string>(
  event: ReactKeyboardEvent<HTMLDivElement>,
  tabs: readonly { id: T }[],
  pick: (tab: T) => void,
) {
  if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
  const buttons = Array.from(
    event.currentTarget.querySelectorAll<HTMLButtonElement>(':scope > [role="tab"]'),
  );
  const target = event.target instanceof HTMLElement ? event.target.closest<HTMLButtonElement>('[role="tab"]') : null;
  const from = target ? buttons.indexOf(target) : -1;
  if (from < 0) return;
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
  pick(tabs[to]!.id);
  buttons[to]?.focus();
}

function dockMaxHeight(): number {
  return Math.max(DOCK_MIN, Math.round(window.innerHeight * DOCK_MAX_FRACTION));
}

function resizeDockFromKeyboard(
  event: ReactKeyboardEvent<HTMLDivElement>,
  height: number,
  setHeight: (height: number) => void,
) {
  if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
  const step = 16;
  const next =
    event.key === "Home"
      ? DOCK_MIN
      : event.key === "End"
        ? dockMaxHeight()
        : event.key === "ArrowUp"
          ? height + step
          : event.key === "ArrowDown"
            ? height - step
            : null;
  if (next === null) return;
  event.preventDefault();
  event.stopPropagation();
  setHeight(next);
}
