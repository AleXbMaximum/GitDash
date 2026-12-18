import type {
  AgentMark,
  AgentView,
  CatalogView,
  Change,
  DetailsAct,
  DetailsView,
  DialogView,
  EngineLogEntry,
  Intent,
  ListingView,
  OperationsView,
  Patch,
  Place,
  PlatformEffect,
  PublishProjectView,
  RemoteChecksView,
  Row,
  Settled,
  Shown,
  SignInView,
  TerminalView,
  TranscriptChange,
  StashesView,
  HistoryView,
  WorktreesView,
  WindowView,
  WorkingTreeView,
  FileEditorView,
  FileText,
  ChangeList,
  DiffPreviewView,
  FileDiffEntry,
  Receipt,
} from "@/client/generated/host/commands";
import type { ClientView, CommitGraph } from "@/entities/client/model/ClientView";
import * as doors from "@/client/doors";

export interface MirrorRuntime {
  /** A patch is in place, all of it. */
  patched(changes: readonly Change[]): void;
  effect(effect: PlatformEffect): void;
}

/**
 * This page's read-only copy of what the Rust client knows, kept by its patches.
 *
 * Nothing here may decide whether an operation is safe: the copy is always a moment old. Rust
 * decides when the request arrives, and this copy only says what to show meanwhile.
 */
export class ClientMirror implements ClientView {
  // The first patch holds every one of these, and nothing is drawn before it.
  catalog!: CatalogView;
  listing!: ListingView;
  operations!: OperationsView;
  window!: WindowView;
  workingTree!: WorkingTreeView;
  fileEditor!: FileEditorView;
  fileText!: FileText;
  remoteChecks!: RemoteChecksView;
  dialog: DialogView | null = null;
  signIn: SignInView | null = null;
  publishProject!: PublishProjectView;
  details: DetailsView | null = null;
  openDiffs: FileDiffEntry[] | null = null;
  openChanges: ChangeList | null = null;
  engineLog: readonly EngineLogEntry[] = [];
  gitTracing = false;
  stashes: StashesView | null = null;
  commitGraph: CommitGraph | null = null;
  history: HistoryView | null = null;
  worktrees: WorktreesView | null = null;
  agent!: AgentView;
  transcript: readonly Shown[] = [];
  terminal: TerminalView | null = null;

  private readonly rows = new Map<string, Row>();
  private readonly places = new Map<string, Place>();
  private readonly results = new Map<string, Receipt>();
  private readonly marks = new Map<string, AgentMark>();
  private readonly previews = new Map<string, DiffPreviewView>();
  private revision = 0;
  private complete = false;
  private waiting: { revision: number; resolve: () => void }[] = [];

  constructor(private readonly runtime: MirrorRuntime) {}

  async attach(): Promise<void> {
    await this.settled(
      await doors.attach(
        (patch) => this.apply(patch),
        (effect) => this.runtime.effect(effect),
      ),
    );
  }

  /** Whether there is anything to draw yet. */
  get isComplete(): boolean {
    return this.complete;
  }

  send(intent: Intent): void {
    void doors.send(intent);
  }

  inDetails(act: DetailsAct): void {
    const opening = this.details?.number;
    if (opening !== undefined) this.send({ kind: "inDetails", opening, act });
  }

  row(path: string): Row {
    return listed(this.rows, path);
  }

  place(path: string): Place {
    return listed(this.places, path);
  }

  agentMark(path: string): AgentMark | undefined {
    return this.marks.get(path);
  }

  diffPreview(path: string): DiffPreviewView | undefined {
    return this.previews.get(path);
  }

  resultFor(path: string): Receipt | undefined {
    return this.results.get(path);
  }

  /** The answer, once this copy shows everything that happened while producing it. */
  async settled<T>(answer: Settled<T>): Promise<T> {
    if (answer.revision > this.revision) {
      await new Promise<void>((resolve) => {
        this.waiting.push({ revision: answer.revision, resolve });
      });
    }
    return answer.value;
  }

  private apply(patch: Patch): void {
    // Changes to a copy this page never received.
    if (!patch.complete && !this.complete) return;
    if (patch.complete) {
      this.complete = true;
      // Only what there is arrives, so what is gone has to go here.
      for (const kept of [this.rows, this.places, this.results, this.marks, this.previews]) {
        kept.clear();
      }
    }
    for (const change of patch.changes) this.applyChange(change);
    this.revision = patch.revision;
    this.runtime.patched(patch.changes);

    const reached = this.waiting.filter((waiter) => waiter.revision <= patch.revision);
    this.waiting = this.waiting.filter((waiter) => waiter.revision > patch.revision);
    for (const waiter of reached) waiter.resolve();
  }

  private applyChange(change: Change): void {
    switch (change.kind) {
      case "catalog":
        this.catalog = change.view;
        return;
      case "repositories":
        for (const path of change.removed) this.rows.delete(path);
        for (const row of change.changed) this.rows.set(row.path, row);
        return;
      case "places":
        for (const path of change.removed) this.places.delete(path);
        for (const place of change.changed) this.places.set(place.path, place);
        return;
      case "listing":
        this.listing = change.view;
        return;
      case "details":
        this.details = change.view;
        return;
      case "openDiffs":
        this.openDiffs = change.files;
        return;
      case "diffPreviews":
        for (const path of change.removed) this.previews.delete(path);
        for (const preview of change.changed) this.previews.set(preview.path, preview);
        return;
      case "openChanges":
        this.openChanges = change.list;
        return;
      case "dialog":
        this.dialog = change.view;
        return;
      case "signIn":
        this.signIn = change.view;
        return;
      case "publishProject":
        this.publishProject = change.view;
        return;
      case "window":
        this.window = change.view;
        return;
      case "workingTree":
        this.workingTree = change.view;
        return;
      case "fileEditor":
        this.fileEditor = change.view;
        return;
      case "fileText":
        this.fileText = change.text;
        return;
      case "operations":
        this.operations = change.view;
        return;
      case "remoteChecks":
        this.remoteChecks = change.view;
        return;
      case "receipts":
        for (const path of change.removed) this.results.delete(path);
        for (const receipt of change.changed) this.results.set(receipt.path, receipt);
        return;
      case "graph": {
        const page = change.page;
        // Rows before `keep` are the ones already here; keeping their objects keeps them memoised.
        this.commitGraph =
          page === null
            ? null
            : {
                opening: page.opening,
                rows: [...(this.commitGraph?.rows ?? []).slice(0, page.keep), ...page.rows],
                lanes: page.lanes,
                pinned: page.pinned,
                words: page.words,
              };
        return;
      }
      case "history":
        this.history = change.view;
        return;
      case "stashes":
        this.stashes = change.view;
        return;
      case "worktrees":
        this.worktrees = change.view;
        return;
      case "gitTracing":
        this.gitTracing = change.on;
        return;
      case "engineLog": {
        const kept = change.restarted ? [] : this.engineLog;
        this.engineLog = [...kept, ...change.added].slice(-change.limit);
        return;
      }
      case "agent":
        this.agent = change.view;
        return;
      case "agentMarks":
        for (const path of change.removed) this.marks.delete(path);
        for (const mark of change.changed) this.marks.set(mark.path, mark);
        return;
      case "transcript":
        this.transcript = grown(this.transcript, change.change);
        return;
      case "terminal":
        this.terminal = change.view;
        return;
    }
  }
}

/** A transcript after one change. Only what was added crosses, however long the answer grows. */
export function grown(blocks: readonly Shown[], change: TranscriptChange): Shown[] {
  if (change.kind === "whole") return change.blocks;
  const kept = blocks.slice(change.skip, change.skip + change.keep);
  if (change.extend !== "") {
    const last = kept.at(-1);
    if (last?.kind !== "agent" && last?.kind !== "thinking") {
      throw new Error("A transcript change extends a block that has no text");
    }
    kept[kept.length - 1] = { ...last, text: last.text + change.extend };
  }
  return [...kept, ...change.added];
}

/** The list names only repositories the same patch, or one before it, has brought. */
function listed<T>(kept: ReadonlyMap<string, T>, path: string): T {
  const found = kept.get(path);
  if (found === undefined) throw new Error(`The list names ${path}, which never arrived`);
  return found;
}
