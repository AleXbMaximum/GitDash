// The change list — one of the left column's sources. What it lists, in which section and under
// which folder, and what each row's actions name are Rust's (`gitdash_rules::change::list`,
// which also says why the index is the model rather than a checkbox per file). Which rows
// have focus is this page's.

import { BadgeCheck, CircleMinus, CirclePlus, Folder, TriangleAlert } from "lucide-react";
import { useEffect, type KeyboardEvent as ReactKeyboardEvent } from "react";
import type {
  ChangeFolder,
  ChangeRow,
  ChangeSection,
  SectionKind,
} from "@/client/generated/host/commands";
import { ContextMenu, MenuDivider, MenuItem } from "@/shared/ui/menu/Menu";
import type { ClientView } from "@/entities/client/model/ClientView";
import { DiscardRecoveryDetails } from "@/features/working-tree/ui/DiscardRecoveryDetails";

export interface ChangesPaneProps {
  /** The repository's own folder. */
  path: string;
  client: ClientView;
  /** Something holds the repositories, so nothing here may start. */
  busy: boolean;
  diffTarget: string | null;
  onFocusDiff: (key: string) => void;
  hasEditor: boolean;
  openInEditor: (path: string) => Promise<void>;
  onEdit: (file: string) => void | Promise<void>;
  /** Optional hand-off for a separately-owned, confirmed Discard flow. */
  onDiscard?: (action: number) => void;
  /** A second line under "Working tree clean", for what the clean tree means beyond it. */
  cleanNote?: string;
}

export function ChangesPane({
  path,
  client,
  busy,
  diffTarget,
  onFocusDiff,
  hasEditor,
  openInEditor,
  onEdit,
  onDiscard,
  cleanNote,
}: ChangesPaneProps) {
  useEffect(() => {
    client.inDetails({ kind: "loadDiscardRecoveries" });
  }, [path, client]);

  const list = client.openChanges;
  const sections = list?.sections ?? [];
  const focusable =
    diffTarget && list?.keys.includes(diffTarget) ? diffTarget : (list?.keys[0] ?? null);
  const act = (action: number) => client.inDetails({ kind: "applyChange", action, discard: false });
  const openFile = (file: string) => {
    openInEditor(joinRepoPath(path, file)).catch((error: unknown) => {
      const said = error instanceof Error ? error.message : String(error);
      client.inDetails({ kind: "editorFailed", file, error: said });
    });
  };

  return (
    <div className="changes">
      <DiscardRecoveryInventory client={client} busy={busy} />
      {sections.length === 0 ? (
        <div className="changes-clean">
          <BadgeCheck size={22} className="icon-green" />
          <span>Working tree clean</span>
          {cleanNote ? <span>{cleanNote}</span> : null}
        </div>
      ) : (
        <div
          className="changes-list"
          role="list"
          aria-label="Working tree files"
          onKeyDown={(event) => navigateChanges(event, onFocusDiff)}
        >
          {sections.map((section) => (
            <Section
              key={section.kind}
              section={section}
              busy={busy}
              diffTarget={diffTarget}
              focusable={focusable}
              onFocusDiff={onFocusDiff}
              hasEditor={hasEditor}
              openFile={openFile}
              onEdit={onEdit}
              onDiscard={section.discardable ? onDiscard : undefined}
              onAct={act}
            />
          ))}
        </div>
      )}
    </div>
  );
}

function DiscardRecoveryInventory({ client, busy }: { client: ClientView; busy: boolean }) {
  const { recoveries, phase, error } = client.workingTree.recoveries;
  if (recoveries.length === 0 && (phase === "idle" || phase === "ready")) return null;

  return (
    <section className="discard-recoveries" aria-label="Discard recoveries">
      <div className="pane-title">
        <span className="pane-title-text">Discard recoveries</span>
        {recoveries.length > 0 ? <span className="pane-count">{recoveries.length}</span> : null}
        <span className="spacer" />
        {phase === "loading" ? (
          <span className="discard-recovery-loading" role="status">
            Refreshing…
          </span>
        ) : null}
        {phase === "error" ? (
          <button
            type="button"
            className="link"
            disabled={busy}
            onClick={() => client.inDetails({ kind: "loadDiscardRecoveries" })}
          >
            Retry
          </button>
        ) : null}
      </div>
      {error ? (
        <div className="discard-recovery-error" role="alert">
          {error}
        </div>
      ) : null}
      {recoveries.length > 0 ? (
        <div className="discard-recovery-list">
          {recoveries.map((recovery) => (
            <article className="discard-recovery" key={recovery.recoveryId}>
              <DiscardRecoveryDetails recovery={recovery} />
              <div className="discard-recovery-actions">
                <button
                  type="button"
                  className="btn"
                  disabled={busy || !recovery.sealed}
                  title={recovery.undoHelp}
                  onClick={() =>
                    client.inDetails({ kind: "undoDiscard", recoveryId: recovery.recoveryId })
                  }
                >
                  Undo…
                </button>
                <button
                  type="button"
                  className="btn btn-danger"
                  disabled={busy}
                  title={recovery.forgetHelp}
                  onClick={() =>
                    client.inDetails({ kind: "forgetDiscardRecovery", recoveryId: recovery.recoveryId })
                  }
                >
                  Forget…
                </button>
              </div>
            </article>
          ))}
        </div>
      ) : null}
    </section>
  );
}

const SECTION_ICON: Record<SectionKind, React.ReactNode> = {
  conflicts: <TriangleAlert size={14} />,
  staged: <CircleMinus size={14} />,
  changes: <CirclePlus size={14} />,
};

interface RowProps {
  busy: boolean;
  diffTarget: string | null;
  focusable: string | null;
  onFocusDiff: (key: string) => void;
  hasEditor: boolean;
  /** Open a path of the repository in the external editor. */
  openFile: (path: string) => void;
  onEdit: (file: string) => void | Promise<void>;
  onDiscard?: (action: number) => void;
  onAct: (action: number) => void;
}

function Section({ section, ...rows }: RowProps & { section: ChangeSection }) {
  const { verb } = section;
  return (
    <section>
      <div className="pane-title">
        <span className="pane-title-text">{section.title}</span>
        <span className="pane-count">{section.count}</span>
        <span className="spacer" />
        <button
          type="button"
          className="link"
          disabled={rows.busy}
          onClick={() => rows.onAct(section.action)}
        >
          {verb} all
        </button>
      </div>
      {section.note ? <div className="pane-note">{section.note}</div> : null}
      <Tree
        folders={section.folders}
        files={section.files}
        depth={0}
        staged={section.staged}
        verb={verb}
        icon={SECTION_ICON[section.kind]}
        {...rows}
      />
    </section>
  );
}

/// One level of the tree: folders first, each a row of its own with its children indented one
/// step, then this level's files
function Tree({
  folders,
  files,
  depth,
  staged,
  verb,
  icon,
  ...rows
}: RowProps & {
  folders: ChangeFolder[];
  files: ChangeRow[];
  depth: number;
  staged: boolean;
  verb: string;
  icon: React.ReactNode;
}) {
  const { busy, diffTarget, focusable, onFocusDiff, onAct } = rows;
  // .change already carries 12px of left padding; each level adds one step on top
  const indent = (extra: number) => ({ paddingLeft: 12 + (depth + extra) * 14 });

  return (
    <>
      {folders.map((folder) => {
        const targetProps: ChangeRowTargetProps = {
          className: "change change-dir change-dir-action",
          style: indent(0),
          role: "listitem",
          tabIndex: -1,
          "aria-label": `${folder.path} directory`,
          "data-change-row": folder.path,
          "data-directory-path": folder.path,
        };
        return (
          <div key={folder.path} role="none">
            <ContextMenu
              menu={<DirectoryMenu folder={folder} verb={verb} {...rows} />}
              targetProps={targetProps}
            >
              <Folder size={12} className="change-dir-icon" />
              <span className="change-dir-name">{folder.name}</span>
            </ContextMenu>
            <Tree
              folders={folder.folders}
              files={folder.files}
              depth={depth + 1}
              staged={staged}
              verb={verb}
              icon={icon}
              {...rows}
            />
          </div>
        );
      })}
      {files.map((row) => {
        const targetProps: ChangeRowTargetProps = {
          className: `change${diffTarget === row.key ? " change-active" : ""}`,
          style: indent(0),
          role: "listitem",
          "aria-current": diffTarget === row.key ? "true" : undefined,
          tabIndex: focusable === row.key ? 0 : -1,
          "data-change-row": row.key,
          "data-change-key": row.key,
          // Clicking the row scrolls the diff pane to this file. Buttons swallow their own
          // clicks.
          onClick: () => onFocusDiff(row.key),
        };
        return (
          <ContextMenu
            key={row.key}
            menu={<FileMenu row={row} staged={staged} verb={verb} {...rows} />}
            targetProps={targetProps}
          >
            <button
              type="button"
              className="mini"
              disabled={busy}
              title={row.actTitle}
              onClick={(e) => {
                e.stopPropagation();
                onAct(row.action);
              }}
            >
              {icon}
            </button>
            <span className={`change-code change-${row.tone}`}>{row.badge}</span>
            <span className="change-file">
              <span className="change-name" title={row.title}>
                {row.name}
              </span>
              <span className="change-label">{row.label}</span>
            </span>
          </ContextMenu>
        );
      })}
    </>
  );
}

interface ChangeRowTargetProps extends React.HTMLAttributes<HTMLDivElement> {
  "data-change-row": string;
  "data-change-key"?: string;
  "data-directory-path"?: string;
}

function DirectoryMenu({
  folder,
  verb,
  busy,
  hasEditor,
  openFile,
  onDiscard,
  onAct,
}: RowProps & { folder: ChangeFolder; verb: string }) {
  const { path } = folder;
  const treeVerb = `${verb} Tree`;
  return (
    <>
      <MenuItem
        disabled={!hasEditor}
        title={hasEditor ? `Open ${path} in your editor` : "No external editor found"}
        onClick={() => openFile(path)}
      >
        Open folder in editor
      </MenuItem>
      <MenuDivider />
      <MenuItem
        disabled={busy}
        title={folder.actTitle}
        onClick={() => onAct(folder.action)}
      >
        {treeVerb}
      </MenuItem>
      {onDiscard ? (
        <>
          <MenuDivider />
          <MenuItem
            danger
            disabled={busy}
            onClick={() => onDiscard(folder.action)}
          >
            Discard tree changes…
          </MenuItem>
        </>
      ) : null}
    </>
  );
}

function FileMenu({
  row,
  staged,
  verb,
  busy,
  hasEditor,
  openFile,
  onEdit,
  onDiscard,
  onAct,
}: RowProps & { row: ChangeRow; staged: boolean; verb: string }) {
  const change = row;
  const editLabel = staged ? "Edit working copy" : "Edit in GitDash";
  return (
    <>
      <MenuItem onClick={() => void onEdit(change.file)}>
        {editLabel}
      </MenuItem>
      <MenuItem
        disabled={!hasEditor}
        title={hasEditor ? `Open ${change.file} in your editor` : "No external editor found"}
        onClick={() => openFile(change.file)}
      >
        Open in editor
      </MenuItem>
      <MenuDivider />
      <MenuItem
        disabled={busy}
        onClick={() => onAct(row.action)}
      >
        {verb}
      </MenuItem>
      {onDiscard ? (
        <>
          <MenuDivider />
          <MenuItem
            danger
            disabled={busy}
            onClick={() => onDiscard(row.action)}
          >
            Discard changes…
          </MenuItem>
        </>
      ) : null}
    </>
  );
}

function joinRepoPath(repoPath: string, relativePath: string): string {
  const separator = repoPath.endsWith("/") ? "" : "/";
  return `${repoPath}${separator}${relativePath.replace(/^\/+/, "")}`;
}

function navigateChanges(
  event: ReactKeyboardEvent<HTMLDivElement>,
  onFocusDiff: (key: string) => void,
) {
  if (
    event.altKey ||
    event.ctrlKey ||
    event.metaKey ||
    event.shiftKey ||
    event.nativeEvent.isComposing ||
    (event.target instanceof HTMLElement && event.target.closest("button"))
  ) {
    return;
  }
  const rows = Array.from(
    event.currentTarget.querySelectorAll<HTMLElement>("[data-change-row]"),
  );
  const current = event.target instanceof HTMLElement
    ? event.target.closest<HTMLElement>("[data-change-row]")
    : null;
  const at = current ? rows.indexOf(current) : -1;
  if (at < 0) return;
  const to =
    event.key === "Home"
      ? 0
      : event.key === "End"
        ? rows.length - 1
        : event.key === "ArrowUp"
          ? Math.max(0, at - 1)
          : event.key === "ArrowDown"
            ? Math.min(rows.length - 1, at + 1)
            : -1;
  if (to >= 0) {
    event.preventDefault();
    event.stopPropagation();
    const row = rows[to]!;
    row.focus();
    if (row.dataset.changeKey) onFocusDiff(row.dataset.changeKey);
    return;
  }
  if (
    current!.dataset.changeKey &&
    (event.key === "Enter" || event.key === " ") &&
    !event.repeat
  ) {
    event.preventDefault();
    event.stopPropagation();
    onFocusDiff(current!.dataset.changeKey);
  }
}
