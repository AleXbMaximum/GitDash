import type {
  AgentMark,
  AgentView,
  CatalogView,
  DetailsAct,
  DetailsView,
  DialogView,
  EngineLogEntry,
  Intent,
  StashesView,
  DrawnRow,
  GraphWords,
  HistoryView,
  WorktreesView,
  ListingView,
  OperationsView,
  Place,
  PublishProjectView,
  RemoteChecksView,
  Row,
  Shown,
  SignInView,
  TerminalView,
  WindowView,
  WorkingTreeView,
  FileEditorView,
  FileText,
  ChangeList,
  DiffPreviewView,
  FileDiffEntry,
} from "@/client/generated/host/commands";

/**
 * What the Rust client shows, and the one way to ask it for something.
 *
 * Everything here is already decided and worded. A component draws it and sends what the user
 * did; what comes of that arrives as a new picture.
 */
export interface ClientView {
  readonly catalog: CatalogView;
  readonly listing: ListingView;
  readonly operations: OperationsView;
  readonly window: WindowView;
  readonly remoteChecks: RemoteChecksView;
  readonly dialog: DialogView | null;
  /** Staging, committing and discarding in the repository open in Details. */
  readonly workingTree: WorkingTreeView;
  /** The working-copy file open for editing in Details. */
  readonly fileEditor: FileEditorView;
  /** Its text, as the client last replaced it. Edits typed since are the page's draft. */
  readonly fileText: FileText;
  /** Drawn above the dialog. */
  readonly signIn: SignInView | null;
  readonly publishProject: PublishProjectView;

  /** The repository that is open in Details, and the larger pieces that go with it. */
  readonly details: DetailsView | null;
  /** Nothing has been read yet, or reading failed, which `details.diffs.error` then explains. */
  readonly openDiffs: FileDiffEntry[] | null;
  /** Its changed files as the change list draws them. Nothing until it has been read. */
  readonly openChanges: ChangeList | null;

  readonly agent: AgentView;
  /** The conversation of the repository open in Details. */
  readonly transcript: readonly Shown[];
  /** The terminal of the repository open in Details. */
  readonly terminal: TerminalView | null;

  /** The recent engine calls, oldest first, and whether the Git commands behind them are traced. */
  readonly engineLog: readonly EngineLogEntry[];
  readonly gitTracing: boolean;

  /** The stash of the opening of Details it names, once that opening asked for it. */
  readonly stashes: StashesView | null;

  /** The drawn commit graph of the opening it names, every row sent so far. */
  readonly commitGraph: CommitGraph | null;

  /** The commit expanded in that graph. */
  readonly history: HistoryView | null;

  /** The work trees of the opening of Details it names, once that opening asked for them. */
  readonly worktrees: WorktreesView | null;

  /** What the row of a listed repository says. */
  row(path: string): Row;
  /** Where a listed repository stands in the list. */
  place(path: string): Place;
  /** What an agent busy in the repository, or failed there, shows on its row. */
  agentMark(path: string): AgentMark | undefined;
  /** A row's bounded diff, once `loadDiffPreview` has asked for it. */
  diffPreview(path: string): DiffPreviewView | undefined;

  send(intent: Intent): void;
  /** Act on the repository open in Details, as it is drawn now. */
  inDetails(act: DetailsAct): void;
}

/** A graph page with the rows of the pages before it. */
export interface CommitGraph {
  readonly opening: number;
  readonly rows: readonly DrawnRow[];
  readonly lanes: number;
  readonly pinned: DrawnRow | null;
  readonly words: GraphWords;
}
