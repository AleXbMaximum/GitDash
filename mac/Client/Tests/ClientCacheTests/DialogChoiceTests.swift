import GitDashBinding
import Testing

@testable import ClientCache

struct DialogChoiceTests {
    @Test func aRefusedAnswerCanBeGivenOnceMoreWhenAskedAgain() {
        var answers = DialogAnswers()
        var sent = 0
        func press(attempt: UInt32) { if answers.take(number: 7, attempt: attempt) { sent += 1 } }

        press(attempt: 0)
        press(attempt: 0)
        #expect(sent == 1, "a second press of the same attempt sends nothing")
        // The client was busy, kept the dialog open and asks again.
        press(attempt: 1)
        press(attempt: 1)
        #expect(sent == 2, "the new attempt is answered exactly once")
        #expect(answers.gave(number: 7, attempt: 1))
        #expect(!answers.gave(number: 8, attempt: 0), "another dialog starts unanswered")
    }
}
