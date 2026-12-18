import GitDashBinding
import Observation

/// The app's read-only copy of what the client knows. Only patches change it, and nothing decides
/// from it whether something is safe to do: the client decides that when an intent arrives.
@MainActor
@Observable
public final class ClientCache {
    public private(set) var revision: UInt64 = 0
    public private(set) var catalog: CatalogView?
    public private(set) var listing: ListingView?
    public private(set) var operations: OperationsView?
    public private(set) var window: WindowView?
    public private(set) var dialog: DialogView?
    /// Drawn above the dialog; drawn from Phase 5D on.
    public private(set) var signIn: SignInView?
    /// The Publish project dialog and its menu entry; drawn from Phase 5D on.
    public private(set) var publishProject: PublishProjectView?
    /// The background checks' settings, and the count the Dock icon shows.
    public private(set) var remoteChecks: RemoteChecksView?
    public private(set) var details: DetailsView?
    public private(set) var engineLog: [EngineLogEntry] = []
    /// The open repository's changed files. Nil until it has been read, and again when Details moves
    /// to another repository.
    public private(set) var openChanges: ChangeList?
    /// Its diffs, each side of each file. Nil when they are not known, which `details.diffs.error`
    /// may explain.
    public private(set) var openDiffs: [DiffFile]?
    /// What is written in the commit box; the box edits it in place.
    public var commitDraft = CommitDraft()
    /// What is typed into the open file; the editor edits it in place.
    public var fileDraft = FileDraft()
    public private(set) var workingTree: WorkingTreeView?
    public private(set) var fileEditor: FileEditorView?
    public private(set) var fileText: FileText?
    public private(set) var agent: AgentView?
    public private(set) var terminal: TerminalView?
    public private(set) var graph: CommitGraph?
    @ObservationIgnored private var graphVersion = 0
    public private(set) var history: HistoryView?
    public private(set) var stashes: StashesView?
    public private(set) var worktrees: WorktreesView?
    public private(set) var gitTracing = false
    /// The transcript of the repository open in Details, grown by difference.
    public private(set) var transcript = Transcript()
    /// Goes up when the groups or the repositories in them change, which is when a list has to
    /// be laid out again. A change inside one row does not move it.
    public private(set) var structure = 0

    /// One object per repository, so a patch to one row redraws that row and nothing else.
    @ObservationIgnored public private(set) var repositories: [String: RepositoryModel] = [:]
    /// Rows' bounded diffs and agent marks, by path.
    public private(set) var previews: [String: DiffPreviewView] = [:]
    public private(set) var agentMarks: [String: AgentMark] = [:]

    public init() {}

    public func repository(_ path: String) -> RepositoryModel {
        if let model = repositories[path] { return model }
        let model = RepositoryModel(path: path)
        repositories[path] = model
        return model
    }

    /// Patches in the order the client sent them. Rows change in place: copying the table for each
    /// patch costs more than reading it.
    public func apply(_ patches: [Patch]) {
        let before = structureKey
        for patch in patches { apply(patch) }
        // After a complete patch every row is a new object, even where the list looks the same.
        if structureKey != before || patches.contains(where: \.complete) { structure += 1 }
    }

    private func apply(_ patch: Patch) {
        if patch.complete {
            forgetEverything()
        } else {
            precondition(
                patch.revision == revision + 1,
                "patch \(patch.revision) does not follow \(revision); a later start needs a complete one"
            )
        }
        for change in patch.changes { apply(change) }
        revision = patch.revision
    }

    private func apply(_ change: Change) {
        switch change {
        case .catalog(let view):
            catalog = view
        case .repositories(let changed, let removed):
            for row in changed { repository(row.path).row = row }
            for path in removed { repositories[path]?.row = nil }
            forgetUnused(removed)
        case .places(let changed, let removed):
            for place in changed { repository(place.path).place = place }
            for path in removed { repositories[path]?.place = nil }
            forgetUnused(removed)
        case .listing(let view):
            listing = view
        case .details(let view):
            details = view
        case .openDiffs(let files):
            openDiffs = files?.map(DiffFile.init)
        case .openChanges(let list):
            openChanges = list
        case .diffPreviews(let changed, let removed):
            for path in removed { previews[path] = nil }
            for preview in changed { previews[preview.path] = preview }
        case .workingTree(let view):
            workingTree = view
        case .fileEditor(let view):
            fileEditor = view
        case .fileText(let text):
            fileText = text
        case .agent(let view):
            agent = view
        case .agentMarks(let changed, let removed):
            for path in removed { agentMarks[path] = nil }
            for mark in changed { agentMarks[mark.path] = mark }
        case .transcript(let change):
            transcript.apply(change)
        case .terminal(let view):
            terminal = view
        case .graph(let page):
            graphVersion += 1
            if let page {
                if graph == nil {
                    graph = CommitGraph(first: page, version: graphVersion)
                } else {
                    graph?.apply(page, version: graphVersion)
                }
            } else {
                graph = nil
            }
        case .history(let view):
            history = view
        case .stashes(let view):
            stashes = view
        case .worktrees(let view):
            worktrees = view
        case .gitTracing(let on):
            gitTracing = on
        case .dialog(let view):
            dialog = view
        case .signIn(let view):
            signIn = view
        case .publishProject(let view):
            publishProject = view
        case .remoteChecks(let view):
            remoteChecks = view
        case .window(let view):
            window = view
        case .operations(let view):
            operations = view
        case .receipts(let changed, let removed):
            for receipt in changed { repository(receipt.path).receipt = receipt }
            for path in removed { repositories[path]?.receipt = nil }
            forgetUnused(removed)
        case .engineLog(let restarted, let added, let limit):
            if restarted { engineLog.removeAll() }
            engineLog.append(contentsOf: added)
            if engineLog.count > Int(limit) { engineLog.removeFirst(engineLog.count - Int(limit)) }
        }
    }

    private func forgetUnused(_ paths: [String]) {
        for path in paths where repositories[path]?.isEmpty == true {
            repositories[path] = nil
        }
    }

    private func forgetEverything() {
        catalog = nil
        listing = nil
        operations = nil
        window = nil
        dialog = nil
        signIn = nil
        publishProject = nil
        remoteChecks = nil
        details = nil
        engineLog = []
        openChanges = nil
        openDiffs = nil
        commitDraft = CommitDraft()
        fileDraft = FileDraft()
        workingTree = nil
        fileEditor = nil
        fileText = nil
        agent = nil
        terminal = nil
        graph = nil
        history = nil
        stashes = nil
        worktrees = nil
        gitTracing = false
        transcript = Transcript()
        previews = [:]
        agentMarks = [:]
        for model in repositories.values { model.clear() }
        repositories = [:]
    }

    /// What decides the shape of the list: its groups in order, with their repositories.
    private var structureKey: [[String]] {
        (listing?.groups ?? []).map { [$0.id] + $0.paths }
    }
}

/// One repository, as its row, its place in the list and its last receipt say.
@MainActor
@Observable
public final class RepositoryModel: Identifiable {
    public let path: String
    public internal(set) var row: Row?
    public internal(set) var place: Place?
    public internal(set) var receipt: Receipt?

    public nonisolated var id: String { path }

    init(path: String) {
        self.path = path
    }

    var isEmpty: Bool { row == nil && place == nil && receipt == nil }

    func clear() {
        row = nil
        place = nil
        receipt = nil
    }
}

extension ClientCache {
    /// Nothing runs and the list is not being read, as the client says. It only decides what is
    /// drawn enabled: the client refuses a busy action on its own.
    public var idle: Bool {
        operations?.free ?? false
    }
}
