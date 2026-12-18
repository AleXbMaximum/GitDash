// A tree of plain paths: no churn, no staging button, and a word only where a file is New. The
// tree itself is Rust's
// (`gitdash_rules::change::tree_lines`).

import { Folder } from "lucide-react";
import type { KeyboardEvent as ReactKeyboardEvent } from "react";
import type { StashFile, TreeLine } from "@/client/generated/host/commands";

export function PathTree({
  files,
  tree,
  active,
  onPick,
}: {
  files: StashFile[];
  tree: TreeLine[];
  /** The key of the diff shown beside it, so the row can say so */
  active: string | null;
  onPick: (key: string) => void;
}) {
  const first = tree.find((line) => line.file !== null)?.file ?? null;
  const focusable = files.some((file) => file.key === active)
    ? active
    : first === null
      ? null
      : files[first]!.key;
  return (
    <div role="listbox" aria-label="Files" onKeyDown={(event) => navigatePaths(event, onPick)}>
      {tree.map((line, index) => {
        // .change already carries 12px of left padding; each level adds one step on top
        const indent = { paddingLeft: 12 + line.depth * 14 };
        if (line.file === null) {
          return (
            <div key={index} className="change change-dir" style={indent}>
              <Folder size={12} className="change-dir-icon" />
              <span className="change-dir-name">{line.name}</span>
            </div>
          );
        }
        const { file, key, note } = files[line.file]!;
        return (
          <div
            key={index}
            className={`change${active === key ? " change-active" : ""}`}
            style={indent}
            role="option"
            aria-selected={active === key}
            tabIndex={focusable === key ? 0 : -1}
            data-path-row={key}
            onClick={() => onPick(key)}
          >
            <span className="change-file">
              <span className="change-name" title={file}>
                {line.name}
              </span>
              {note && <span className="change-label">{note}</span>}
            </span>
          </div>
        );
      })}
    </div>
  );
}

function navigatePaths(event: ReactKeyboardEvent<HTMLDivElement>, onPick: (key: string) => void) {
  if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey || event.nativeEvent.isComposing) {
    return;
  }
  const rows = Array.from(
    event.currentTarget.querySelectorAll<HTMLElement>("[data-path-row]"),
  );
  const current = event.target instanceof HTMLElement
    ? event.target.closest<HTMLElement>("[data-path-row]")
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
    onPick(row.dataset.pathRow!);
    return;
  }
  if ((event.key === "Enter" || event.key === " ") && !event.repeat) {
    event.preventDefault();
    event.stopPropagation();
    onPick(current!.dataset.pathRow!);
  }
}
