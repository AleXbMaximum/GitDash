import GitDashBinding
import Dispatch
import Synchronization

/// Takes what the bridge delivers on its own thread and hands it to the main actor in bursts:
/// however many patches arrive before the main thread gets to them are applied in one go, so a
/// fast stream redraws once per turn of the main thread rather than once per patch.
public final class ClientInbox: ClientListener {
    private enum Item {
        case patch(Patch)
        case effect(PlatformEffect)
    }

    private struct Pending: ~Copyable {
        var items: [Item] = []
        var drainScheduled = false
    }

    private let pending = Mutex(Pending())
    private let cache: ClientCache
    private let effects: @MainActor @Sendable (PlatformEffect) -> Void

    /// `effects` is called on the main actor, after the patches that came before each effect.
    public init(cache: ClientCache, effects: @escaping @MainActor @Sendable (PlatformEffect) -> Void) {
        self.cache = cache
        self.effects = effects
    }

    public func patch(patch: Patch) {
        enqueue(.patch(patch))
    }

    public func effect(effect: PlatformEffect) {
        enqueue(.effect(effect))
    }

    private func enqueue(_ item: Item) {
        let schedule = pending.withLock { pending in
            pending.items.append(item)
            defer { pending.drainScheduled = true }
            return !pending.drainScheduled
        }
        guard schedule else { return }
        DispatchQueue.main.async { [self] in
            MainActor.assumeIsolated { drain() }
        }
    }

    @MainActor
    private func drain() {
        let items = pending.withLock { pending in
            defer {
                pending.items.removeAll(keepingCapacity: true)
                pending.drainScheduled = false
            }
            return pending.items
        }
        var patches: [Patch] = []
        for item in items {
            switch item {
            case .patch(let patch):
                patches.append(patch)
            case .effect(let effect):
                cache.apply(patches)
                patches.removeAll()
                effects(effect)
            }
        }
        cache.apply(patches)
    }
}
