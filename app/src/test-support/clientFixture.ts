// What the Rust client shows, for tests: a quiet, ordinary picture that each test changes where
// it matters. The sentences are placeholders on purpose. Which words a state gets is Rust's
// business and tested there; a component is only asked to put the right one in the right place.

import type {
  Badge,
  BadgeKind,
  BatchButton,
  BranchChoice,
  BranchPicker,
  CatalogView,
  DetailsAct,
  DetailsView,
  Frame,
  FrameTransfer,
  GroupView,
  Intent,
  ListingView,
  OperationsView,
  Place,
  PublishProjectView,
  Receipt,
  RemoteChecksView,
  Row,
  Transfer,
  Verb,
  WindowView,
} from "@/client/generated/host/commands";
import type { ClientView } from "@/entities/client/model/ClientView";
import { paneWords } from "@/test-support/diffWords";
import { editorWords } from "@/test-support/editorWords";

export const IDLE: OperationsView = {
  workflow: null,
  workflowStopping: false,
  transaction: false,
  run: null,
  progress: null,
  error: null,
  free: true,
};

export const catalogView = (overrides: Partial<CatalogView> = {}): CatalogView => ({
  scope: {
    title: "~/code",
    help: "/code",
    folders: [{ path: "/code", name: "~/code", removeHelp: "Stop looking in /code" }],
    rescanHelp: "Rescan help",
    watchTitle: "Watch title",
    watchHelp: "Watch help",
    menuHelp: "Menu help",
    exportWorkspaceHelp: "Export workspace help",
    runLogTitle: "Open the run log folder",
    runLogHelp: "Run log help",
  },
  folders: ["/code"],
  watching: true,
  scanning: false,
  scanned: true,
  found: 1,
  error: null,
  notes: "",
  ...overrides,
});

export const windowView = (overrides: Partial<WindowView> = {}): WindowView => ({
  visible: true,
  shortcut: { on: false, keys: "Ctrl+Alt+G", error: null },
  ...overrides,
});

export const remoteChecksView = (
  overrides: Partial<RemoteChecksView["settings"]> = {},
): RemoteChecksView => ({
  settings: {
    on: false,
    help: "Checks help",
    intervalLabel: "Check remotes — Off",
    intervals: [
      { seconds: 0, title: "Off", chosen: true },
      { seconds: 900, title: "Every 15 minutes", chosen: false },
    ],
    pulls: false,
    findLabel: "When there's something new — fetch",
    finds: [
      { pull: false, title: "Fetch it", chosen: true },
      { pull: true, title: "Fetch and pull it", chosen: false },
    ],
    ...overrides,
  },
  badge: 0,
});

export const verb = (help: string, overrides: Partial<Verb> = {}): Verb => ({
  help,
  available: true,
  quiet: false,
  count: 0,
  ...overrides,
});

export const transfer = (overrides: Partial<Transfer> = {}): Transfer => ({
  sync: verb("Sync help"),
  push: verb("Push help"),
  pull: verb("Pull help"),
  ...overrides,
});

export const badge = (kind: BadgeKind, text: string, overrides: Partial<Badge> = {}): Badge => ({
  kind,
  text,
  shortText: null,
  help: `${text} help`,
  card: null,
  ...overrides,
});

export const branchChoice = (
  branch: string,
  overrides: Partial<BranchChoice> = {},
): BranchChoice => ({ branch, title: branch, current: false, busy: null, ...overrides });

export const branchPicker = (overrides: Partial<BranchPicker> = {}): BranchPicker => ({
  label: "main",
  help: "Branch help",
  local: { top: [branchChoice("main", { current: true })], groups: [] },
  remote: { top: [], groups: [] },
  remoteTitle: "Remote title",
  canCreate: true,
  createHelp: "Create help",
  ...overrides,
});

/** A repository that takes part in updates, or one that is skipped with `canUpdate: false`. */
export function row(overrides: Partial<Row> = {}): Row {
  const { rel = "x", canUpdate = true } = overrides;
  return {
    transferGeneration: 1,
    path: `/code/${rel}`,
    rel,
    title: rel,
    canUpdate,
    skip: "",
    account: null,
    branch: branchPicker(),
    badges: [],
    lastCommit: { unix: 0, text: "3d ago", help: "Commit help", stale: false },
    remoteAge: null,
    changes: null,
    actions: {
      exit: null,
      transfer: canUpdate ? transfer() : null,
      detailsHelp: "Details help",
      fetchAllRemotesHelp: "Fetch all remotes help",
    },
    pullWith: { available: canUpdate, mergeHelp: "Merge help", rebaseHelp: "Rebase help" },
    pushAccess: { title: "Push access", unavailable: null, choices: [] },
    webAddress: null,
    webAddressHelp: "Can't work out a web URL for this remote",
    remote: `github.com/owner/${rel}`,
    signIn: null,
    signedOut: null,
    ...overrides,
  };
}

export const receipt = (overrides: Partial<Receipt> = {}): Receipt => ({
  path: "/code/x",
  rel: "x",
  status: "pushed",
  tone: "ok",
  message: "main: pushed 1 commit to origin",
  count: 1,
  headOid: "1111111111111111111111111111111111111111",
  gitSays: null,
  reason: null,
  advice: null,
  act: null,
  help: "Receipt help",
  ...overrides,
});

export const publishProjectView = (
  overrides: Partial<PublishProjectView> = {},
): PublishProjectView => ({
  menu: { available: false, help: "Publish help" },
  title: "Publish local project",
  busy: false,
  remoteName: "origin",
  target: null,
  chooser: null,
  configure: null,
  progress: null,
  hosted: null,
  issue: null,
  error: null,
  warning: null,
  success: null,
  dismiss: "Close",
  actions: [],
  ...overrides,
});

export const place = (path: string, overrides: Partial<Place> = {}): Place => ({
  path,
  selected: false,
  pinned: false,
  pinHelp: "Pin help",
  outsideStatusHelp: null,
  hidden: false,
  child: false,
  leads: false,
  showsAccount: true,
  workspaces: [],
  covered: [],
  ...overrides,
});

export const group = (
  title: string,
  paths: string[],
  overrides: Partial<GroupView> = {},
): GroupView => ({
  id: `folder:${title}`,
  kind: "folder",
  title,
  account: null,
  signIn: null,
  palette: 0,
  scope: title,
  selection: "none",
  selectLabel: `Select every repository in ${title}`,
  newWorkspaceLabel: "New workspace from this group…",
  paths,
  ...overrides,
});

export const batchButton = (label: string, overrides: Partial<BatchButton> = {}): BatchButton => ({
  label,
  help: `${label} help`,
  available: true,
  ...overrides,
});

export const listingView = (overrides: Partial<ListingView> = {}): ListingView => ({
  groups: [],
  empty: null,
  filter: {
    searchHelp: "Search help",
    searchPrompt: "Search path / remote / branch",
    views: [
      { id: "owner", title: "Account", chosen: true },
      { id: "path", title: "Folder", chosen: false },
    ],
    sortTitle: "Name",
    sorts: [
      { id: "name", title: "Name", chosen: true },
      { id: "recent", title: "Recent", chosen: false },
    ],
    layouts: [
      { id: "list", title: "List", chosen: true },
      { id: "cards", title: "Cards", chosen: false },
    ],
    hidden: null,
    total: 1,
    filtered: false,
    keepPinned: true,
    pinnedCount: 0,
    pinnedHelp: "Keep pinned visible",
    statuses: [
      { id: "behind", title: "↓ Pull", help: "Pull help", count: 0, chosen: false },
      { id: "ahead", title: "↑ Push", help: "Push help", count: 0, chosen: false },
      { id: "dirty", title: "Edits", help: "Edits help", count: 1, chosen: false },
      { id: "problem", title: "Issues", help: "Issues help", count: 0, chosen: false },
    ],
    moreStatuses: [
      { id: "otherBranches", title: "Other branches", help: "Branches help", count: 1, chosen: false },
      { id: "stash", title: "Stashes", help: "Stash help", count: 0, chosen: false },
      { id: "diverged", title: "Diverged", help: "Diverged help", count: 0, chosen: false },
    ],
    density: {
      title: "List rows",
      choices: [
        { id: "standard", title: "Two lines", help: null, chosen: true },
        { id: "compact", title: "One line", help: null, chosen: false },
      ],
    },
  },
  layout: "list",
  density: "standard",
  search: "",
  batch: {
    selection: "1 selected",
    selectAllHelp: "Select all help",
    selectNoneHelp: "Select none help",
    autoStash: false,
    autoStashHelp: "Auto stash help",
    fetch: batchButton("Fetch (1)"),
    push: batchButton("Push (1)"),
    sync: batchButton("Sync (1)"),
    pull: batchButton("Pull (1)"),
  },
  batchGeneration: 1,
  workspaceGeneration: 1,
  batchCommands: [],
  targets: { selected: [], pushable: [], allVisible: [], allPushable: [], workspace: [] },
  workspaces: null,
  activeWorkspace: "",
  ...overrides,
});

export const frameTransfer = (overrides: Partial<FrameTransfer> = {}): Frame["actions"] => ({
  kind: "transfer",
  pullHelp: "Pull help",
  syncHelp: "Sync help",
  pushHelp: "Push help",
  canPush: false,
  toPush: 0,
  ...overrides,
});

export const frame = (overrides: Partial<Frame> = {}): Frame => ({
  title: "x",
  accessibleName: "x — repository details",
  ahead: null,
  behind: null,
  readOnly: null,
  remote: "github.com/owner/x · checked now",
  remoteHelp: "Remote help",
  sources: [
    { id: "changes", title: "Changes", shortcut: "Ctrl+Alt+1" },
    { id: "stash", title: "Stash", shortcut: "Ctrl+Alt+2" },
    { id: "worktrees", title: "Work trees", shortcut: "Ctrl+Alt+3" },
  ],
  tabs: [
    { id: "content", title: "Content", shortcut: "Ctrl+1" },
    { id: "graph", title: "Graph", shortcut: "Ctrl+2" },
  ],
  dockTabs: [
    { id: "agent", title: "Agent", help: "Agent help" },
    { id: "term", title: "Terminal", help: "Terminal help" },
  ],
  stashPickTitle: "Pick a stash entry",
  stashPickHint: "What it holds appears here.",
  actions: frameTransfer(),
  ...overrides,
});

export const detailsView = (path: string, overrides: Partial<DetailsView> = {}): DetailsView => ({
  transferGeneration: 1,
  number: 1,
  path,
  frame: frame(),
  previous: { path: null, help: "First in the list" },
  next: { path: null, help: "Last in the list" },
  source: "changes",
  tab: "content",
  stash: null,
  receipt: null,
  loading: false,
  error: null,
  diffs: {
    words: paneWords,
    churn: "",
    loading: false,
    error: null,
    target: null,
    focusStamp: 0,
  },
  graph: { growing: false, complete: true },
  nothingLeft: null,
  outsideChanges: 0,
  dock: { open: false, tab: "agent", height: 240 },
  ...overrides,
});

type Writable<T> = { -readonly [Key in keyof T]: T[Key] };

/** Each test may replace what it shows, as a patch would. */
export interface DrawnClient extends Writable<ClientView> {
  /** What was asked for, in order. */
  readonly sent: Intent[];
  /** What was done to the open repository, through `inDetails`. */
  readonly acts: DetailsAct[];
}

type Drawn = Partial<Omit<ClientView, "row" | "place" | "send">> & {
  rows?: readonly Row[];
  places?: Record<string, Partial<Place>>;
};

/** A client that shows this and only writes down what it is asked for. */
export function drawnClient({ rows = [row()], places, ...views }: Drawn = {}) {
  const sent: Intent[] = [];
  const acts: DetailsAct[] = [];
  const client: DrawnClient = {
    catalog: catalogView({ found: rows.length }),
    listing: listingView({
      groups: [
        group(
          "code",
          rows.map(({ path }) => path),
        ),
      ],
    }),
    operations: IDLE,
    window: windowView(),
    workingTree: {
      signoff: false,
      committed: 0,
      busy: false,
      recoveries: { phase: "idle", error: null, recoveries: [] },
    },
    fileEditor: {
      shown: false,
      document: null,
      loading: false,
      saving: false,
      error: null,
      warning: null,
      dirty: false,
      saveBlocked: null,
      words: editorWords({ status: "Working copy saved" }),
    },
    fileText: { revision: 0, text: null },
    remoteChecks: remoteChecksView(),
    dialog: null,
    signIn: null,
    publishProject: publishProjectView(),
    details: null,
    openDiffs: null,
    openChanges: null,
    engineLog: [],
    gitTracing: false,
    stashes: null,
    commitGraph: null,
    history: null,
    worktrees: null,
    agent: { pane: null, config: null, chatWith: [] },
    transcript: [],
    terminal: null,
    agentMark: () => undefined,
    row: (path) => rows.find((shown) => shown.path === path) ?? row({ path, rel: path }),
    place: (path) => place(path, places?.[path]),
    diffPreview: () => undefined,
    sent,
    acts,
    send: (intent) => void sent.push(intent),
    inDetails: (act) => void acts.push(act),
    ...views,
  };
  return client;
}
