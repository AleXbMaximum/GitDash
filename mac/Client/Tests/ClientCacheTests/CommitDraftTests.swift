import Testing

@testable import ClientCache

struct CommitDraftTests {
    @Test func aDraftLastsUntilACommitOrAnotherRepository() {
        var draft = CommitDraft()
        draft.follow(opening: 1, committed: 0)
        draft.message = "fix: parser"
        draft.follow(opening: 1, committed: 0)
        #expect(draft.message == "fix: parser", "drawing the box again keeps what was written")
        draft.follow(opening: 1, committed: 1)
        #expect(draft.message.isEmpty, "a commit that went through empties it")
        draft.message = "next"
        draft.follow(opening: 2, committed: 1)
        #expect(draft.message.isEmpty, "another opening starts empty")
    }
}
