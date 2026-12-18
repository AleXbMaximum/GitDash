import Observation

/// What is typed into each repository's Agent tab and not sent yet. It stays when the tab is
/// switched away from and while Details is closed; it is drawing state, so the client never sees
/// it until it is sent.
@MainActor
@Observable
final class AgentDrafts {
    static let shared = AgentDrafts()

    private var drafts: [String: String] = [:]

    func draft(_ path: String) -> String {
        drafts[path] ?? ""
    }

    func setDraft(_ path: String, _ text: String) {
        if text.isEmpty { drafts[path] = nil } else { drafts[path] = text }
    }
}
