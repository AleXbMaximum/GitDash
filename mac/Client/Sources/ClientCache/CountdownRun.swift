import Observation

/// The seconds a dialog has left before it acts or closes by itself, and whether it may count.
///
/// It starts when the dialog is on top for the first time, not when it is created: a sheet becomes
/// key only after its opening animation. From then on, anything that takes the user's eyes or
/// hands off the dialog holds it for good: input, the dialog no longer being on top, a dialog
/// above it, or the client taking the countdown back. A held countdown never acts.
public struct CountdownRun: Equatable, Sendable {
    public enum Phase: Equatable, Sendable {
        /// Created, not on top yet.
        case waiting
        case running
        case held
        case ended
    }

    public enum Event: Equatable, Sendable {
        /// Whether the sheet is the key window of the active app, visible, with nothing above it.
        case onTop(Bool)
        /// Another dialog opened above it.
        case covered
        /// A key, click or scroll.
        case input
        /// The client no longer offers it, or the user answered.
        case revoked
    }

    public private(set) var phase = Phase.waiting
    public private(set) var left: UInt32

    public init(seconds: UInt32) {
        left = seconds
    }

    /// Whether the seconds are being counted down in front of the user.
    public var counting: Bool { phase == .running }

    public var held: Bool { phase == .held }

    public mutating func receive(_ event: Event) {
        switch (phase, event) {
        case (.waiting, .onTop(true)):
            phase = .running
        case (.running, .onTop(false)):
            phase = .held
        case (.waiting, .covered), (.running, .covered),
             (.waiting, .input), (.running, .input),
             (.waiting, .revoked), (.running, .revoked):
            phase = .held
        case (.waiting, .onTop(false)), (.running, .onTop(true)),
             (.held, _), (.ended, _):
            break
        }
    }

    /// One second passed. True exactly once, when the countdown has run out unheld.
    public mutating func tick() -> Bool {
        guard phase == .running, left > 0 else { return false }
        left -= 1
        guard left == 0 else { return false }
        phase = .ended
        return true
    }
}

/// Runs one `CountdownRun` against a clock and calls `ending` once if it runs out.
@MainActor
@Observable
public final class CountdownDriver {
    public private(set) var run: CountdownRun
    /// The seconds to draw, or nothing. It follows `run`, except that a press of the mouse keeps
    /// the last number until `settle`: taking it away moves the dialog's buttons, and the one
    /// being pressed would no longer be under the pointer when it comes up.
    public private(set) var shown: UInt32?
    @ObservationIgnored private let ending: @MainActor () -> Void
    @ObservationIgnored private let sleep: @Sendable (Duration) async throws -> Void
    @ObservationIgnored private var timer: Task<Void, Never>?
    /// Asked before every second counts, and so before the end acts: whether the dialog is
    /// still on top right now, whatever the notifications said.
    @ObservationIgnored public var verifyOnTop: (@MainActor () -> Bool)?

    public init(
        seconds: UInt32,
        sleep: @escaping @Sendable (Duration) async throws -> Void = { try await Task.sleep(for: $0) },
        ending: @escaping @MainActor () -> Void
    ) {
        run = CountdownRun(seconds: seconds)
        self.sleep = sleep
        self.ending = ending
    }

    public func receive(_ event: CountdownRun.Event, pressing: Bool = false) {
        let before = run.phase
        run.receive(event)
        guard run.phase != before else { return }
        if !pressing { settle() }
        switch run.phase {
        case .running: startTimer()
        case .held, .ended, .waiting: stop()
        }
    }

    /// One second passed. Public for the timer; the end comes once.
    public func second() {
        guard run.phase == .running else { return }
        if let verifyOnTop, !verifyOnTop() {
            receive(.onTop(false))
            return
        }
        let ended = run.tick()
        settle()
        if ended {
            stop()
            ending()
        }
    }

    /// Draw what is true now.
    public func settle() {
        shown = run.counting ? run.left : nil
    }

    public func stop() {
        timer?.cancel()
        timer = nil
    }

    private func startTimer() {
        let sleep = sleep
        timer = Task { [weak self] in
            while !Task.isCancelled {
                do { try await sleep(.seconds(1)) } catch { return }
                if Task.isCancelled { return }
                guard let self else { return }
                second()
                if run.phase != .running { return }
            }
        }
    }
}
