import { ArrowDownUp, ArrowUp, ShieldCheck, type LucideIcon } from "lucide-react";
import type { ExitKind, StateExit } from "@/client/generated/host/commands";

const EXIT_ICONS: Record<ExitKind, LucideIcon> = {
  resolve: ArrowDownUp,
  publishBranch: ArrowUp,
  publishProject: ArrowUp,
  trust: ShieldCheck,
};

/**
 * The one act a repository's state calls for, where that state makes the rail's routine verbs
 * impossible.
 *
 * It takes the rail's own two-line height and keeps why the others are gone on its hover: extra
 * visible lines would make this the one row in the list taller than its neighbours.
 */
export function StateExitAction({
  exit,
  enabled,
  onClick,
}: {
  exit: StateExit;
  enabled: boolean;
  onClick: () => void;
}) {
  const Icon = EXIT_ICONS[exit.kind];
  return (
    <div className="state-exit" role="group" aria-label={exit.state}>
      <button
        type="button"
        className="state-exit-button"
        disabled={!enabled}
        title={exit.help}
        aria-label={exit.help}
        onClick={(event) => {
          event.stopPropagation();
          onClick();
        }}
      >
        <span className="state-exit-title">
          <Icon size={13} aria-hidden="true" />
          {exit.title}
          {exit.ahead !== null ? (
            <span className="state-exit-count-ahead" aria-hidden="true">
              ↑{exit.ahead}
            </span>
          ) : null}
          {exit.behind !== null ? (
            <span className="state-exit-count-behind" aria-hidden="true">
              ↓{exit.behind}
            </span>
          ) : null}
        </span>
        <span className="state-exit-solution">{exit.solution}</span>
      </button>
    </div>
  );
}

/**
 * The action buttons at the end of a row use the original compact two-line rail: icon and
 * count share the first line, with the unambiguous verb directly underneath.
 *
 * The number sits against the button it belongs to rather than being piled up at the left
 * of the row — `↓3` means "this Pull will bring in three commits", and putting it elsewhere
 * would force the eye back and forth between two columns.
 *
 * The rail remains right-aligned and each action uses a fixed column so the controls scan
 * vertically across repositories; a working-tree summary grows to the left of that stable edge.
 */
export function ActionButton({
  icon,
  title,
  tint,
  framed,
  quiet = false,
  help,
  enabled,
  onClick,
  count,
}: {
  icon: React.ReactNode;
  title: string;
  tint?: "blue" | "orange";
  /// Marks the action that opens a reading surface; CSS may distinguish it without adding
  /// another permanent outline to every repository row.
  framed?: boolean;
  /// Nothing is known to be waiting for this verb. It stays exactly as pressable — pressing
  /// it is how the remote gets rechecked — but its icon steps back until its item is hovered
  /// or focused, so the verbs that do have work stand out in a long list.
  quiet?: boolean;
  help: string;
  enabled: boolean;
  onClick: () => void;
  count?: React.ReactNode;
}) {
  return (
    <button
      type="button"
      className={`action${tint && enabled ? ` action-${tint}` : ""}${framed ? " action-framed" : ""}${quiet ? " action-quiet" : ""}`}
      title={help}
      disabled={!enabled}
      onClick={(e) => {
        e.stopPropagation();
        onClick();
      }}
    >
      <span className="action-glyph">
        {icon}
        {count}
      </span>
      <span className="action-label">{title}</span>
    </button>
  );
}
