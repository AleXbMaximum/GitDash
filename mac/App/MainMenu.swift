import AppKit
import GitDashBinding
import ClientCache

/// The menu bar. Every window command comes from the shared list with its title and shortcut;
/// only where each one sits is decided here.
enum MainMenu {
    static func build(actions: WindowActions) -> NSMenu {
        let shortcuts = Dictionary(uniqueKeysWithValues: ClientConnection.shortcuts.map { ($0.id, $0) })
        func item(_ command: WindowCommand, _ surface: String) -> NSMenuItem {
            let item = NSMenuItem(
                title: ClientConnection.title(of: command),
                action: #selector(WindowActions.menuCommand(_:)),
                keyEquivalent: shortcuts[command].map { $0.shift ? $0.key.uppercased() : $0.key } ?? ""
            )
            item.keyEquivalentModifierMask = .command
            item.target = actions
            item.representedObject = CommandBox(command)
            // On macOS a shortcut lives on its menu item, so the item carries both surfaces.
            item.identifier = NSUserInterfaceItemIdentifier(WindowActions.surface(of: command))
            item.setAccessibilityIdentifier(surface)
            return item
        }

        let menu = NSMenu()
        menu.addItem(submenu("", [
            NSMenuItem(title: "Hide", action: #selector(NSApplication.hide(_:)), keyEquivalent: "h"),
            .separator(),
            NSMenuItem(title: "Quit", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q"),
        ]))
        menu.addItem(submenu("Edit", [
            NSMenuItem(title: "Undo", action: Selector(("undo:")), keyEquivalent: "z"),
            NSMenuItem(title: "Redo", action: Selector(("redo:")), keyEquivalent: "Z"),
            .separator(),
            NSMenuItem(title: "Cut", action: #selector(NSText.cut(_:)), keyEquivalent: "x"),
            NSMenuItem(title: "Copy", action: #selector(NSText.copy(_:)), keyEquivalent: "c"),
            NSMenuItem(title: "Paste", action: #selector(NSText.paste(_:)), keyEquivalent: "v"),
            .separator(),
            item(.selectAllVisible, "shell.menu.select-all"),
            item(.selectNoneVisible, "shell.menu.select-none"),
        ]))
        menu.addItem(submenu("View", [
            item(.find, "shell.menu.find"),
            item(.rescan, "shell.menu.rescan"),
            .separator(),
            zoomItem("Zoom In", #selector(WindowActions.zoomIn), "+", "shell.menu.zoom-in", actions),
            // ⌘= is the same key as ⌘+ without Shift.
            zoomItem("Zoom In", #selector(WindowActions.zoomIn), "=", nil, actions),
            zoomItem("Zoom Out", #selector(WindowActions.zoomOut), "-", "shell.menu.zoom-out", actions),
            zoomItem("Actual Size", #selector(WindowActions.zoomToActualSize), "0", "shell.menu.zoom-reset", actions),
            .separator(),
            NSMenuItem(
                title: "Enter Full Screen",
                action: #selector(NSWindow.toggleFullScreen(_:)),
                keyEquivalent: "f"
            ).with(modifiers: [.command, .control]),
        ]))
        let remote = submenu("Remote", [
            item(.push, "shell.menu.push"),
            item(.pushAllVisible, "shell.menu.push-all-visible"),
            .separator(),
            item(.saveOrSync, "shell.menu.save-or-sync"),
            item(.syncAllVisible, "shell.menu.sync-all-visible"),
            .separator(),
            item(.pull, "shell.menu.pull"),
            item(.pullAllVisible, "shell.menu.pull-all-visible"),
        ])
        remote.setAccessibilityIdentifier("shell.menu.remote")
        menu.addItem(remote)
        let window = submenu("Window", [
            NSMenuItem(title: "Minimize", action: #selector(NSWindow.performMiniaturize(_:)), keyEquivalent: "m"),
            NSMenuItem(title: "Zoom", action: #selector(NSWindow.performZoom(_:)), keyEquivalent: ""),
            NSMenuItem(title: "Close", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w"),
        ])
        NSApp.windowsMenu = window.submenu
        menu.addItem(window)
        return menu
    }

    /// An item without a surface is hidden and only answers its key.
    private static func zoomItem(
        _ title: String, _ action: Selector, _ key: String, _ surface: String?, _ actions: WindowActions
    ) -> NSMenuItem {
        let item = NSMenuItem(title: title, action: action, keyEquivalent: key)
        item.target = actions
        if let surface {
            item.setAccessibilityIdentifier(surface)
        } else {
            item.isHidden = true
            item.allowsKeyEquivalentWhenHidden = true
        }
        return item
    }

    private static func submenu(_ title: String, _ items: [NSMenuItem]) -> NSMenuItem {
        let item = NSMenuItem(title: title, action: nil, keyEquivalent: "")
        let menu = NSMenu(title: title)
        for child in items { menu.addItem(child) }
        item.submenu = menu
        return item
    }
}

private extension NSMenuItem {
    func with(modifiers: NSEvent.ModifierFlags) -> NSMenuItem {
        keyEquivalentModifierMask = modifiers
        return self
    }
}
