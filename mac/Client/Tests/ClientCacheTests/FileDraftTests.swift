import GitDashBinding
import Testing

@testable import ClientCache

struct FileDraftTests {
    @Test func typedTextShowsUntilTheClientReplacesTheBuffer() {
        var draft = FileDraft()
        let first = FileText(revision: 3, text: "one")
        #expect(draft.shown(first) == "one", "nothing typed: the client's text")
        draft.edit("one two", over: first)
        #expect(draft.shown(first) == "one two", "what was typed is shown though the client sent no echo")
        let replaced = FileText(revision: 4, text: "fresh")
        #expect(draft.shown(replaced) == "fresh", "a replaced buffer wins over the draft")
        #expect(draft.shown(nil).isEmpty)
    }
}
