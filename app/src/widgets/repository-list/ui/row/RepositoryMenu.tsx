import { revealLabel } from "@/shared/lib/keyboard";
import { MenuDivider, MenuItem, SubMenu } from "@/shared/ui/menu/Menu";
import {
  isIdle,
  type RepositoryItemProps,
} from "@/widgets/repository-list/model/RepositoryListControllers";

/** The context menu, shared by every presentation of a repository in the list. */
export function RepositoryMenu({ item: { row, place }, controllers }: RepositoryItemProps) {
  const { client, operations, desktop, effects } = controllers;
  const idle = isIdle(controllers);
  const { path, pullWith, pushAccess, webAddress } = row;
  const workspaces = client.listing.workspaces?.chips ?? [];
  const interactiveAgents = client.agent.chatWith;
  return (
    <>
      {row.canUpdate ? (
        <>
          <MenuItem onClick={() => client.send({ kind: "openDetails", path })}>
            Show details
          </MenuItem>
          <MenuDivider />
          {/* The ordinary Pull path is fast-forward only, like every batch, and known divergence
              replaces it with Resolve. This menu exposes the local-only version of that choice:
              exactly one repository and one confirmed press, the same boundary as the graph's
              history actions. */}
          <SubMenu label="Pull with">
            <MenuItem
              disabled={!pullWith.available || !idle}
              title={pullWith.mergeHelp}
              onClick={() => client.send({ kind: "pullWith", path, method: "merge" })}
            >
              Merge…
            </MenuItem>
            <MenuItem
              disabled={!pullWith.available || !idle}
              title={pullWith.rebaseHelp}
              onClick={() => client.send({ kind: "pullWith", path, method: "rebase" })}
            >
              Rebase…
            </MenuItem>
          </SubMenu>
          <MenuDivider />
        </>
      ) : null}
      {/* The toolbar's Fetch reaches each selected row's own upstream. This is the other
          question — "bring in everything this repository can see" — and it stays a
          single-repository press because that is what makes it worth having: a fork with
          an upstream remote is where it earns its place. */}
      <MenuItem
        disabled={!idle}
        title={row.actions.fetchAllRemotesHelp}
        onClick={() => client.send({ kind: "fetchAllRemotes", path })}
      >
        Fetch all remotes
      </MenuItem>
      <MenuDivider />
      <MenuItem onClick={() => client.send({ kind: "pin", path, on: !place.pinned })}>
        {place.pinned ? "Unpin" : "Pin to the top"}
      </MenuItem>
      <MenuItem onClick={() => client.send({ kind: "hide", path, on: !place.hidden })}>
        {place.hidden ? "Unhide" : "Hide from the list"}
      </MenuItem>
      {/* Only once there is somewhere to put it. An empty submenu reading "no workspaces"
          would be a permanent reminder of a feature this machine has not asked for. */}
      {workspaces.length > 0 ? (
        <SubMenu label="Workspaces">
          {workspaces.map(({ id, name, coveredHelp }) => {
            const member = place.workspaces.includes(id);
            // A rule already covers it, so there is nothing here to switch off — the tick says
            // so and the tooltip says why, which is more honest than a control that would appear
            // to work and then not.
            const covered = place.covered.includes(id);
            return (
              <MenuItem
                key={id}
                keepOpen
                checked={member}
                disabled={covered}
                title={covered ? coveredHelp : undefined}
                onClick={() => client.send({ kind: "setWorkspaceMember", id, path, on: !member })}
              >
                {name}
              </MenuItem>
            );
          })}
        </SubMenu>
      ) : null}
      {/* Three states rather than a tick, because "nobody has said" and "known to be
          writable" are genuinely different: only the first is re-checked on a fetch. */}
      {pushAccess.unavailable === null ? (
        <SubMenu label={pushAccess.title}>
          {pushAccess.choices.map(({ access, title, help, chosen }) => (
            <MenuItem
              key={access}
              checked={chosen}
              disabled={operations.operationBusy}
              title={help}
              onClick={() => client.send({ kind: "setPushAccess", path, access })}
            >
              {title}
            </MenuItem>
          ))}
        </SubMenu>
      ) : (
        <MenuItem disabled title={pushAccess.unavailable}>
          {pushAccess.title}
        </MenuItem>
      )}
      <MenuDivider />
      {interactiveAgents.length > 0 ? (
        <SubMenu label="Chat with">
          {interactiveAgents.map(({ provider, label, title }) => (
            <MenuItem
              key={provider}
              title={title}
              onClick={() => client.send({ kind: "chatWith", path, provider })}
            >
              {label}
            </MenuItem>
          ))}
        </SubMenu>
      ) : null}
      <MenuItem disabled={!desktop.hasEditor} onClick={() => void effects.openInEditor(path)}>
        Open in VS Code
      </MenuItem>
      <MenuItem disabled={!desktop.hasTerminal} onClick={() => void effects.openInTerminal(path)}>
        Open in Terminal
      </MenuItem>
      <MenuItem onClick={() => void effects.revealInFiles(path)}>{revealLabel()}</MenuItem>
      <MenuDivider />
      <MenuItem
        disabled={webAddress === null}
        onClick={() => {
          if (webAddress !== null) void effects.openWebAddress(webAddress);
        }}
      >
        Open remote in browser
      </MenuItem>
      <MenuItem onClick={() => void effects.copyToClipboard(path)}>Copy path</MenuItem>
      <MenuItem
        disabled={row.remote === ""}
        onClick={() => void effects.copyToClipboard(row.remote)}
      >
        Copy remote URL
      </MenuItem>
    </>
  );
}
