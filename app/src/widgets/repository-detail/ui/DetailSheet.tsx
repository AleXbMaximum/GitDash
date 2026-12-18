// The detail popup for one repository.

//
// Three regions, and the split between them is the point: **the left column and the wide pane
// are ways of looking at this repository; the dock is where you type.** Diff, Graph and Stash
// were once five peer tabs alongside Agent and Terminal, which asserted a sameness that is
// not there — the two typing panes own their own focus and their own Escape, and the other
// three never do.
//
// So: the left column picks which files (the working tree's changes, a stash, or a work tree),
// the wide pane shows what was picked or the history instead, and the dock spans the full
// width underneath because a terminal is wide and short by nature. Three columns was tried on
// paper and does not fit: a readable graph, a file tree and eighty columns of terminal want
// about 1477px, and the sheet has 1034px at the default window size.

import { useEffect, useRef } from "react";
import { ChevronDown, ChevronUp, TriangleAlert } from "lucide-react";
import {
  WINDOW_COMMANDS,
  type DetailsView,
  type Step,
  type WindowCommand,
} from "@/client/generated/host/commands";
import type { RepositoryRequests } from "@/entities/operation/model/RepositoryRequests";
import { BranchMenu } from "@/entities/repository/ui/BranchMenu";
import { isAccel, matchesAccelShortcut } from "@/shared/lib/keyboard";
import {
  COMMAND_SCOPE_PRIORITY,
  DISMISS_COMMAND,
  dispatchCommand,
  useCommandScope,
} from "@/shared/ui/command-scope/CommandScope";
import { useFocusTrap } from "@/shared/ui/dialog/Dialog";
import { Badge, Placeholder } from "@/shared/ui/feedback/Feedback";
import type { RepositoryDetailControllers } from "@/widgets/repository-detail/model/RepositoryDetailControllers";
import { DetailFooter } from "@/widgets/repository-detail/ui/DetailFooter";
import { DetailRegions, Dock } from "@/widgets/repository-detail/ui/DetailRegions";

export function DetailSheet({
  details,
  controllers,
  requests,
}: {
  details: DetailsView;
  controllers: RepositoryDetailControllers;
  requests: RepositoryRequests;
}) {
  const { client, operations } = controllers;
  const { path, frame, previous, next } = details;
  const trap = useFocusTrap<HTMLDivElement>();
  const idle = !client.catalog.scanning && !operations.operationBusy;

  // Closing Details and stepping to another repository both ask Rust, which asks first when
  // the open file has unsaved changes.
  const leave = (to: string | null) => client.send({ kind: "leaveDetails", to });
  const requestCloseDetail = () => leave(null);
  const step = (to: Step) => {
    if (to.path !== null) leave(to.path);
  };

  const remoteAction = (id: WindowCommand, possible = true) => ({
    id,
    enabled: () =>
      frame.actions.kind === "transfer" && possible && idle && !typingSurfaceFocused(),
    run: () => client.send({ kind: "detailTransfer", generation: details.transferGeneration, command: id, opening: details.number }),
  });
  const commandScope = useCommandScope(
    [
      { id: DISMISS_COMMAND, run: requestCloseDetail },
      remoteAction(WINDOW_COMMANDS.pull),
      remoteAction(WINDOW_COMMANDS.saveOrSync),
      remoteAction(
        WINDOW_COMMANDS.push,
        frame.actions.kind === "transfer" && frame.actions.canPush,
      ),
    ],
    {
      blocksUnhandled: true,
      priority: COMMAND_SCOPE_PRIORITY.sheet,
    },
  );

  // The key handler is bound once; it acts on the render that is current.
  const latest = useRef({ frame, previous, next, step });
  latest.current = { frame, previous, next, step };

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // Dialogs and menus register a higher scope. Editors and the terminal keep their plain
      // input keys, while these exact application chords may still navigate Details; remote
      // commands have the separate active-focus gate declared in the scope above.
      if (e.defaultPrevented || !commandScope.isReachable()) return;
      if (
        e.key === "Escape" &&
        !e.altKey &&
        !e.ctrlKey &&
        !e.metaKey &&
        !e.shiftKey &&
        !e.repeat &&
        !e.isComposing &&
        e.keyCode !== 229
      ) {
        e.preventDefault();
        e.stopPropagation();
        dispatchCommand(DISMISS_COMMAND);
        return;
      }

      // Ctrl+J for the dock, which is where every editor with a bottom panel puts it.
      if (e.code === "KeyJ" && matchesAccelShortcut(e, "j")) {
        e.preventDefault();
        client.send({ kind: "toggleDock" });
        return;
      }

      // Ctrl+[ and Ctrl+] step through the list. Left to a focused editor or terminal, where
      // Ctrl+[ is Escape to a shell.
      if (
        (matchesAccelShortcut(e, "[") || matchesAccelShortcut(e, "]")) &&
        !typingSurfaceFocused()
      ) {
        e.preventDefault();
        latest.current.step(e.key === "]" ? latest.current.next : latest.current.previous);
        return;
      }

      // **`e.code`, not `e.key`.** Layouts such as AZERTY put symbols on the unshifted digit
      // row, where `e.key` is "&" rather than "1". The physical key is what these mean.
      if (
        e.isComposing ||
        e.keyCode === 229 ||
        e.repeat ||
        e.shiftKey ||
        e.getModifierState("AltGraph") ||
        !isAccel(e)
      ) {
        return;
      }
      const digit = /^Digit([1-9])$/.exec(e.code);
      if (!digit) return;
      const at = Number(digit[1]) - 1;
      // Digit chords only navigate reading surfaces; view navigation must not start a shell.
      const source = e.altKey ? latest.current.frame.sources[at] : undefined;
      const tab = e.altKey ? undefined : latest.current.frame.tabs[at];
      if (source) client.send({ kind: "showSource", source: source.id });
      else if (tab) client.send({ kind: "showTab", tab: tab.id });
      else return;
      e.preventDefault();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [client, commandScope]);

  return (
    <div className="scrim scrim-sheet" onMouseDown={requestCloseDetail}>
      <div
        ref={trap}
        className="sheet"
        role="dialog"
        aria-modal="true"
        aria-label={frame.accessibleName}
        onMouseDown={(e) => e.stopPropagation()}
      >
        <div className="sheet-header">
          <div className="sheet-header-line">
            <span className="sheet-step" role="group" aria-label="Step through the list">
              <button
                type="button"
                className="mini"
                disabled={previous.path === null}
                aria-label="Previous repository"
                title={previous.help}
                onClick={() => step(previous)}
              >
                <ChevronUp size={14} />
              </button>
              <button
                type="button"
                className="mini"
                disabled={next.path === null}
                aria-label="Next repository"
                title={next.help}
                onClick={() => step(next)}
              >
                <ChevronDown size={14} />
              </button>
            </span>
            <span className="sheet-title">{frame.title}</span>
            {/* The same branch control the row renders; it also provides the direct way out
                of a detached HEAD that this sheet can create. */}
            <BranchMenu
              picker={client.row(path).branch}
              idle={idle}
              checkout={(branch) => client.send({ kind: "checkout", path, branch })}
              createBranch={() => requests.createBranch(path)}
            />
            {frame.ahead !== null ? <Badge text={frame.ahead} color="blue" /> : null}
            {frame.behind !== null ? <Badge text={frame.behind} color="orange" /> : null}
            {frame.readOnly ? (
              <Badge text={frame.readOnly.text} color="gray" title={frame.readOnly.help} />
            ) : null}
            <span className="spacer" />
            <span className="sheet-remote" title={frame.remoteHelp || undefined}>
              {frame.remote}
            </span>
          </div>
          <div className="sheet-path" title={path}>
            {path}
          </div>
        </div>

        <div className="sheet-body">
          <div className="regions">
            {client.openChanges ? (
              <DetailRegions details={details} controllers={controllers} />
            ) : details.loading ? (
              <div className="split">
                <Placeholder icon={<span className="spin">◌</span>} title="Loading repository…" />
              </div>
            ) : (
              <div className="split">
                <Placeholder
                  icon={<TriangleAlert size={26} />}
                  title="Couldn't load"
                  role="alert"
                  description={details.error ?? "Unknown error — try again"}
                  action={
                    <div className="placeholder-actions">
                      <button
                        type="button"
                        className="btn"
                        onClick={() => client.send({ kind: "reloadDetails" })}
                      >
                        Retry
                      </button>
                    </div>
                  }
                />
              </div>
            )}
            <Dock dock={details.dock} path={path} controllers={controllers} />
          </div>
        </div>

        <DetailFooter
          details={details}
          idle={idle}
          controllers={controllers}
          requests={requests}
          onClose={requestCloseDetail}
        />
      </div>

    </div>
  );
}

function typingSurfaceFocused(): boolean {
  const target = document.activeElement;
  if (!(target instanceof HTMLElement)) return false;
  return (
    target.closest(
      "input, textarea, select, [contenteditable='true'], .term-host, .xterm",
    ) !== null
  );
}
