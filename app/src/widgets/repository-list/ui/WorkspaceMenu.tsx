import type { WorkspaceBar, WorkspaceChip } from "@/client/generated/host/commands";
import type { ClientView } from "@/entities/client/model/ClientView";
import { MenuDivider, MenuItem, MenuSection, SubMenu } from "@/shared/ui/menu/Menu";

/// The workspace menu shared by the ⋯ button and the right-click.
///
/// The two rule lists are ticks rather than a text field, so what they offer is guaranteed to
/// be spelled the way the repositories are — an account typed by hand that matched nothing
/// would leave the workspace empty with no way to see why. They keep the menu open, because
/// three accounts is one description, not three decisions.
export function WorkspaceMenu({
  chip,
  bar,
  client,
}: {
  chip: WorkspaceChip;
  bar: WorkspaceBar;
  client: ClientView;
}) {
  const { id } = chip;
  return (
    <>
      <MenuItem onClick={() => client.send({ kind: "renameWorkspace", id })}>Rename…</MenuItem>
      <MenuDivider />
      <MenuSection title={bar.rulesTitle}>
        <SubMenu label="These accounts">
          {chip.accounts.map(({ name, chosen }) => (
            <MenuItem
              key={name}
              keepOpen
              checked={chosen}
              onClick={() => client.send({ kind: "toggleWorkspaceOwner", id, owner: name })}
            >
              {name}
            </MenuItem>
          ))}
        </SubMenu>
        <SubMenu label="These folders">
          {chip.folders.length === 0 ? (
            /* Not a disabled item: it is an explanation, and nothing here can be pressed.
               The same class the hotkey error in the settings menu uses. */
            <div className="menu-note">{bar.noFolders}</div>
          ) : (
            chip.folders.map(({ name, chosen }) => (
              <MenuItem
                key={name}
                keepOpen
                checked={chosen}
                onClick={() => client.send({ kind: "toggleWorkspaceFolder", id, folder: name })}
              >
                {name}
              </MenuItem>
            ))
          )}
        </SubMenu>
        <MenuItem
          title={bar.containsHelp}
          onClick={() => client.send({ kind: "setWorkspaceContains", id })}
        >
          {chip.containsLabel}
        </MenuItem>
        {/* The way back out. The dialog that sets the text cannot report an empty field —
            its button greys out on one — so without this a mistyped rule could be set and
            never removed, leaving the workspace permanently empty. */}
        {chip.hasContains ? (
          <MenuItem onClick={() => client.send({ kind: "forgetWorkspaceContains", id })}>
            Match any name
          </MenuItem>
        ) : null}
      </MenuSection>
      <MenuDivider />
      <MenuItem
        disabled={chip.toAdd === 0}
        title={bar.addHelp}
        onClick={() => client.send({ kind: "addSelectedToWorkspace", id })}
      >
        {chip.addLabel}
      </MenuItem>
      <MenuDivider />
      <MenuItem danger onClick={() => client.send({ kind: "deleteWorkspace", id })}>
        Delete workspace…
      </MenuItem>
    </>
  );
}
