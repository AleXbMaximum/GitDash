import AppKit
import ClientCache
import GitDashBinding
import SwiftUI

/// The words of a countdown while it counts. Nothing is shown before the sheet is on top, or
/// once the countdown is held.
struct CountdownText: View {
    let countdown: Countdown
    let driver: CountdownDriver

    var body: some View {
        if let left = driver.shown {
            Text(countdown.text.replacingOccurrences(of: "{left}", with: String(left)))
                .foregroundStyle(.secondary)
                .accessibilityAddTraits(.updatesFrequently)
                .accessibilityIdentifier(
                    countdown.then == .act ? "shell.dialog.countdown-start" : "shell.dialog.countdown-close"
                )
        }
    }
}

extension View {
    /// Tells `driver` what happens to the sheet this view is in: when it first is on top, and the
    /// moment anything takes the user's eyes or hands off it.
    func watchingCountdown(_ driver: CountdownDriver?) -> some View {
        modifier(CountdownWatch(driver: driver))
    }
}

private struct CountdownWatch: ViewModifier {
    let driver: CountdownDriver?
    @State private var watcher = SheetWatcher()

    func body(content: Content) -> some View {
        content
            .background(WindowProbe { window in watcher.sheet = window })
            .onChange(of: driver.map(ObjectIdentifier.init), initial: true) { watcher.driver = driver }
            .onDisappear { watcher.stop() }
    }
}

/// Where a countdown's sheet is, as a thing the driver understands. Every change in the sheet's
/// window, in the app, and every key, click and scroll becomes an event.
@MainActor
final class SheetWatcher {
    private var observers: [any NSObjectProtocol] = []
    private var monitor: Any?
    private weak var window: NSWindow?
    private var watched: CountdownDriver?

    /// Both are needed, in either order: the sheet's window arrives with the view, the driver
    /// once the dialog says it has a countdown.
    weak var sheet: NSWindow? { didSet { restart() } }
    var driver: CountdownDriver? { didSet { restart() } }

    private func restart() {
        stop()
        guard let window = sheet, let driver else { return }
        self.window = window
        watched = driver
        driver.verifyOnTop = { [weak self] in self?.isOnTop ?? false }
        let center = NotificationCenter.default
        let changes: [(Notification.Name, AnyObject?)] = [
            (NSWindow.didBecomeKeyNotification, window),
            (NSWindow.didResignKeyNotification, window),
            (NSWindow.didChangeOcclusionStateNotification, window),
            (NSWindow.didMiniaturizeNotification, window.sheetParent),
            (NSWindow.didDeminiaturizeNotification, window.sheetParent),
            (NSWindow.didChangeOcclusionStateNotification, window.sheetParent),
            (NSApplication.didBecomeActiveNotification, nil),
            (NSApplication.didResignActiveNotification, nil),
            (NSApplication.didHideNotification, nil),
        ]
        for (name, object) in changes {
            observers.append(center.addObserver(forName: name, object: object, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { self?.evaluate() }
            })
        }
        // Nobody is looking at a dark screen, and the last second would otherwise act on waking.
        for name in [
            NSWorkspace.willSleepNotification, NSWorkspace.screensDidSleepNotification,
            NSWorkspace.sessionDidResignActiveNotification,
        ] {
            observers.append(NSWorkspace.shared.notificationCenter.addObserver(
                forName: name, object: nil, queue: .main
            ) { [weak self] _ in
                MainActor.assumeIsolated { self?.watched?.receive(.onTop(false)) }
            })
        }
        monitor = NSEvent.addLocalMonitorForEvents(
            matching: [.keyDown, .leftMouseDown, .rightMouseDown, .otherMouseDown, .scrollWheel]
        ) { [weak self] event in
            let pressing = event.type != .keyDown && event.type != .scrollWheel
            MainActor.assumeIsolated { self?.held(pressing: pressing) }
            return event
        }
        evaluate()
    }

    private func held(pressing: Bool) {
        guard let watched else { return }
        watched.receive(.input, pressing: pressing)
        guard pressing else { return }
        // A button tracks the mouse in a loop of its own, so its release never reaches a monitor.
        Task {
            while NSEvent.pressedMouseButtons != 0 { try? await Task.sleep(for: .milliseconds(30)) }
            watched.settle()
        }
    }

    func stop() {
        for observer in observers {
            NotificationCenter.default.removeObserver(observer)
            NSWorkspace.shared.notificationCenter.removeObserver(observer)
        }
        observers = []
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
        window = nil
        watched = nil
    }

    func evaluate() {
        guard let window, let watched else { return }
        if window.attachedSheet != nil { watched.receive(.covered) }
        watched.receive(.onTop(isOnTop))
    }

    /// Whether the sheet is the key window of the active app, shown, with nothing above it.
    var isOnTop: Bool {
        guard let window, NSApp.isActive, !NSApp.isHidden, window.isKeyWindow, window.isVisible,
              window.attachedSheet == nil, window.occlusionState.contains(.visible),
              let parent = window.sheetParent, parent.isVisible, !parent.isMiniaturized
        else { return false }
        return true
    }
}

/// Hands over the window of the view it is in, once it has one.
private struct WindowProbe: NSViewRepresentable {
    let found: @MainActor (NSWindow?) -> Void

    func makeNSView(context: Context) -> ProbeView {
        let view = ProbeView()
        view.found = found
        return view
    }

    func updateNSView(_ view: ProbeView, context: Context) {
        view.found = found
    }

    final class ProbeView: NSView {
        var found: (@MainActor (NSWindow?) -> Void)?

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            let window = window
            DispatchQueue.main.async { [found] in
                MainActor.assumeIsolated { found?(window) }
            }
        }
    }
}
