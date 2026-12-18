import ClientCache
import GitDashBinding

/// What a pane of the Details sheet is drawn from: the view of the opening it belongs to and the
/// window's actions. A pane that acts on the open repository does it through `act`, which Rust
/// drops once another repository is open; it never reads the opening from the cache at the press.
struct DetailsContext {
    let details: DetailsView
    let actions: WindowActions

    var cache: ClientCache { actions.cache }
    var path: String { details.path }
    var act: DetailsActions { actions.inDetails(drawnFrom: details) }

    func send(_ intent: DetailsIntent) {
        actions.send(.details(intent))
    }

    /// Back to the repository list, or on to another repository. The client asks first when the
    /// open file has unsaved changes.
    func leave(to path: String?) {
        actions.send(.fileEditor(.leaveDetails(to: path)))
    }
}
