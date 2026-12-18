import AppKit
import SwiftUI

enum MainWindow {
    static let minimumWidth: CGFloat = 840
    static let maximumWidth: CGFloat = 1440
    static let minimumHeight: CGFloat = 520

    static func make(root: some View, delegate: any NSWindowDelegate) -> NSWindow {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1100, height: 700),
            styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
            backing: .buffered,
            defer: false
        )
        window.title = Bundle.main.object(forInfoDictionaryKey: "CFBundleDisplayName") as? String ?? ""
        window.appearance = NSAppearance(named: .darkAqua)
        window.isOpaque = false
        window.backgroundColor = .clear
        // The header is drawn in the title bar's place. An empty compact toolbar makes the bar as
        // tall as the header, so the window's buttons stand in the middle of it.
        window.titleVisibility = .hidden
        window.titlebarAppearsTransparent = true
        window.titlebarSeparatorStyle = .none
        window.toolbar = NSToolbar(identifier: "Header")
        window.toolbarStyle = .unifiedCompact
        let hosting = NSHostingController(
            rootView: root
                .zoomed()
                .background { WindowGlassBackdrop().ignoresSafeArea() }
                .ignoresSafeArea(.container, edges: .top)
                .preferredColorScheme(.dark)
        )
        // The window's size is the user's; the content only bounds it.
        hosting.sizingOptions = []
        window.contentViewController = hosting
        window.setContentSize(NSSize(width: 1100, height: 700))
        window.isReleasedWhenClosed = false
        window.delegate = delegate
        if !window.setFrameUsingName("Main") { window.center() }
        window.setFrameAutosaveName("Main")
        follow(Zoom.shared, window: window)
        return window
    }

    /// The largest zoom at which the narrowest layout still fits the window's screen.
    static func zoomLimit(of window: NSWindow?) -> CGFloat {
        guard let screen = window?.screen ?? NSScreen.main else { return 1 }
        return min(screen.visibleFrame.width / minimumWidth, screen.visibleFrame.height / minimumHeight)
    }

    private static func follow(_ zoom: Zoom, window: NSWindow) {
        let scale = withObservationTracking {
            zoom.scale
        } onChange: { [weak window] in
            Task { @MainActor in
                if let window { follow(zoom, window: window) }
            }
        }
        fit(window, to: scale)
    }

    /// Keeps the layout between its narrowest and widest at this zoom, resizing the window only
    /// when it is outside them. Below actual size the window keeps room for its title bar.
    private static func fit(_ window: NSWindow, to scale: CGFloat) {
        let least = max(1, scale)
        window.contentMinSize = NSSize(width: minimumWidth * least, height: minimumHeight * least)
        window.contentMaxSize = NSSize(width: maximumWidth * least, height: CGFloat.greatestFiniteMagnitude)
        guard !window.styleMask.contains(.fullScreen) else { return }
        let size = window.contentRect(forFrameRect: window.frame).size
        let wanted = NSSize(
            width: min(max(size.width, window.contentMinSize.width), window.contentMaxSize.width),
            height: max(size.height, window.contentMinSize.height)
        )
        guard wanted != size else { return }
        var frame = window.frame
        let top = frame.maxY
        frame.size = window.frameRect(forContentRect: NSRect(origin: .zero, size: wanted)).size
        frame.origin.y = top - frame.height
        window.setFrame(window.constrainFrameRect(frame, to: window.screen), display: true)
    }
}
