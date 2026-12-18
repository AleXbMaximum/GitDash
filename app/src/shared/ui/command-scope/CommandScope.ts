// Semantic commands are dispatched through a stack because GitDash draws several nested surfaces
// in one WebView. Priority defines the surface layer, registration order breaks ties within that
// layer, and a blocking scope can refuse a command without letting an underlying surface execute it.

import { useEffect, useLayoutEffect, useRef } from "react";

export interface ScopedCommand {
  id: string;
  run: () => void;
  enabled?: () => boolean;
}

export type CommandDispatchResult = "handled" | "disabled" | "blocked" | "unhandled";

interface CommandScope {
  token: symbol;
  order: number;
  commands: () => readonly ScopedCommand[];
  blocksUnhandled: () => boolean;
  priority: () => number;
}

const scopes: CommandScope[] = [];
let nextOrder = 0;
const useScopeEffect = typeof document === "undefined" ? useEffect : useLayoutEffect;

export const DISMISS_COMMAND = "ui.dismiss";
export const COMMAND_SCOPE_PRIORITY = {
  window: 0,
  sheet: 10,
  focusedInput: 15,
  overlay: 20,
} as const;

const orderedScopes = () =>
  [...scopes].sort((left, right) =>
    left.priority() === right.priority()
      ? left.order - right.order
      : left.priority() - right.priority(),
  );

/** Execute a semantic command in the top-most scope that owns it. */
export function dispatchCommand(id: string): CommandDispatchResult {
  const ordered = orderedScopes();
  for (let index = ordered.length - 1; index >= 0; index -= 1) {
    const scope = ordered[index]!;
    const command = scope.commands().find((candidate) => candidate.id === id);
    if (command) {
      if (command.enabled && !command.enabled()) return "disabled";
      command.run();
      return "handled";
    }
    if (scope.blocksUnhandled()) return "blocked";
  }
  return "unhandled";
}

/**
 * Register one interaction surface without making every render reorder the scope stack.
 * Command callbacks stay fresh through refs; only opening or closing the surface changes order.
 */
export function useCommandScope(
  commands: readonly ScopedCommand[],
  options: { active?: boolean; blocksUnhandled?: boolean; priority?: number } = {},
): { isTop: () => boolean; isReachable: () => boolean } {
  const token = useRef(Symbol("command-scope"));
  const latestCommands = useRef(commands);
  const latestBlocks = useRef(options.blocksUnhandled === true);
  const latestPriority = useRef(options.priority ?? COMMAND_SCOPE_PRIORITY.window);
  latestCommands.current = commands;
  latestBlocks.current = options.blocksUnhandled === true;
  latestPriority.current = options.priority ?? COMMAND_SCOPE_PRIORITY.window;
  const active = options.active !== false;

  useScopeEffect(() => {
    if (!active) return;
    const scope: CommandScope = {
      token: token.current,
      order: nextOrder++,
      commands: () => latestCommands.current,
      blocksUnhandled: () => latestBlocks.current,
      priority: () => latestPriority.current,
    };
    scopes.push(scope);
    return () => {
      const index = scopes.findIndex((candidate) => candidate.token === token.current);
      if (index >= 0) scopes.splice(index, 1);
    };
  }, [active]);

  return {
    isTop: () => {
      const ordered = orderedScopes();
      return ordered[ordered.length - 1]?.token === token.current;
    },
    // Local exact chords are not semantic commands, but they must honor the same layering.
    // A nonblocking focused surface stays transparent; a dialog, menu, or other blocking
    // overlay makes the lower scope unreachable.
    isReachable: () => {
      const ordered = orderedScopes();
      const index = ordered.findIndex((candidate) => candidate.token === token.current);
      if (index < 0) return false;
      return ordered.slice(index + 1).every((candidate) => !candidate.blocksUnhandled());
    },
  };
}

/** Test-only visibility into the process-local stack, kept free of mutation helpers. */
export function commandScopeDepth(): number {
  return scopes.length;
}
