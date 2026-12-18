import Testing

@testable import ClientCache

/// The countdown of a dialog that does something by itself, driven by injected events and
/// injected seconds. Every way of holding it has its own case.
struct CountdownRunTests {
    private func running(_ seconds: UInt32 = 3) -> CountdownRun {
        var run = CountdownRun(seconds: seconds)
        run.receive(.onTop(true))
        return run
    }

    private func ticks(_ run: inout CountdownRun, _ count: Int) -> [Bool] {
        (0..<count).map { _ in run.tick() }
    }

    @Test func aDialogLeftAloneRunsOutOnce() {
        var run = running()
        #expect(run.counting)
        let results = ticks(&run, 5)
        #expect(results == [false, false, true, false, false])
        #expect(run.phase == .ended)
    }

    @Test func aSheetNotKeyYetStartsWhenItFirstIs() {
        var run = CountdownRun(seconds: 3)
        #expect(run.phase == .waiting && !run.counting)
        let early = ticks(&run, 4)
        #expect(early == [false, false, false, false], "seconds that pass before it is key do not count")
        #expect(run.left == 3)
        run.receive(.onTop(false))
        #expect(run.phase == .waiting, "not being on top before ever being so holds nothing")
        run.receive(.onTop(true))
        #expect(run.counting)
        let later = ticks(&run, 3)
        #expect(later == [false, false, true])
    }

    @Test func eachWayOfLookingAwayHoldsForGood() {
        let ways: [(String, CountdownRun.Event)] = [
            ("the sheet stops being key, the app stops being active, or the window is hidden", .onTop(false)),
            ("a dialog opens above it", .covered),
            ("a key, click or scroll", .input),
            ("the client takes the countdown back, or the user answered", .revoked),
        ]
        for (name, event) in ways {
            var run = running()
            _ = run.tick()
            run.receive(event)
            #expect(run.held, "\(name)")
            let held = ticks(&run, 3)
            #expect(held == [false, false, false], "\(name): never runs out")
            run.receive(.onTop(true))
            let back = ticks(&run, 3)
            #expect(run.held && back == [false, false, false], "\(name): coming back does not restart it")
            #expect(run.left == 2, "\(name): the seconds stay where they were")
        }
    }

    @Test func inputOrACoverBeforeTheSheetIsKeyHoldsToo() {
        for event in [CountdownRun.Event.input, .covered, .revoked] {
            var run = CountdownRun(seconds: 3)
            run.receive(event)
            run.receive(.onTop(true))
            let results = ticks(&run, 5)
            #expect(run.held && !results.contains(true), "\(event)")
        }
    }

    @Test func aCountdownThatEndedIgnoresWhatComesAfter() {
        var run = running(1)
        let ended = run.tick()
        run.receive(.input)
        let again = run.tick()
        #expect(ended && !again)
        #expect(run.phase == .ended, "the end is not undone into a hold")
    }

    @Test func zeroSecondsNeverActs() {
        var run = running(0)
        let results = ticks(&run, 3)
        #expect(results == [false, false, false])
    }
}

/// What a press and a finished countdown both send through: one answer for one attempt.
@MainActor
private final class Answering {
    private var answers = DialogAnswers()
    private(set) var sent = 0
    private(set) var ended = 0

    func press() {
        if answers.take(number: 4, attempt: 0) { sent += 1 }
    }

    func end() {
        ended += 1
        press()
    }
}

@MainActor
struct CountdownDriverTests {
    @Test func aCountdownThatRunsOutAfterAPressSendsNothingMore() {
        let tally = Answering()
        let driver = CountdownDriver(seconds: 3) { tally.end() }
        driver.receive(.onTop(true))
        tally.press()
        driver.second(); driver.second(); driver.second()
        #expect(tally.ended == 1)
        #expect(tally.sent == 1, "the press was the answer; the end is a second attempt at the same one")
    }

    @Test func aPressAfterTheCountdownEndedSendsNothingMore() {
        let tally = Answering()
        let driver = CountdownDriver(seconds: 2) { tally.end() }
        driver.receive(.onTop(true))
        driver.second(); driver.second()
        tally.press()
        driver.second()
        #expect(tally.sent == 1 && tally.ended == 1)
        #expect(driver.run.phase == .ended)
    }

    @Test func aHeldDriverNeverEnds() {
        let tally = Answering()
        let driver = CountdownDriver(seconds: 2) { tally.end() }
        driver.receive(.onTop(true))
        driver.second()
        driver.receive(.input)
        driver.second(); driver.second(); driver.second()
        #expect(tally.ended == 0)
    }

    @Test func aMousePressHoldsAtOnceAndKeepsTheDialogsShapeUntilItIsOver() {
        let tally = Answering()
        let driver = CountdownDriver(seconds: 3) { tally.end() }
        #expect(driver.shown == nil)
        driver.receive(.onTop(true))
        driver.second()
        #expect(driver.shown == 2)
        driver.receive(.input, pressing: true)
        driver.second(); driver.second(); driver.second()
        #expect(driver.run.held && tally.ended == 0)
        driver.receive(.onTop(false))
        #expect(driver.shown == 2, "nothing moves under the pointer")
        driver.settle()
        #expect(driver.shown == nil)
    }

    @Test func theTimerEndsItOnceAndStopsWhenHeld() async {
        // A fast clock: each second is a moment. The end arrives through the timer alone.
        let fast: @Sendable (Duration) async throws -> Void = { _ in try await Task.sleep(for: .milliseconds(2)) }
        let tally = Answering()
        var driver: CountdownDriver?
        await withCheckedContinuation { (done: CheckedContinuation<Void, Never>) in
            driver = CountdownDriver(seconds: 3, sleep: fast) {
                tally.end()
                done.resume()
            }
            driver?.receive(.onTop(false))
            driver?.receive(.onTop(true))
        }
        #expect(driver?.run.phase == .ended)
        #expect(tally.ended == 1)

        let held = Answering()
        let heldDriver = CountdownDriver(seconds: 3, sleep: fast) { held.end() }
        heldDriver.receive(.onTop(true))
        heldDriver.receive(.input)
        try? await Task.sleep(for: .milliseconds(60))
        #expect(held.ended == 0 && heldDriver.run.left == 3)

        let waited = Answering()
        let waiting = CountdownDriver(seconds: 3, sleep: fast) { waited.end() }
        try? await Task.sleep(for: .milliseconds(60))
        #expect(waited.ended == 0 && waiting.run.left == 3, "nothing counts before the sheet is first on top")
    }
}
