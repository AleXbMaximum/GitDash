import Foundation
import GitDashBinding

/// The one way from the app to the client. Views send intents through it and read the cache; they
/// never call the binding themselves.
@MainActor
public final class ClientConnection {
    public let cache: ClientCache
    private let client: GitDashClient

    /// `effects` receives what only the app can do, such as revealing a folder.
    public init(
        dataFolder: String,
        startingFolder: String,
        adoptFrom: String?,
        effects: @escaping @MainActor @Sendable (PlatformEffect) -> Void
    ) {
        let cache = ClientCache()
        self.cache = cache
        client = GitDashClient.start(
            dataFolder: dataFolder,
            startingFolder: startingFolder,
            adoptFrom: adoptFrom,
            listener: ClientInbox(cache: cache, effects: effects)
        )
    }

    public func send(_ intent: Intent) {
        client.send(intent: intent)
    }

    public func requestQuit(_ answer: @escaping @MainActor @Sendable (Bool) -> Void) {
        client.requestQuit(reply: TerminationReply(answer))
    }

    /// Finish what is being saved. Nothing sent afterwards runs.
    public func stop() {
        client.stop()
    }

    /// What a terminal view takes from its session: bytes, from the process's reader thread, and an
    /// empty chunk once when the process has ended. Calls `receive` from that thread, so it must
    /// not wait for the main thread.
    public func openTerminal(
        path: String,
        columns: Int,
        rows: Int,
        mount: UInt32,
        nativeCli: String?,
        receive: @escaping @Sendable (Data) -> Void
    ) throws -> TerminalHandle {
        try client.terminalOpen(
            repo: path,
            cols: UInt16(clamping: columns),
            rows: UInt16(clamping: rows),
            mount: mount,
            nativeCliProviderId: nativeCli,
            output: TerminalSink(receive)
        )
    }

    /// Queues what was typed for the session's process and returns.
    public func writeTerminal(handle: TerminalHandle, bytes: ArraySlice<UInt8>) {
        client.terminalWrite(handle: handle, data: String(decoding: bytes, as: UTF8.self))
    }

    public func resizeTerminal(handle: TerminalHandle, columns: Int, rows: Int) {
        client.terminalResize(handle: handle, cols: UInt16(clamping: columns), rows: UInt16(clamping: rows))
    }

    public func detachTerminal(handle: TerminalHandle) {
        client.terminalDetach(handle: handle)
    }

    /// Looked for once, on the disk: a menu asks every time it is drawn.
    public private(set) lazy var hasEditor: Bool = client.hasEditor()
    public private(set) lazy var hasTerminal: Bool = client.hasTerminal()

    /// The reason, in the client's words, when the program could not be started.
    public func openInEditor(_ path: String) -> String? {
        do { try client.openInEditor(path: path) } catch { return error.localizedDescription }
        return nil
    }

    public func openInTerminal(_ path: String) -> String? {
        do { try client.openInTerminal(path: path) } catch { return error.localizedDescription }
        return nil
    }

    /// The window commands with their shortcuts, in the order of the shared list.
    public nonisolated static var shortcuts: [Shortcut] { windowShortcuts() }

    public nonisolated static func title(of command: WindowCommand) -> String {
        windowCommandTitle(command: command)
    }

    public nonisolated static var revealTitle: String { GitDashBinding.revealTitle() }
    public nonisolated static var openInEditorTitle: String { GitDashBinding.openInEditorTitle() }
}

/// The client's end of a terminal's output.
private final class TerminalSink: TerminalOutput {
    private let receive: @Sendable (Data) -> Void

    init(_ receive: @escaping @Sendable (Data) -> Void) {
        self.receive = receive
    }

    func bytes(data: Data) {
        receive(data)
    }
}

private final class TerminationReply: QuitReply {
    private let answer: @MainActor @Sendable (Bool) -> Void

    init(_ answer: @escaping @MainActor @Sendable (Bool) -> Void) {
        self.answer = answer
    }

    func decided(allow: Bool) {
        DispatchQueue.main.async { [answer] in answer(allow) }
    }
}
