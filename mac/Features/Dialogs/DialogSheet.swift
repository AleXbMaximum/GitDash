import GitDashBinding
import ClientCache
import SwiftUI

/// A dialog the client wrote: its words and what an answer does are the client's.
struct DialogSheet: View {
    let dialog: DialogView
    let actions: WindowActions
    @State private var texts: [String] = []
    @State private var answers = DialogAnswers()
    @State private var countdown: CountdownDriver?
    @FocusState private var dismissFocused: Bool

    var body: some View {
        Group {
            switch dialog.content {
            case .prompt(let prompt):
                promptView(prompt)
            case .confirm(let confirmation):
                confirmView(confirmation) { Text(confirmation.message).fixedSize(horizontal: false, vertical: true) }
            case .plan(let plan):
                confirmView(plan.asked) { PlanBody(plan: plan) }
            case .publishProject:
                if let view = actions.cache.publishProject {
                    PublishProjectSheet(view: view, actions: actions, close: cancel)
                }
            case .gitLog(let words):
                GitLogBody(words: words, cache: actions.cache, actions: actions, close: cancel)
            case .trust(let question):
                TrustBody(question: question, ready: dialog.ready, answer: { answer(choice: 0) }, close: cancel)
            case .discard(let discard):
                DiscardDialogView(view: discard, ready: dialog.ready, answer: { answer(choice: $0) }, cancel: cancel)
            }
        }
        .padding(20)
        .frame(width: Self.width(of: dialog.content))
        .signInSheet(actions.cache.signIn, actions: actions, isTop: true)
        .accessibilityIdentifier(surfaces.dialog ?? "")
        .watchingCountdown(countdown)
        .onAppear(perform: startCountdown)
        .onChange(of: dialog.countdown == nil || !dialog.ready) { _, taken in
            if taken { countdown?.receive(.revoked) }
        }
        .onDisappear {
            countdown?.stop()
            if !answered { actions.send(.window(.closeDialog(number: dialog.number, attempt: dialog.attempt))) }
        }
    }

    private func promptView(_ prompt: Prompt) -> some View {
        let missing = prompt.fields.indices.contains { index in
            prompt.fields[index].required && text(index).trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        }
        let primary = dialog.defaultChoice.map(Int.init)
        return VStack(alignment: .leading, spacing: 12) {
            Text(prompt.title).font(.headline)
            if !prompt.message.isEmpty { Text(prompt.message).fixedSize(horizontal: false, vertical: true) }
            ForEach(Array(prompt.fields.enumerated()), id: \.offset) { index, field in
                TextField(text: binding(index), prompt: Text(field.placeholder)) {
                    Text(field.label ?? prompt.title)
                }
                .textFieldStyle(.roundedBorder)
                .onSubmit { if let primary, !missing, dialog.ready { answer(choice: primary) } }
                .accessibilityLabel(field.label ?? prompt.title)
                .accessibilityIdentifier(surfaces.fields[safe: index] ?? "shell.dialog.prompt-field")
            }
            GlassEffectContainer(spacing: 8) {
                HStack {
                    Spacer()
                    Button("Cancel", action: cancel)
                        .buttonStyle(.glass)
                        .keyboardShortcut(.cancelAction)
                        .accessibilityIdentifier(surfaces.dismiss ?? "shell.dialog.prompt-cancel")
                    ForEach(Array(prompt.actions.enumerated()), id: \.offset) { index, action in
                        promptButton(action, index: index, primary: index == primary, missing: missing)
                    }
                }
            }
        }
        .onAppear { texts = prompt.fields.map(\.initial) }
        .accessibilityIdentifier("shell.dialog.prompt")
    }

    private func confirmView(
        _ confirmation: Confirmation,
        @ViewBuilder body: () -> some View
    ) -> some View {
        let chosen = dialog.defaultChoice.map(Int.init)
        return VStack(alignment: .leading, spacing: 12) {
            Text(confirmation.title).font(.headline)
            body()
            if let spec = dialog.countdown, dialog.ready, let countdown {
                CountdownText(countdown: spec, driver: countdown)
                    .accessibilityIdentifier(
                        spec.then == .act
                            ? surfaces.starts ?? "shell.dialog.countdown-start"
                            : surfaces.closes ?? "shell.dialog.countdown-close"
                    )
            }
            // Peer destinations with long names stack rather than cut one another short.
            GlassEffectContainer(spacing: 8) {
                ViewThatFits(in: .horizontal) {
                    HStack {
                        Spacer()
                        confirmationButtons(confirmation, chosen: chosen)
                    }
                    VStack(alignment: .trailing) {
                        confirmationButtons(confirmation, chosen: chosen)
                    }
                    .frame(maxWidth: .infinity, alignment: .trailing)
                }
            }
        }
        // With nothing safe to press by default, the way out holds the focus, never an action.
        .onAppear { dismissFocused = chosen == nil }
        .accessibilityIdentifier("shell.dialog.confirm")
    }

    @ViewBuilder
    private func confirmationButtons(_ confirmation: Confirmation, chosen: Int?) -> some View {
        Button(confirmation.dismiss, action: cancel)
            .buttonStyle(.glass)
            .keyboardShortcut(.cancelAction)
            .focused($dismissFocused)
            .accessibilityIdentifier("shell.dialog.confirm-dismiss")
        ForEach(Array(confirmation.actions.enumerated()), id: \.offset) { index, action in
            choiceButton(action, index: index, chosen: index == chosen)
        }
    }

    @ViewBuilder
    private func choiceButton(_ action: Choice, index: Int, chosen: Bool) -> some View {
        let shortcut: KeyboardShortcut? = chosen ? .defaultAction : nil
        let seconds = chosen && dialog.ready && dialog.countdown?.then == .act ? countdown : nil
        let button = Button(role: action.danger ? .destructive : nil) {
            answer(choice: index)
        } label: {
            HStack(spacing: 6) {
                ActionLabel(text: action.label, danger: action.danger)
                if let left = seconds?.shown {
                    Text(String(left))
                        .font(.caption.monospacedDigit())
                        .padding(.horizontal, 5)
                        .background(.white.opacity(0.25), in: Capsule())
                        .accessibilityIdentifier("shell.dialog.countdown-chip")
                }
            }
        }
        .keyboardShortcut(shortcut)
        .disabled(!dialog.ready)
        .accessibilityIdentifier(surfaces.actions[safe: index] ?? "shell.dialog.confirm-action")

        if chosen && !action.danger {
            button.buttonStyle(.glassProminent)
        } else {
            button.buttonStyle(.glass)
        }
    }

    @ViewBuilder
    private func promptButton(
        _ action: PromptAction,
        index: Int,
        primary: Bool,
        missing: Bool
    ) -> some View {
        let shortcut: KeyboardShortcut? = primary ? .defaultAction : nil
        let identifier = surfaces.actions[safe: index]
            ?? (primary ? "shell.dialog.prompt-submit" : "shell.dialog.prompt-secondary")
        let button = Button(action.label) { answer(choice: index) }
            .keyboardShortcut(shortcut)
            .disabled(missing || action.disabled || !dialog.ready)
            .help(action.hint ?? "")
            .accessibilityIdentifier(identifier)

        if primary {
            button.buttonStyle(.glassProminent)
        } else {
            button.buttonStyle(.glass)
        }
    }

    private static func width(of content: DialogContent) -> CGFloat {
        switch content {
        case .publishProject: PublishProjectSheet.width
        case .plan, .discard: 560
        case .gitLog: 640
        case .trust: 480
        case .prompt, .confirm: 440
        }
    }

    private var surfaces: DialogSurfaces { .of(dialog) }

    private var answered: Bool { answers.gave(number: dialog.number, attempt: dialog.attempt) }

    private func text(_ index: Int) -> String {
        texts.indices.contains(index) ? texts[index] : ""
    }

    private func binding(_ index: Int) -> Binding<String> {
        Binding(
            get: { text(index) },
            set: { value in
                if texts.indices.contains(index) { texts[index] = value }
            }
        )
    }

    /// The seconds a countdown runs, if the client gave this dialog one it can end: a default
    /// action to press, or nothing to press and so a report to close.
    private func startCountdown() {
        guard countdown == nil, let spec = dialog.countdown, dialog.ready else { return }
        let ending: (@MainActor @Sendable () -> Void)?
        switch spec.then {
        case .act: ending = pressing(dialog.defaultChoice.map(Int.init))
        case .close: ending = closing()
        }
        guard let ending else { return }
        countdown = CountdownDriver(seconds: spec.seconds, ending: ending)
    }

    private func pressing(_ choice: Int?) -> (@MainActor @Sendable () -> Void)? {
        guard let choice else { return nil }
        return { answer(choice: choice) }
    }

    private func closing() -> @MainActor @Sendable () -> Void {
        { cancel() }
    }

    private func answer(choice: Int) {
        guard answers.take(number: dialog.number, attempt: dialog.attempt) else { return }
        countdown?.receive(.revoked)
        actions.send(.window(.answerDialog(number: dialog.number, attempt: dialog.attempt, texts: texts, choice: UInt32(choice))))
    }

    private func cancel() {
        countdown?.receive(.revoked)
        actions.send(.window(.closeDialog(number: dialog.number, attempt: dialog.attempt)))
    }
}
