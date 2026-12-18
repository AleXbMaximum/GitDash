import { useLayoutEffect, useRef, useState } from "react";
import type {
  FocusEvent as ReactFocusEvent,
  KeyboardEvent as ReactKeyboardEvent,
  ReactNode,
  RefObject,
} from "react";
import { Inbox, LayoutGrid, ListFilter, Pin, RotateCw, TriangleAlert } from "lucide-react";
import type { EmptyList, GroupView, ListingView } from "@/client/generated/host/commands";
import type { ClientView } from "@/entities/client/model/ClientView";
import type { RepositoryRequests } from "@/entities/operation/model/RepositoryRequests";
import { ownerColor } from "@/shared/lib/color";
import { Placeholder } from "@/shared/ui/feedback/Feedback";
import { ContextMenu, MenuItem } from "@/shared/ui/menu/Menu";
import type { RepositoryListControllers } from "@/widgets/repository-list/model/RepositoryListControllers";
import {
  nextRepositoryFocus,
  nextSpatialRepositoryFocus,
} from "@/widgets/repository-list/model/repositoryFocus";
import { BatchCheckbox } from "@/widgets/repository-list/ui/BatchCheckbox";
import { RepositoryCard } from "@/widgets/repository-list/ui/card/RepositoryCard";
import { SkippedRepositoryCard } from "@/widgets/repository-list/ui/card/SkippedRepositoryCard";
import { RepositoryRow } from "@/widgets/repository-list/ui/row/RepositoryRow";
import { SkippedRepositoryRow } from "@/widgets/repository-list/ui/row/SkippedRepositoryRow";

export function RepositoryList({
  controllers,
  requests,
  onAddFolder,
}: {
  controllers: RepositoryListControllers;
  requests: RepositoryRequests;
  onAddFolder: () => void;
}) {
  const { client } = controllers;
  const { groups, layout, empty } = client.listing;
  const keyboardPaths = groups.flatMap((group) => group.paths);
  const [focusedPath, setFocusedPath] = useState<string | null>(null);
  const list = useRef<HTMLDivElement>(null);
  const notePinPress = usePinFocus(list, client, keyboardPaths);
  // Filtering may remove the former cursor. Keep exactly one item in the tab order without
  // mutating the independent batch checkbox selection.
  const activePath =
    focusedPath && keyboardPaths.includes(focusedPath)
      ? focusedPath
      : keyboardPaths[0] ?? null;

  const focusRepository = (container: HTMLElement, path: string) =>
    repositoryItem(container, path)?.focus();

  const onListFocus = (event: ReactFocusEvent<HTMLDivElement>) => {
    const target = event.target;
    if (!(target instanceof HTMLElement) || !target.dataset.repositoryPath) return;
    setFocusedPath(target.dataset.repositoryPath);
  };

  const onListKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (
      event.altKey ||
      event.ctrlKey ||
      event.metaKey ||
      event.shiftKey ||
      event.nativeEvent.isComposing
    ) {
      return;
    }
    const target = event.target;
    if (!(target instanceof HTMLElement) || !target.dataset.repositoryPath) return;
    const path = target.dataset.repositoryPath;
    if (!keyboardPaths.includes(path)) return;

    const isLinearNavigation =
      event.key === "Home" ||
      event.key === "End" ||
      (layout === "list" &&
        (event.key === "ArrowUp" || event.key === "ArrowDown"));
    const isCardNavigation =
      layout === "cards" &&
      (event.key === "ArrowLeft" ||
        event.key === "ArrowRight" ||
        event.key === "ArrowUp" ||
        event.key === "ArrowDown");
    if (isLinearNavigation || isCardNavigation) {
      const next = isCardNavigation
        ? nextSpatialRepositoryFocus(
            Array.from(
              event.currentTarget.querySelectorAll<HTMLElement>(
                "[data-repository-path]",
              ),
              (item) => {
                const bounds = item.getBoundingClientRect();
                return {
                  path: item.dataset.repositoryPath!,
                  left: bounds.left,
                  top: bounds.top,
                  right: bounds.right,
                  bottom: bounds.bottom,
                };
              },
            ),
            path,
            event.key as "ArrowLeft" | "ArrowRight" | "ArrowUp" | "ArrowDown",
          )
        : nextRepositoryFocus(
            keyboardPaths,
            path,
            event.key as "ArrowUp" | "ArrowDown" | "Home" | "End",
          );
      if (!next) return;
      event.preventDefault();
      event.stopPropagation();
      setFocusedPath(next);
      focusRepository(event.currentTarget, next);
      return;
    }
    if (event.repeat) return;
    if (event.key === "Enter") {
      event.preventDefault();
      event.stopPropagation();
      client.send({ kind: "openDetails", path });
    } else if (event.key === " " && client.row(path).canUpdate && !client.place(path).outsideStatusHelp) {
      event.preventDefault();
      event.stopPropagation();
      client.send({ kind: "select", path, on: !client.place(path).selected });
    }
  };

  if (empty) return <EmptyListing empty={empty} client={client} onAddFolder={onAddFolder} />;

  return (
    <div
      ref={list}
      className={listRootClassName(client.listing)}
      onClickCapture={notePinPress}
      onFocusCapture={onListFocus}
      onKeyDown={onListKeyDown}
      aria-label="Repositories"
    >
      {groups.map((group, groupIndex) => {
        const headingId = `repository-group-${groupIndex}`;
        return (
          <section key={group.id}>
            <GroupHeader group={group} client={client} headingId={headingId} />
            <div
              className={`repository-items repository-items-${layout}`}
              role="list"
              aria-labelledby={headingId}
            >
              {group.paths.map((path) => {
                const row = client.row(path);
                const item = { row, place: client.place(path) };
                const shared = {
                  item,
                  controllers,
                  requests,
                  keyboardTarget: {
                    tabIndex: activePath === path ? 0 : -1,
                    role: "listitem" as const,
                    "aria-label": `${row.rel} repository`,
                    "data-repository-path": path,
                  },
                };
                if (layout === "cards") {
                  return row.canUpdate ? (
                    <RepositoryCard key={path} {...shared} />
                  ) : (
                    <SkippedRepositoryCard key={path} {...shared} />
                  );
                }
                return row.canUpdate ? (
                  <RepositoryRow key={path} {...shared} />
                ) : (
                  <SkippedRepositoryRow key={path} {...shared} />
                );
              })}
            </div>
          </section>
        );
      })}
    </div>
  );
}

const repositoryItem = (container: HTMLElement, path: string) =>
  Array.from(container.querySelectorAll<HTMLElement>("[data-repository-path]")).find(
    (candidate) => candidate.dataset.repositoryPath === path,
  );

/**
 * Keeps the keyboard on a Pin control whose repository it just moved to another group, which
 * removes the control and draws a new one there. Returns what to run before a press in the list.
 */
function usePinFocus(
  list: RefObject<HTMLDivElement | null>,
  client: ClientView,
  listed: readonly string[],
): () => void {
  const pressed = useRef<{ path: string; pinned: boolean } | null>(null);
  useLayoutEffect(() => {
    const before = pressed.current;
    if (!before || !list.current) return;
    if (listed.includes(before.path) && client.place(before.path).pinned === before.pinned) return;
    pressed.current = null;
    // Anything else that has focus by now was chosen since the press.
    if (document.activeElement !== document.body) return;
    const item = repositoryItem(list.current, before.path);
    // Moving to or from the first group can move the control well outside the old viewport.
    // Ordinary focus scrolling keeps the restored keyboard target visible.
    item?.querySelector<HTMLButtonElement>(".repository-pin")?.focus();
  });
  return () => {
    const active = document.activeElement;
    const path = active?.classList.contains("repository-pin")
      ? active.closest<HTMLElement>("[data-repository-path]")?.dataset.repositoryPath
      : undefined;
    pressed.current =
      path === undefined ? null : { path, pinned: client.place(path).pinned };
  };
}

/** Why there is no list, with the one way out of it. */
function EmptyListing({
  empty,
  client,
  onAddFolder,
}: {
  empty: EmptyList;
  client: ClientView;
  onAddFolder: () => void;
}) {
  const placeholder = (
    icon: ReactNode,
    rest: { role?: "alert" | "status"; action?: ReactNode } = {},
  ) => (
    <div className="content">
      <Placeholder
        icon={icon}
        title={empty.title}
        description={empty.message ?? undefined}
        {...rest}
      />
    </div>
  );
  switch (empty.kind) {
    case "failed":
      return placeholder(<TriangleAlert size={26} />, {
        role: "alert",
        // Choosing a folder belongs right here. On Windows the code frequently is not on the
        // system drive at all — and someone who hits this screen on first launch does not need a
        // retry, they need to point at a directory.
        action: (
          <div className="placeholder-actions">
            <button type="button" className="btn" onClick={() => client.send({ kind: "rescan" })}>
              Retry
            </button>
            <button type="button" className="btn btn-primary" onClick={onAddFolder}>
              Add folder…
            </button>
          </div>
        ),
      });
    case "scanning":
      return placeholder(<RotateCw size={26} className="spin" />, { role: "status" });
    case "noRepositories":
      return placeholder(<Inbox size={26} />, {
        action: (
          <button type="button" className="btn" onClick={onAddFolder}>
            Add folder…
          </button>
        ),
      });
    case "emptyWorkspace":
      return placeholder(<LayoutGrid size={26} />, {
        action: (
          <button
            type="button"
            className="btn"
            onClick={() => client.send({ kind: "showWorkspace", id: "" })}
          >
            Show every repository
          </button>
        ),
      });
    case "noMatches":
      return placeholder(<ListFilter size={26} />);
  }
}

/** Density is a class on the list root, so a row's markup is the same in both. */
export function listRootClassName({
  layout,
  density,
}: Pick<ListingView, "layout" | "density">): string {
  // Cards have one presentation; density is a List preference.
  return layout === "list" && density === "compact"
    ? "content content-list content-list-compact"
    : "content content-list";
}

function GroupHeader({
  group,
  client,
  headingId,
}: {
  group: GroupView;
  client: ClientView;
  headingId: string;
}) {
  const { account, signIn } = group;
  return (
    // A group is already a set of repositories with a name, which is most of a workspace —
    // so the shortest way to a first one is from here. The context menu keeps that secondary
    // action out of the compact header; the checkbox remains the header's one visible action.
    <ContextMenu
      className="group-header"
      menu={
        <>
          <MenuItem onClick={() => client.send({ kind: "newWorkspace", group: group.id })}>
            {group.newWorkspaceLabel}
          </MenuItem>
          {signIn?.kind === "signedIn" && (
            <MenuItem onClick={() => client.send({ kind: "signOut", scope: signIn.scope })}>
              {signIn.signOut}
            </MenuItem>
          )}
        </>
      }
    >
      <BatchCheckbox
        className="group-check-frame"
        inputClassName="row-check group-check"
        checked={group.selection === "all"}
        indeterminate={group.selection === "some"}
        // Not disabled while an operation runs, because the rows it summarises are not.
        // A batch freezes its scope by copying the selection at press time, so changing
        // the selection mid-run cannot reach it — the selection is a description of the
        // *next* round, and disabling this removed the only way to plan one while waiting.
        disabled={group.selection === "unavailable"}
        onChange={(on) => client.send({ kind: "selectGroup", id: group.id, on })}
        label={group.selectLabel}
      />
      {group.kind === "pinned" ? (
        <Pin size={11} className="group-dot group-pin" />
      ) : (
        <span className="group-dot" style={{ background: ownerColor(group.palette) }} />
      )}
      <h2 id={headingId} className="group-title" title={group.title} aria-label={group.scope}>
        {group.title}
      </h2>
      <span className="group-count">{group.paths.length}</span>
      {account !== null && signIn?.kind === "signedOut" && (
        <button
          type="button"
          className="group-sign-in"
          onClick={(event) => {
            // The header carries selection and context-menu behaviour of its own.
            event.stopPropagation();
            client.send({ kind: "signIn", account });
          }}
          title={signIn.help}
        >
          {signIn.label}
        </button>
      )}
    </ContextMenu>
  );
}
