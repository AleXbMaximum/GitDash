import GitDashBinding
import Carbon.HIToolbox
import ClientCache
import Observation

/// ⌥⌘G from any app. Whether it is wanted is the client's setting; registering it is the
/// system's, and how that went is reported back so the settings menu can say.
final class GlobalHotkey {
    private let connection: ClientConnection
    private let summon: @MainActor () -> Void
    private var hotKey: EventHotKeyRef?
    private var handler: EventHandlerRef?
    private var registered = false
    /// What was last asked for. A failed registration is tried again only when this changes,
    /// since reporting the failure changes the window's view too.
    private var wanted = false

    init(connection: ClientConnection, summon: @escaping @MainActor () -> Void) {
        self.connection = connection
        self.summon = summon
        follow()
    }

    /// Register or unregister whenever the wanted state changes.
    private func follow() {
        let wanted = withObservationTracking {
            connection.cache.window?.shortcut.on ?? false
        } onChange: { [weak self] in
            Task { @MainActor in self?.follow() }
        }
        guard wanted != self.wanted else { return }
        self.wanted = wanted
        if wanted { register() } else { unregister() }
    }

    private func register() {
        var type = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
        let context = Unmanaged.passUnretained(self).toOpaque()
        let installed = InstallEventHandler(GetApplicationEventTarget(), { _, _, context in
            guard let context else { return noErr }
            let hotkey = Unmanaged<GlobalHotkey>.fromOpaque(context).takeUnretainedValue()
            MainActor.assumeIsolated { hotkey.summon() }
            return noErr
        }, 1, &type, context, &handler)
        let id = EventHotKeyID(signature: OSType(0x4744_4E56), id: 1)
        let status = installed == noErr
            ? RegisterEventHotKey(UInt32(kVK_ANSI_G), UInt32(cmdKey | optionKey), id,
                                  GetApplicationEventTarget(), 0, &hotKey)
            : installed
        registered = status == noErr
        connection.send(.window(.reportGlobalShortcut(error: registered ? nil : "OSStatus \(status)")))
        if !registered { unregister() }
    }

    private func unregister() {
        if let hotKey { UnregisterEventHotKey(hotKey) }
        if let handler { RemoveEventHandler(handler) }
        hotKey = nil
        handler = nil
        registered = false
    }
}
