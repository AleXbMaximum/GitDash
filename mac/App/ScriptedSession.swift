#if DEVELOPMENT_FOLDERS
import AppKit
import ClientCache
import GitDashBinding
import SwiftUI

/// For looking at the app without a hand on it: GITDASH_NATIVE_SCRIPT is a list of steps separated
/// by `;`, run in order a moment apart and sent through the same intents as the interface.
///
///     open:name  source:stash  tab:graph  dock:agent  height:300  step:next  close
///     fetch      push:name  sync:name  pull:name  publish:name  project:name  signin:account  resume:abort
///     focus:file  stage:file  unstage:file  discard:file  edit:file  undo-discard  forget
///     message:text  message-commit:text  commit-all:text  write:text  save  closefile
///     preview:name  cardshot:name,file
///     stash-push stash-pick:n  stash-drop:n  stash-drop-all  stash-apply:n  stash-pop:n
///     worktree-add  worktree-remove:text  worktree-prune
///     clone  restore:file  export:file  git-log  trace:on|off  trust:name
///     answer:choice|text|text   (the open dialog)   dismiss   (closes it)
///     draft:text  send:text  stop  new  provider:id  tier:read|edit|full  settings  configure  endpoint
///     chat:id  endterm  type:text
///     newbranch:name  grow  growall  commit:4  menu:4  menu:4:main  ask:4:v1.0  choose:Create  scroll:900  bench
///     view:owner|path  layout:list|cards  status:behind  search:text  workspace
///     zoom:3  (that many times in, or out when negative)
///     pick:Amend  (that item, in the next menu a later click opens)
///     words:file  (what the front window says, as an assistive app reads it)
///     dark  (tells the app the screen went dark)
///     keys:down,space,return,cmd+2
///     activate   key        click:60,32    wait:2     shot:file     quit
///
/// `activate` brings the app to the front, `key` types a letter, and `click` presses the mouse that
/// far from the lower right corner of the front sheet: a countdown only runs, and is only held, in
/// an app that is being looked at.
///
/// A step that starts with `@` runs at once, where the others wait a moment first.
///
/// `shot` writes the window and the sheet over it as PNG files beside `GITDASH_NATIVE_DATA`; a dark
/// appearance loses its background there, so look at that with `screencapture -l <window id>`.
/// A development build only.
@MainActor
enum ScriptedSession {
    static var attached: (handle: TerminalHandle, mount: UInt32)?

    static func run(actions: WindowActions, window: NSWindow) {
        guard let script = ProcessInfo.processInfo.environment["GITDASH_NATIVE_SCRIPT"] else { return }
        let steps = script.split(separator: ";").map { $0.trimmingCharacters(in: .whitespaces) }
        Task { @MainActor in
            for raw in steps {
                let immediate = raw.hasPrefix("@")
                let step = immediate ? String(raw.dropFirst()) : raw
                let parts = step.split(separator: ":", maxSplits: 1).map(String.init)
                let argument = parts.count > 1 ? parts[1] : ""
                let pause = step.hasPrefix("wait") ? (Double(argument) ?? 1) : immediate ? 0 : 1.2
                try? await Task.sleep(for: .seconds(pause))
                perform(parts[0], argument, actions: actions, window: window)
            }
        }
    }

    private static func perform(_ verb: String, _ argument: String, actions: WindowActions, window: NSWindow) {
        let cache = actions.cache
        switch verb {
        case "zoom":
            let times = Int(argument) ?? 0
            for _ in 0..<abs(times) { times > 0 ? actions.zoomIn() : actions.zoomOut() }
        case "open":
            if let path = cache.repositories.keys.sorted().first(where: { $0.contains(argument) }) {
                actions.send(.details(.openDetails(path: path)))
            }
        case "source":
            let source: Source? = ["changes": .changes, "stash": .stash, "worktrees": .worktrees][argument]
            if let source { actions.send(.details(.showSource(source: source))) }
        case "tab":
            let tab: GitDashBinding.Tab? = ["content": .content, "graph": .graph][argument]
            if let tab { actions.send(.details(.showTab(tab: tab))) }
        case "dock":
            let tab: DockTab? = ["agent": .agent, "term": .term][argument]
            if let tab { actions.send(.details(.pickDock(tab: tab))) }
        case "height":
            if let height = UInt32(argument) { actions.send(.details(.setDockHeight(height: height))) }
        case "step":
            let view = cache.details
            let path = argument == "next" ? view?.next.path : view?.previous.path
            if let path { actions.send(.fileEditor(.leaveDetails(to: path))) }
        case "fetch":
            if let path = cache.details?.path { actions.send(.remoteSync(.fetchAllRemotes(path: path))) }
        case "push", "sync", "pull":
            guard let path = cache.repositories.keys.sorted().first(where: { $0.contains(argument) }) else { break }
            guard let generation = cache.repositories[path]?.row?.transferGeneration else { break }
            let intent: RemoteSyncIntent = switch verb {
            case "push": .push(generation: generation, path: path)
            case "sync": .sync(generation: generation, path: path)
            default: .pull(generation: generation, path: path)
            }
            actions.send(.remoteSync(intent))
        case "stash-push": inDetails(.stashes(.askStashPush), actions)
        case "stash-drop-all": inDetails(.stashes(.askDropAllStashes), actions)
        case "stash-pick", "stash-drop", "stash-apply", "stash-pop":
            guard let rows = cache.stashes?.rows, let at = Int(argument), rows.indices.contains(at) else { break }
            let sha = rows[at].sha
            switch verb {
            case "stash-pick": actions.send(.details(.showStash(sha: sha)))
            case "stash-drop": inDetails(.stashes(.askDropStash(sha: sha)), actions)
            case "stash-apply": inDetails(.stashes(.moveStash(action: .apply, sha: sha)), actions)
            default: inDetails(.stashes(.moveStash(action: .pop, sha: sha)), actions)
            }
        case "worktree-add": inDetails(.worktrees(.askAddWorktree), actions)
        case "worktree-remove":
            if let row = cache.worktrees?.rows.first(where: { $0.path.contains(argument) }) {
                inDetails(.worktrees(.askRemoveWorktree(path: row.path)), actions)
            }
        case "worktree-prune": inDetails(.worktrees(.pruneWorktrees), actions)
        case "clone": actions.send(.transfer(.askClone))
        case "restore": actions.send(.transfer(.previewRestore(source: argument)))
        case "export": actions.send(.transfer(.exportList(target: argument, workspaceGeneration: nil)))
        case "git-log": actions.send(.gitLog(.showGitLog))
        case "trace": actions.send(.gitLog(.setGitTracing(on: argument == "on")))
        case "trust":
            if let path = cache.repositories.keys.sorted().first(where: { $0.contains(argument) }) {
                actions.send(.trust(.askTrust(path: path)))
            }
        case "answer":
            guard let dialog = cache.dialog else { break }
            let parts = argument.split(separator: "|", omittingEmptySubsequences: false).map(String.init)
            let choice = UInt32(parts.first ?? "") ?? 0
            actions.send(.window(.answerDialog(number: dialog.number, attempt: dialog.attempt, texts: Array(parts.dropFirst()), choice: choice)))
        case "dismiss":
            if let dialog = cache.dialog { actions.send(.window(.closeDialog(number: dialog.number, attempt: dialog.attempt))) }
        case "publish":
            if let path = cache.repositories.keys.sorted().first(where: { $0.contains(argument) }) {
                actions.send(.branch(.askPublishBranch(path: path)))
            }
        case "resume":
            let step: ResumeStep? = ["continue": .continue, "skip": .skip, "abort": .abort][argument]
            if let step { inDetails(.history(.askResume(step: step)), actions) }
        case "draft":
            if let path = cache.details?.path { AgentDrafts.shared.setDraft(path, argument) }
        case "send", "stop", "new", "provider", "tier", "settings", "configure", "endpoint", "chat":
            if let path = cache.agent?.pane?.path ?? cache.details?.path {
                perform(agent: verb, argument, path: path, actions: actions)
            }
        case "type", "endterm":
            guard let attached, attached.handle.repo == cache.details?.path,
                  attached.mount == cache.terminal?.mount else { return }
            if verb == "type" {
                let typed = argument.replacingOccurrences(of: "\\n", with: "\r")
                actions.connection.writeTerminal(handle: attached.handle, bytes: Array(typed.utf8)[...])
            } else {
                actions.send(.terminal(.endTerminalSession(handle: attached.handle, mount: attached.mount)))
            }
        case "project":
            if let path = cache.repositories.keys.sorted().first(where: { $0.contains(argument) }) {
                actions.send(.publishing(.openPublishProject(path: path)))
            }
        case "signin": actions.send(.credentials(.signIn(account: argument)))
        case "view":
            actions.send(.filter(.setView(view: argument == "path" ? .path : .owner)))
        case "layout":
            actions.send(.filter(.setLayout(layout: argument == "cards" ? .cards : .list)))
        case "status":
            if argument == "all" {
                actions.send(.filter(.clearStatuses))
            } else if let filter = cache.listing?.filter {
                let choices = filter.statuses + filter.moreStatuses
                if let status = choices.first(where: { String(describing: $0.id) == argument }) {
                    actions.send(.filter(.toggleStatus(status: status.id, additive: false)))
                }
            }
        case "search": actions.send(.filter(.setSearch(text: argument)))
        case "workspace": actions.send(.workspaces(.newWorkspace(group: nil)))
        case "newbranch":
            if let path = cache.repositories.keys.sorted().first(where: { $0.contains(argument) }) {
                actions.send(.branch(.askNewBranch(path: path)))
            }
        case "grow", "growall":
            actions.send(.details(.growGraph(all: verb == "growall")))
        case "commit", "menu", "ask", "scroll":
            graphStep(verb, argument, actions: actions, window: window)
        case "choose":
            guard let menu = cache.history?.menu, let index = menu.items.firstIndex(where: { $0.label.hasPrefix(argument) }),
                  let number = cache.details?.number
            else { break }
            actions.send(.details(.inDetails(opening: number, act: .history(.chooseHistoryMenuItem(index: UInt32(index))))))
        case "bench":
            bench(window: window)
        case "activate":
            NSApp.activate(ignoringOtherApps: true)
        case "keys":
            Task { @MainActor in
                for name in argument.split(separator: ",") {
                    press(String(name), in: front(of: window))
                    try? await Task.sleep(for: .milliseconds(250))
                }
            }
        case "dark":
            NSWorkspace.shared.notificationCenter.post(name: NSWorkspace.screensDidSleepNotification, object: nil)
        case "key":
            post(.keyDown, in: front(of: window), at: .zero)
        case "click":
            let offset = argument.split(separator: ",").compactMap { Double($0) }
            let sheet = front(of: window)
            guard offset.count == 2 else { break }
            let point = NSPoint(x: sheet.frame.width - offset[0], y: offset[1])
            post(.leftMouseDown, in: sheet, at: point)
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.15) { post(.leftMouseUp, in: sheet, at: point) }
        case "words":
            writeWords(argument)
        case "pick":
            pickFromNextMenu(argument)
        case "preview":
            if let path = cache.repositories.keys.sorted().first(where: { $0.contains(argument) }) {
                actions.send(.diffPreview(.loadDiffPreview(path: path)))
            }
        case "cardshot":
            let parts = argument.split(separator: ",").map(String.init)
            guard parts.count == 2,
                  let path = cache.repositories.keys.sorted().first(where: { $0.contains(parts[0]) }) else { break }
            shootCard(parts[1], DiffPreviewCard(preview: cache.previews[path]).padding(12))
        case "close":
            actions.send(.fileEditor(.leaveDetails(to: nil)))
        case "focus", "stage", "unstage", "discard", "edit", "undo-discard", "forget", "message", "message-commit",
             "commit-all", "write", "save", "closefile":
            changes(verb, argument, actions: actions)
        case "shot":
            shoot(argument, window: window)
        case "quit":
            NSApp.terminate(nil)
        default:
            break
        }
    }

    /// The steps of the change list, the commit box and the editor, found by a piece of a path.
    private static func changes(_ verb: String, _ argument: String, actions: WindowActions) {
        let cache = actions.cache
        guard let opening = cache.details?.number else { return }
        let act = DetailsActions(opening: opening, actions: actions)
        let rows = (cache.openChanges?.sections ?? []).flatMap { section in
            allRows(section.folders, section.files).map { (section, $0) }
        }
        let row = rows.first { $0.1.file.contains(argument) }
        switch verb {
        case "focus":
            if let key = row?.1.key { actions.send(.details(.focusDiff(key: key))) }
        case "stage", "unstage":
            if let row { act.send(.workingTree(.applyChange(action: row.1.action, discard: false))) }
        case "discard":
            if let row { act.send(.workingTree(.applyChange(action: row.1.action, discard: true))) }
        case "edit":
            act.send(.openFile(.openFile(path: argument)))
        case "undo-discard", "forget":
            guard let id = cache.workingTree?.recoveries.recoveries.first?.recoveryId else { break }
            act.send(.workingTree(verb == "forget" ? .forgetDiscardRecovery(recoveryId: id) : .undoDiscard(recoveryId: id)))
        case "message":
            cache.commitDraft.message = argument
        case "message-commit":
            act.send(.workingTree(.commit(message: argument, scope: .stagedElseAll, amend: false)))
        case "commit-all":
            act.send(.workingTree(.commit(message: argument, scope: .all, amend: false)))
        case "write":
            if let text = cache.fileText { actions.send(.fileEditor(.editFile(revision: text.revision, text: argument))) }
        case "save":
            actions.send(.fileEditor(.saveFile))
        case "closefile":
            actions.send(.fileEditor(.closeFile))
        default:
            break
        }
    }

    private static func allRows(_ folders: [ChangeFolder], _ files: [ChangeRow]) -> [ChangeRow] {
        folders.flatMap { allRows($0.folders, $0.files) } + files
    }

    private static func inDetails(_ act: DetailsAct, _ actions: WindowActions) {
        guard let view = actions.cache.details else { return }
        actions.inDetails(drawnFrom: view).send(act)
    }

    private static func perform(agent verb: String, _ argument: String, path: String, actions: WindowActions) {
        let intent: AgentChatIntent? = switch verb {
        case "send": .sendAgent(path: path, prompt: argument)
        case "stop": .stopAgent(path: path)
        case "new": .newAgentConversation(path: path)
        case "provider": .setAgentProvider(path: path, provider: argument)
        case "tier":
            ["read": Tier.read, "edit": .edit, "full": .full][argument].map { .setAgentTier(path: path, tier: $0) }
        case "settings":
            .setAgentProjectSettings(path: path, on: actions.cache.agent?.pane?.projectSettings?.on == false)
        case "configure": .configureAgent(provider: actions.cache.agent?.pane?.provider ?? "")
        case "endpoint": .addAgentEndpoint
        case "chat": .chatWith(path: path, provider: argument)
        default: nil
        }
        if let intent { actions.send(.agentChat(intent)) }
    }

    private static func graphTable(in window: NSWindow) -> GraphTableView? {
        func search(_ view: NSView) -> GraphTableView? {
            if let table = view as? GraphTableView { return table }
            return view.subviews.lazy.compactMap(search).first
        }
        return front(of: window).contentView.flatMap(search)
    }

    /// `commit:N` opens the Nth commit; `menu:N[:ref]` opens the menu of its row, or of its first
    /// ref chip, as a press would; `scroll:Y` moves the graph to that offset.
    private static func graphStep(_ verb: String, _ argument: String, actions: WindowActions, window: NSWindow) {
        guard let table = graphTable(in: window) else { return }
        let pieces = argument.split(separator: ":", omittingEmptySubsequences: false).map(String.init)
        let index = Int(pieces.first ?? "") ?? 0
        switch verb {
        case "commit":
            guard let graph = actions.cache.graph, graph.rows.indices.contains(index),
                  let number = actions.cache.details?.number
            else { return }
            actions.send(.details(.inDetails(opening: number, act: .history(.toggleCommit(sha: graph.rows[index].sha)))))
        case "ask":
            guard let graph = actions.cache.graph, graph.rows.indices.contains(index),
                  let number = actions.cache.details?.number
            else { return }
            let reference = pieces.count > 1 ? pieces.dropFirst().joined(separator: ":") : nil
            actions.send(.details(.inDetails(
                opening: number, act: .history(.openHistoryMenu(sha: graph.rows[index].sha, reference: reference))
            )))
        case "menu":
            let row = (0..<table.numberOfRows).first { table.view(atColumn: 0, row: $0, makeIfNecessary: true) is CommitRowCell }
            guard let row, let cell = table.view(atColumn: 0, row: row + index, makeIfNecessary: true) as? CommitRowCell
            else { return }
            cell.scriptedMenu(ofFirstRef: pieces.count > 1)
        default:
            table.enclosingScrollView?.contentView.scroll(to: NSPoint(x: 0, y: CGFloat(index)))
            table.enclosingScrollView.map { $0.reflectScrolledClipView($0.contentView) }
        }
    }

    /// Scrolls the whole graph top to bottom in steps of fifteen rows, drawing each
    /// frame before the next, and writes how long the frames took beside the screenshots.
    private static func bench(window: NSWindow) {
        guard let table = graphTable(in: window), let scroll = table.enclosingScrollView,
              let data = ProcessInfo.processInfo.environment["GITDASH_NATIVE_DATA"]
        else { return }
        let host = front(of: window)
        let travel = table.frame.height - scroll.contentView.bounds.height
        let frames = 240
        var times: [Double] = []
        for frame in 0...frames {
            let start = CACurrentMediaTime()
            scroll.contentView.scroll(to: NSPoint(x: 0, y: travel * Double(frame) / Double(frames)))
            scroll.reflectScrolledClipView(scroll.contentView)
            host.displayIfNeeded()
            // A real draw of what is on screen, which a window the user cannot see would skip.
            if let image = scroll.bitmapImageRepForCachingDisplay(in: scroll.bounds) {
                scroll.cacheDisplay(in: scroll.bounds, to: image)
            }
            times.append((CACurrentMediaTime() - start) * 1000)
        }
        let sorted = times.sorted()
        func at(_ share: Double) -> Double { sorted[min(sorted.count - 1, Int(Double(sorted.count) * share))] }
        let report = String(
            format: ["rows %d", "frames %d", "%.0f pt/frame", "median %.2f ms", "p95 %.2f ms", "p99 %.2f ms", "worst %.2f ms\n"]
                .joined(separator: ", "),
            table.numberOfRows, frames + 1, travel / Double(frames), at(0.5), at(0.95), at(0.99), sorted.last ?? 0
        )
        let folder = ProcessInfo.processInfo.environment["SHOTS"].map { URL(filePath: $0) }
            ?? URL(filePath: data).deletingLastPathComponent().appending(path: "shots")
        let file = folder.appending(path: "bench.txt")
        try? report.write(to: file, atomically: true, encoding: .utf8)
    }

    /// One line for each element that says something: its role, then its words, then `off` when it
    /// cannot be used. The app answers its own question on the thread that asks, so this stays on the
    /// main one.
    private static func writeWords(_ name: String) {
        guard let folder = ProcessInfo.processInfo.environment["SHOTS"] else { return }
        let file = URL(filePath: folder).appending(path: "\(name).txt")
        let process = ProcessInfo.processInfo.processIdentifier
        func value(_ element: AXUIElement, _ name: String) -> CFTypeRef? {
            var value: CFTypeRef?
            AXUIElementCopyAttributeValue(element, name as CFString, &value)
            return value
        }
        var lines: [String] = []
        func read(_ element: AXUIElement) {
            let words = ["AXTitle", "AXDescription", "AXValue", "AXPlaceholderValue", "AXHelp"]
                .compactMap { value(element, $0) as? String }
                .filter { !$0.isEmpty }
            if !words.isEmpty {
                let role = value(element, "AXRole") as? String ?? ""
                let off = value(element, "AXEnabled") as? Bool == false
                lines.append(([role] + words + (off ? ["off"] : [])).joined(separator: "\t")
                    .replacingOccurrences(of: "\n", with: " "))
            }
            for child in value(element, "AXChildren") as? [AXUIElement] ?? [] { read(child) }
        }
        let app = AXUIElementCreateApplication(process)
        for window in value(app, "AXWindows") as? [AXUIElement] ?? [] {
            var front = window
            while let sheet = (value(front, "AXChildren") as? [AXUIElement] ?? [])
                .first(where: { value($0, "AXRole") as? String == "AXSheet" }) { front = sheet }
            read(front)
        }
        if let window = NSApp.windows.first(where: { $0.canBecomeMain && $0.isVisible }) {
            lines.insert("FOCUS\t" + String(describing: front(of: window).firstResponder.map { type(of: $0) }), at: 0)
        }
        try? lines.joined(separator: "\n").write(to: file, atomically: true, encoding: .utf8)
    }

    private static func pickFromNextMenu(_ title: String) {
        Task { @MainActor in
            for await note in NotificationCenter.default.notifications(named: NSMenu.didBeginTrackingNotification) {
                guard let menu = note.object as? NSMenu else { continue }
                try? await Task.sleep(for: .milliseconds(400))
                let index = menu.items.firstIndex { $0.title.hasPrefix(title) }
                menu.cancelTracking()
                if let index { menu.performActionForItem(at: index) }
                return
            }
        }
    }

    private static func front(of window: NSWindow) -> NSWindow {
        var front = window
        while let sheet = front.attachedSheet { front = sheet }
        return front
    }

    /// Straight to the window, since events the app queues go nowhere while it is in the background.
    private static func press(_ name: String, in window: NSWindow) {
        let named: [String: (String, UInt16)] = [
            "return": ("\r", 36), "tab": ("\t", 48), "space": (" ", 49), "escape": ("\u{1b}", 53),
            "left": ("\u{F702}", 123), "right": ("\u{F703}", 124), "down": ("\u{F701}", 125), "up": ("\u{F700}", 126),
            "end": ("\u{F72B}", 119), "home": ("\u{F729}", 115), "f10": ("\u{F70D}", 109),
        ]
        var parts = name.split(separator: "+").map(String.init)
        let key = parts.removeLast()
        var flags: NSEvent.ModifierFlags = []
        if parts.contains("cmd") { flags.insert(.command) }
        if parts.contains("shift") { flags.insert(.shift) }
        if parts.contains("option") { flags.insert(.option) }
        if parts.contains("ctrl") { flags.insert(.control) }
        let (characters, code) = named[key] ?? (key, 0)
        if code >= 115 { flags.formUnion([.numericPad, .function]) }
        for type in [NSEvent.EventType.keyDown, .keyUp] {
            let event = NSEvent.keyEvent(
                with: type, location: .zero, modifierFlags: flags, timestamp: ProcessInfo.processInfo.systemUptime,
                windowNumber: window.windowNumber, context: nil, characters: characters,
                charactersIgnoringModifiers: characters, isARepeat: false, keyCode: code
            )
            guard let event else { continue }
            if type == .keyDown, !flags.isDisjoint(with: [.command, .option, .control]),
               window.performKeyEquivalent(with: event) || NSApp.mainMenu?.performKeyEquivalent(with: event) == true
            { continue }
            window.sendEvent(event)
        }
    }

    private static func post(_ type: NSEvent.EventType, in window: NSWindow, at point: NSPoint) {
        let time = ProcessInfo.processInfo.systemUptime
        let event = type == .keyDown
            ? NSEvent.keyEvent(
                with: type, location: point, modifierFlags: [], timestamp: time, windowNumber: window.windowNumber,
                context: nil, characters: "x", charactersIgnoringModifiers: "x", isARepeat: false, keyCode: 7
            )
            : NSEvent.mouseEvent(
                with: type, location: point, modifierFlags: [], timestamp: time, windowNumber: window.windowNumber,
                context: nil, eventNumber: 0, clickCount: 1, pressure: type == .leftMouseDown ? 1 : 0
            )
        if let event { NSApp.postEvent(event, atStart: false) }
    }

    /// A view drawn on its own, for what only opens under the pointer.
    private static func shootCard(_ name: String, _ card: some View) {
        let environment = ProcessInfo.processInfo.environment
        guard let data = environment["SHOTS"] ?? environment["GITDASH_NATIVE_DATA"].map({
            URL(filePath: $0).deletingLastPathComponent().appending(path: "shots").path()
        }) else { return }
        let folder = URL(filePath: data)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let host = NSHostingView(rootView: card.background(Look.window).preferredColorScheme(.dark))
        host.frame = NSRect(origin: .zero, size: NSSize(width: 430, height: 520))
        host.layoutSubtreeIfNeeded()
        guard let image = host.bitmapImageRepForCachingDisplay(in: host.bounds) else { return }
        host.cacheDisplay(in: host.bounds, to: image)
        try? image.representation(using: .png, properties: [:])?.write(to: folder.appending(path: "\(name).png"))
    }

    private static func shoot(_ name: String, window: NSWindow) {
        guard let data = ProcessInfo.processInfo.environment["GITDASH_NATIVE_DATA"] else { return }
        let folder = URL(filePath: data).deletingLastPathComponent().appending(path: "shots")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        var layers: [NSWindow] = [window]
        while let sheet = layers.last?.attachedSheet { layers.append(sheet) }
        for (depth, layer) in layers.enumerated() {
            guard let view = layer.contentView,
                  let image = view.bitmapImageRepForCachingDisplay(in: view.bounds)
            else { continue }
            view.cacheDisplay(in: view.bounds, to: image)
            let suffix = depth == 0 ? "" : "-sheet\(depth)"
            try? image.representation(using: .png, properties: [:])?
                .write(to: folder.appending(path: "\(name)\(suffix).png"))
        }
    }
}
#endif
