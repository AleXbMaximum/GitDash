// The commit box, pinned at the foot of the left column while it shows the working tree.
//
// It lives here rather than inside ChangesPane so that the column, not the change list, owns
// where it sits. It belongs to the working tree, so beneath Stash and Work trees, which show
// other sets of files, it is not drawn. The draft lives in CommitDraft and survives the switch.
//
// The primary Commit action has one deterministic policy: if anything is already staged, it
// takes exactly that index; if nothing is staged, it stages the working tree and commits it.
// The engine makes that choice from the live index at execution time, rather than trusting
// the detail snapshot drawn here.
//
// The chevron beside Commit holds the variants: Commit all, Amend, the sign-off preference,
// and Undo last commit. Amend and Undo rewrite the branch tip, so each passes through a
// ConfirmDialog that names the exact commit — and turns its button into a danger button when
// that commit is already on the upstream, because then the rewrite makes the branch diverge.

import { useRef } from "react";
import { ChevronDown } from "lucide-react";
import type { CommitScope } from "@/client/generated/host/commands";
import { acceleratorLabel, matchesAccelShortcut } from "@/shared/lib/keyboard";
import type { ClientView } from "@/entities/client/model/ClientView";
import type { CommitDraft } from "@/features/working-tree/model/CommitDraft";
import { Menu, MenuDivider, MenuItem } from "@/shared/ui/menu/Menu";
import { useAutoGrow } from "@/shared/ui/input/useAutoGrow";

export function CommitBox({
  client,
  draft,
  busy,
  detailBusy,
}: {
  client: ClientView;
  draft: CommitDraft;
  /** Something holds the repositories, so nothing here may start. */
  busy: boolean;
  /** The open repository is being read or changed. */
  detailBusy: boolean;
}) {
  const message = draft.read(client.details?.number ?? null, client.workingTree.committed);
  const { signoff } = client.workingTree;
  const commit = (scope: CommitScope, amend = false) =>
    client.inDetails({ kind: "commit", message, scope, amend });
  const box = useRef<HTMLTextAreaElement>(null);
  useAutoGrow(box, message);
  const facts = client.openChanges?.commit ?? null;
  const canCommit = facts !== null && facts.blocked === null && message.trim() !== "" && !busy;

  // This is deliberately not `{ all: staged.length === 0 }`. The detail snapshot can become
  // stale between paint and press; the engine must inspect the live staged delta and choose
  // staged else all there, or an external `git add` in that gap could silently widen the commit.
  const commitDefault = () => commit("stagedElseAll");

  const commitHelp =
    facts === null
      ? ""
      : (facts.blocked ??
        (message.trim() === ""
          ? facts.messageFirst
          : `${facts.readyHelp} (${acceleratorLabel()}⏎). ${facts.readyNote}`));
  const amend = facts?.amend ?? null;
  const undo = facts?.undo ?? null;

  return (
    <div className="composer-box">
      {/* Keep the primary action beside the draft while the Staged section remains the one
          authoritative account of which files an index-based commit will include. */}
      <div className="composer-field">
      <textarea
        ref={box}
        className="composer-input"
        aria-label="Commit message"
        placeholder="Commit message"
        rows={1}
        value={message}
        disabled={busy}
        onChange={(e) => {
          draft.set(e.target.value);
          client.inDetails({ kind: "commitDraftChanged" });
        }}
        // The accelerator commits from the message box; plain Enter remains a newline.
        onKeyDown={(e) => {
          // A non-empty draft owns the first bare Escape, but the draft itself is evidence and
          // must survive. Blurring hands the next Escape back to the sheet. During composition,
          // Escape still belongs to the input method.
          if (
            e.key === "Escape" &&
            message !== "" &&
            !e.nativeEvent.isComposing &&
            e.nativeEvent.keyCode !== 229 &&
            !e.repeat &&
            !e.altKey &&
            !e.ctrlKey &&
            !e.metaKey &&
            !e.shiftKey
          ) {
            e.preventDefault();
            e.nativeEvent.stopPropagation();
            e.currentTarget.blur();
            return;
          }
          if (matchesAccelShortcut(e.nativeEvent, "Enter") && canCommit) {
            e.preventDefault();
            commitDefault();
          }
        }}
      />
        <div className="composer-send">
          {detailBusy ? <span className="spin">◌</span> : null}
          <button
            type="button"
            className="btn btn-pill btn-primary"
            title={commitHelp}
            disabled={!canCommit}
            onClick={commitDefault}
          >
            Commit
          </button>
          <Menu
            className="btn btn-pill composer-more"
            title={facts?.moreHelp}
            align="end"
            trigger={<ChevronDown size={12} />}
          >
            <MenuItem
              disabled={!canCommit}
              title={facts?.allHelp}
              onClick={() => commit("all")}
            >
              Commit all changes
            </MenuItem>
            <MenuItem
              disabled={busy || amend === null}
              title={facts?.amendHelp}
              onClick={() => commit("staged", true)}
            >
              Amend last commit…
            </MenuItem>
            <MenuDivider />
            <MenuItem
              checked={signoff}
              keepOpen
              title={facts?.signoffHelp}
              onClick={() => client.inDetails({ kind: "setSignoff", on: !signoff })}
            >
              Sign-off trailer
            </MenuItem>
            <MenuDivider />
            <MenuItem
              danger
              disabled={busy || undo === null}
              title={facts?.undoHelp}
              onClick={() => undo && client.inDetails({ kind: "undoLastCommit", parent: undo.parent })}
            >
              Undo last commit…
            </MenuItem>
          </Menu>
        </div>
      </div>
    </div>
  );
}
