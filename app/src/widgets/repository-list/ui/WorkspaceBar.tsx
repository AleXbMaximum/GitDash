// The scope bar: which repositories this window is about.
//
// It sits between the toolbar and the filters because that is the order the questions come in
// — which folders am I looking in (the toolbar), which of their repositories am I working
// with (here), and then how do I narrow and sort what is left (the filters). Everything below
// it narrows with it.
//
// It draws nothing at all until a workspace exists. A bar carrying one permanent "All" chip
// is a control offering no choice, and it would cost a row of the window on every machine
// whose owner never wanted the feature.

import { MoreHorizontal, Plus } from "lucide-react";
import type { WorkspaceBar as WorkspaceBarView } from "@/client/generated/host/commands";
import type { ClientView } from "@/entities/client/model/ClientView";
import { ContextMenu, Menu } from "@/shared/ui/menu/Menu";
import { WorkspaceMenu } from "@/widgets/repository-list/ui/WorkspaceMenu";

export function WorkspaceBar({ client }: { client: ClientView }) {
  const { workspaces: bar, activeWorkspace } = client.listing;
  if (!bar) return null;
  const everything = activeWorkspace === "";

  return (
    <div className="workspacebar">
      <button
        type="button"
        className={`chip-filter${everything ? " on" : ""}`}
        title={bar.allHelp}
        onClick={() => client.send({ kind: "showWorkspace", id: "" })}
      >
        <span className="chip-filter-label">All</span>
        <span className="chip-count">{bar.allCount}</span>
      </button>

      {bar.chips.map((chip) => (
        <WorkspaceChip key={chip.id} chip={chip} bar={bar} client={client} />
      ))}

      <button
        type="button"
        className="icon-btn"
        title="Make another workspace"
        onClick={() => client.send({ kind: "newWorkspace", group: null })}
      >
        <Plus size={14} />
      </button>

      <span className="spacer" />
    </div>
  );
}

/// One chip. Clicking it switches; its menu is on the ⋯ button and on right-click.
///
/// The ⋯ only appears on the workspace being shown. The controls for a workspace belong on
/// the one you are looking at, and a row of chips each wearing its own menu button would be
/// mostly buttons — while right-click still reaches every one of them, which is the same
/// bargain the repository rows already strike.
function WorkspaceChip({
  chip,
  bar,
  client,
}: {
  chip: WorkspaceBarView["chips"][number];
  bar: WorkspaceBarView;
  client: ClientView;
}) {
  const menu = <WorkspaceMenu chip={chip} bar={bar} client={client} />;
  return (
    <ContextMenu
      className={`chip-workspace${chip.chosen ? " on" : ""}${chip.dim ? " dim" : ""}`}
      menu={menu}
    >
      <button
        type="button"
        className="chip-workspace-name"
        title={chip.help}
        onClick={() => client.send({ kind: "showWorkspace", id: chip.id })}
      >
        {/* The name needs its own element to be ellipsised in — see .chip-workspace-label */}
        <span className="chip-workspace-label">{chip.name}</span>
        <span className="chip-count">{chip.count}</span>
      </button>
      {chip.chosen ? (
        <Menu
          className="chip-workspace-menu"
          title={chip.menuHelp}
          trigger={<MoreHorizontal size={13} />}
        >
          {menu}
        </Menu>
      ) : null}
    </ContextMenu>
  );
}
