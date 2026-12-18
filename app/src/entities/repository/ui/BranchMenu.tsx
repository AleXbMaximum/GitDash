import type { BranchChoice, BranchChoices, BranchPicker } from "@/client/generated/host/commands";
import { Menu, MenuDivider, MenuItem, MenuSection, SubMenu } from "@/shared/ui/menu/Menu";

const isEmpty = ({ top, groups }: BranchChoices) => top.length === 0 && groups.length === 0;

/// It lives in entities rather than beside the repository row because two widgets render
/// it — the row and the detail sheet's header — and sibling widgets may not import one
/// another. One component, so the pill means the same thing wherever it appears.
///
/// The branch label doubles as the way to switch branches — when you want a different
/// branch, the most natural place to reach for is the name of the current one, not some
/// button hunted down elsewhere.
///
/// Creating one belongs here for the same reason, and because it *is* switching: the menu
/// is every local act that changes which branch this checkout is on. It used to live only
/// behind a right-click on a commit in the graph, so the most common branch operation in
/// git was five surfaces deep behind the app's one unhinted gesture — and the chip went
/// inert on a single-branch repository, which is exactly the repository most likely to
/// want a second one.
export function BranchMenu({
  picker,
  idle,
  checkout,
  createBranch,
}: {
  picker: BranchPicker;
  idle: boolean;
  checkout: (branch: string) => void;
  createBranch: () => void;
}) {
  const entry = ({ branch, title, current, busy }: BranchChoice) => (
    <MenuItem
      key={branch}
      checked={current}
      // The current branch is ticked, and clicking it switches nothing (the engine answers
      // with Already on)
      disabled={current || busy !== null || !idle}
      title={busy ?? undefined}
      onClick={() => checkout(branch)}
    >
      {title}
    </MenuItem>
  );
  const entries = ({ top, groups }: BranchChoices) => (
    <>
      {top.map(entry)}
      {groups.map(({ name, branches }) => (
        <SubMenu key={name} label={name}>
          {branches.map(entry)}
        </SubMenu>
      ))}
    </>
  );

  return (
    <Menu
      className="chip chip-button"
      title={picker.help}
      trigger={
        <>
          {picker.label} <span className="chip-caret">▾</span>
        </>
      }
    >
      {entries(picker.local)}
      {!isEmpty(picker.remote) ? (
        <>
          <MenuDivider />
          <MenuSection title={picker.remoteTitle}>{entries(picker.remote)}</MenuSection>
        </>
      ) : null}
      <MenuDivider />
      <MenuItem
        disabled={!idle || !picker.canCreate}
        title={picker.createHelp}
        onClick={createBranch}
      >
        New branch…
      </MenuItem>
    </Menu>
  );
}
