import AppKit
import GitDashBinding
import ClientCache
import SwiftUI

/// The app's life: one window that hides rather than closes, the menu bar, the shortcut that
/// brings it forward, and folders handed to the Dock icon.
final class AppDelegate: NSObject, NSApplicationDelegate, NSWindowDelegate {
    private var connection: ClientConnection?
    private var window: NSWindow?
    private var hotkey: GlobalHotkey?
    private let notices = Notices()

    func applicationDidFinishLaunching(_ notification: Notification) {
        let notices = self.notices
        let connection = Startup.connect { effect in Effects.perform(effect, notices: notices) }
        self.connection = connection
        let actions = WindowActions(connection: connection)
        let window = MainWindow.make(
            root: DashboardView(cache: connection.cache, actions: actions, notices: notices),
            delegate: self
        )
        actions.window = window
        Startup.prepare(window)
        #if DEVELOPMENT_FOLDERS
        ScriptedSession.run(actions: actions, window: window)
        #endif
        self.window = window
        NSApp.mainMenu = MainMenu.build(actions: actions)
        hotkey = GlobalHotkey(connection: connection) { [weak self] in self?.summon() }
        DockBadge.follow(connection.cache)
        // Behind everything: a launch from the Finder or the Dock activates the app, which brings
        // the window forward, and one in the background (`open -g`) stays out of the way.
        window.orderBack(nil)
        acceptFolders([])
    }

    func applicationDidBecomeActive(_ notification: Notification) {
        guard let window, window.isVisible, !window.isKeyWindow else { return }
        window.makeKeyAndOrderFront(nil)
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows: Bool) -> Bool {
        if !hasVisibleWindows { show() }
        return true
    }

    private var quitting = false

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        guard let connection else { return .terminateNow }
        guard !quitting else { return .terminateLater }
        quitting = true
        show()
        connection.requestQuit { [weak self] allow in
            self?.quitting = false
            NSApp.reply(toApplicationShouldTerminate: allow)
        }
        return .terminateLater
    }

    func applicationWillTerminate(_ notification: Notification) {
        connection?.stop()
    }

    private var folders = OpenFolders()

    /// A folder dropped on the Dock icon, or opened with the app.
    func application(_ application: NSApplication, open urls: [URL]) {
        acceptFolders(urls.filter(\.hasDirectoryPath).map { $0.path(percentEncoded: false) })
    }

    private func acceptFolders(_ paths: [String]) {
        let batch = folders.receive(paths, ready: connection != nil && window != nil)
        guard !batch.isEmpty, let connection else { return }
        connection.send(.catalog(.addFolders(paths: batch)))
        show()
    }

    func applicationDidHide(_ notification: Notification) {
        connection?.send(.window(.setWindowVisible(on: false)))
    }

    func applicationDidUnhide(_ notification: Notification) {
        guard window?.isVisible == true else { return }
        connection?.send(.window(.setWindowVisible(on: true)))
    }

    /// ⌘W and the close button put the window away; the app keeps watching and the Dock icon
    /// brings it back.
    func windowShouldClose(_ sender: NSWindow) -> Bool {
        sender.orderOut(nil)
        connection?.send(.window(.setWindowVisible(on: false)))
        return false
    }

    private func show() {
        guard let window else { return }
        let wasVisible = window.isVisible
        window.makeKeyAndOrderFront(nil)
        if !wasVisible { connection?.send(.window(.setWindowVisible(on: true))) }
    }

    private func summon() {
        NSApp.activate()
        show()
    }
}

/// The count of repositories with something new, on the Dock icon.
@MainActor
enum DockBadge {
    static func follow(_ cache: ClientCache) {
        let badge = withObservationTracking {
            cache.remoteChecks?.badge ?? 0
        } onChange: {
            Task { @MainActor in follow(cache) }
        }
        NSApp.dockTile.badgeLabel = badge == 0 ? nil : String(badge)
    }
}
