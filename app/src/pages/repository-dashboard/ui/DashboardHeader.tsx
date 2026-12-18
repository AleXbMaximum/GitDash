import { useEffect, useRef, useState, type RefObject } from "react";
import { CircleX, Folder, MoreHorizontal, RotateCw, Search, Settings } from "lucide-react";
import type { ClientView } from "@/entities/client/model/ClientView";
import type { DashboardControllers } from "@/pages/repository-dashboard/model/DashboardControllers";
import type { DashboardRequests } from "@/pages/repository-dashboard/model/DashboardRequests";
import { Menu, MenuDivider, MenuItem, MenuSection, SubMenu } from "@/shared/ui/menu/Menu";

export function DashboardHeader({
  controllers,
  requests,
  idle,
  search,
}: {
  controllers: Pick<DashboardControllers, "client">;
  requests: Pick<
    DashboardRequests,
    "addFolder" | "chooseRestoreList" | "exportList" | "publishProject"
  >;
  idle: boolean;
  search: RefObject<HTMLInputElement | null>;
}) {
  const { client } = controllers;
  const { catalog } = client;
  const { scope } = catalog;
  const { targets, filter, workspaceGeneration } = client.listing;
  const { shortcut } = client.window;
  const { settings: checks } = client.remoteChecks;
  const workspace = client.listing.workspaces?.chips.find(({ chosen }) => chosen);
  const publishMenu = client.publishProject.menu;

  return (
    <div className="header">
      <Folder size={14} className="icon-muted" />
      <div className="header-scope">
        <span className="header-title">Repositories {filter.total}</span>
        {/* The complete path stays in the hover. The toolbar itself needs only enough of its
            tail to distinguish the current scope from another scan root. */}
        <span className="root-path" title={scope.help}>
          {scope.title}
        </span>
      </div>

      {catalog.notes ? (
        // Said where the scope is claimed, with the remedy in the same breath. A folder the
        // walk declined to look inside is not a hidden row — nothing else in the window
        // would ever mention it.
        <span className="scan-note" title={catalog.notes}>
          {catalog.notes.split("\n")[0]}
        </span>
      ) : null}

      {/* Gated per item, not per surface: removing a root, reading the Git output and
          opening the run log folder all work while an operation runs, and the first is the
          only undo for a mis-picked scan folder — precisely the mistake whose scan you
          would want to escape. */}
      <Menu
        className="icon-btn"
        title={scope.menuHelp}
        trigger={<MoreHorizontal size={15} />}
      >
        <MenuItem disabled={!idle} onClick={() => void requests.addFolder()}>
          Add folder…
        </MenuItem>
        {scope.folders.length > 0 ? (
          <MenuSection title="Looking in">
            {scope.folders.map(({ path, name, removeHelp }) => (
              /* The last folder can go too — an empty list is a legitimate state, and the
                 placeholder says how to get out of it. */
              <MenuItem
                key={path}
                onClick={() => client.send({ kind: "removeFolder", path })}
                title={removeHelp}
              >
                {name}
                <span className="dim"> — remove</span>
              </MenuItem>
            ))}
          </MenuSection>
        ) : null}
        <MenuDivider />
        {/* The one door onto workspaces that is always here. The bar draws nothing until a
            workspace exists, so without this entry the feature would have no way in on a
            machine that has never made one. */}
        <MenuItem
          disabled={!idle}
          onClick={() => client.send({ kind: "newWorkspace", group: null })}
          title="A named set of repositories to work with"
        >
          New workspace…
        </MenuItem>
        <MenuDivider />
        <MenuItem
          disabled={!idle || catalog.found === 0}
          onClick={() => void requests.exportList(null)}
        >
          Export repository list…
        </MenuItem>
        {/* A second entry rather than making the one above follow the scope. Export writes a
            file that rebuilds a machine, and which repositories land in it is not something
            to infer from whichever chip was lit — both are offered, and each says what it
            will write. */}
        {workspace ? (
          <MenuItem
            // Greyed at zero, and not only for tidiness: an empty scope and no scope at all
            // reach the engine as the same argv, so this is the first of two places that
            // stop "Export Client A (0)" from writing every repository on the machine
            disabled={!idle || targets.workspace.length === 0}
            onClick={() => void requests.exportList(workspaceGeneration)}
            title={scope.exportWorkspaceHelp}
          >
            Export {workspace.name} ({targets.workspace.length})…
          </MenuItem>
        ) : null}
        <MenuItem disabled={!idle} onClick={() => void requests.chooseRestoreList()}>
          Restore from a list…
        </MenuItem>
        {/* Beside restore because they are the same kind of act: both bring a repository
            onto this machine that was not here before, and neither ever overwrites a
            directory that already exists. */}
        <MenuItem disabled={!idle} onClick={() => client.send({ kind: "askClone" })}>
          Clone a repository…
        </MenuItem>
        <MenuItem
          disabled={!idle || !publishMenu.available}
          onClick={() => requests.publishProject()}
          title={publishMenu.help}
        >
          Publish local project…
        </MenuItem>
        <MenuDivider />
        {/* The one place that answers "what did it actually run" without leaving the
            window for a terminal */}
        <MenuItem onClick={() => client.send({ kind: "showGitLog" })}>Show Git output</MenuItem>
        {/* The session log above answers "what is running now"; this one answers "what ran
            while I was not looking" — receipts are swept after a minute, and the durable
            log is the only thing that outlives them. */}
        <MenuItem
          onClick={() => client.send({ kind: "openRunLog" })}
          title={scope.runLogHelp}
        >
          {scope.runLogTitle}
        </MenuItem>
      </Menu>

      {/* Placed right beside the root and given a word. This button and Fetch at the bottom
          are two different things (re-read the disk vs ask the remote), and icons alone
          cannot tell them apart — circular arrows look like circular arrows, and a
          local/network distinction was never something an icon could express. Sitting
          against the path, its scope explains itself: what gets rescanned is **this
          folder**. */}
      <button
        type="button"
        className="btn btn-small"
        disabled={!idle}
        title={scope.rescanHelp}
        onClick={() => client.send({ kind: "rescan" })}
      >
        <RotateCw size={13} className={catalog.scanning ? "spin" : ""} />
        {catalog.scanning ? "Scanning…" : "Rescan"}
      </button>

      <span className="spacer" />

      <SearchBox client={client} input={search} />

      {/* Every standing preference in one place. The two ways GitDash keeps itself current
          sit at the top because they are the ones with a cost worth understanding, and they
          divide by where the window is: local watching serves the list you are looking at
          and stops when you put GitDash away, while the remote check is the half that
          carries on without you. The lit state follows the remote check alone — it is the
          one that does something while you are not watching. */}
      <Menu
        className={`icon-btn${checks.on ? " icon-btn-on" : ""}`}
        title={`${scope.watchHelp}\n${checks.help}`}
        align="end"
        trigger={<Settings size={15} />}
      >
        <SubMenu label={checks.intervalLabel}>
          {checks.intervals.map(({ seconds, title, chosen }) => (
            <MenuItem
              key={seconds}
              checked={chosen}
              onClick={() => client.send({ kind: "setCheckInterval", seconds })}
            >
              {title}
            </MenuItem>
          ))}
        </SubMenu>
        {/* The timing rides in the labels rather than sitting under them as a note: both
            options share it, and it is the part that is genuinely surprising — nothing is
            downloaded while GitDash is away, however short the check interval is. */}
        <SubMenu label={checks.findLabel}>
          {checks.finds.map(({ pull, title, chosen }) => (
            <MenuItem
              key={title}
              checked={chosen}
              onClick={() => client.send({ kind: "setAutoPull", on: pull })}
            >
              {title}
            </MenuItem>
          ))}
        </SubMenu>
        <MenuDivider />
        <MenuItem
          checked={catalog.watching}
          onClick={() => client.send({ kind: "watchLocalChanges", on: !catalog.watching })}
        >
          {scope.watchTitle}
        </MenuItem>
        <MenuItem
          checked={shortcut.on}
          title={shortcut.error ?? undefined}
          onClick={() => client.send({ kind: "setGlobalShortcut", on: !shortcut.on })}
        >
          Summon with {shortcut.keys}
        </MenuItem>
        {/* Registration can fail, commonly because another launcher owns the same chord;
            keep that failure beside the setting whose requested state could not take effect. */}
        {shortcut.error ? <div className="menu-note">{shortcut.error}</div> : null}
        <MenuDivider />
        <SubMenu label={filter.density.title}>
          {filter.density.choices.map(({ id, title, help, chosen }) => (
            <MenuItem
              key={id}
              checked={chosen}
              title={help ?? undefined}
              onClick={() => client.send({ kind: "setDensity", density: id })}
            >
              {title}
            </MenuItem>
          ))}
        </SubMenu>
      </Menu>
    </div>
  );
}

/** The field keeps its own text, so that no keystroke waits for the list it narrows. */
function SearchBox({
  client,
  input,
}: {
  client: ClientView;
  input: RefObject<HTMLInputElement | null>;
}) {
  const { search, filter } = client.listing;
  const [text, setText] = useState(search);
  const unanswered = useRef<string[]>([]);

  useEffect(() => {
    const answered = unanswered.current.indexOf(search);
    unanswered.current.splice(0, answered + 1);
    // Not something typed here, so it replaces what is.
    if (answered < 0) setText(search);
  }, [search]);

  const change = (next: string) => {
    unanswered.current.push(next);
    setText(next);
    client.send({ kind: "setSearch", text: next });
  };

  return (
    <div className="search">
      <Search size={12} className="icon-muted" />
      <input
        ref={input}
        type="text"
        aria-label="Search repositories"
        title={filter.searchHelp}
        placeholder={filter.searchPrompt}
        value={text}
        onChange={(event) => change(event.target.value)}
      />
      {text ? (
        <button
          type="button"
          className="mini"
          aria-label="Clear search"
          title="Clear search"
          onClick={() => change("")}
        >
          <CircleX size={12} />
        </button>
      ) : null}
    </div>
  );
}
