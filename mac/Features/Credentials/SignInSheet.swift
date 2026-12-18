import ClientCache
import GitDashBinding
import SwiftUI

/// Signing one account in, as the client describes it: a browser code, a client registration, or
/// a pasted token. A token lives in this view only while it is typed; sending it empties the
/// field, whether or not it is accepted.
struct SignInSheet: View {
    let view: SignInView
    let actions: WindowActions
    @State private var token = TokenEntry()
    @State private var typedClientId: String?
    @FocusState private var focus: Field?

    private enum Field { case clientId, token }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(view.title).font(.headline)
            if let done = view.done {
                Text(done).fixedSize(horizontal: false, vertical: true)
                HStack {
                    Spacer()
                    Button("Close", action: close)
                        .keyboardShortcut(.defaultAction)
                        .accessibilityIdentifier("credentials.done")
                        .background {
                            // Escape closes it as well; a button holds one shortcut only.
                            Button("Close", action: close)
                                .keyboardShortcut(.cancelAction)
                                .opacity(0)
                                .accessibilityHidden(true)
                        }
                }
            } else {
                form
            }
        }
        .padding(20)
        .frame(width: 460)
        .accessibilityIdentifier("credentials.dialog")
        .onAppear { focus = view.token != nil ? .token : view.registration != nil ? .clientId : nil }
    }

    @ViewBuilder private var form: some View {
        Text(view.lede)
            .foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)
        if let waiting = view.waiting {
            waitingCode(waiting)
        } else if let browser = view.browser {
            Button(browser.label) { send(.startBrowserSignIn) }
                .buttonStyle(.glassProminent)
                .disabled(!browser.enabled)
                .accessibilityIdentifier("credentials.device-flow")
        }
        if let registration = view.registration { registrationEntry(registration) }
        if let entry = view.token { tokenEntry(entry) }
        if let error = view.error {
            Label(error, systemImage: "exclamationmark.triangle.fill")
                .foregroundStyle(.red)
                .fixedSize(horizontal: false, vertical: true)
                .textSelection(.enabled)
                .accessibilityIdentifier("credentials.error")
        }
        HStack {
            Spacer()
            Button("Cancel", action: close)
                .keyboardShortcut(.cancelAction)
                .accessibilityIdentifier("credentials.cancel")
            if let entry = view.token {
                Button(entry.save, action: saveToken)
                    .keyboardShortcut(.defaultAction)
                    .disabled(!token.canSend || entry.verifying)
                    .accessibilityIdentifier("credentials.save-token")
            }
        }
    }

    private func waitingCode(_ waiting: WaitingView) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 4) {
                Text(waiting.prompt)
                Button(waiting.verificationUri) { send(.openVerificationPage) }
                    .buttonStyle(.link)
                    .accessibilityIdentifier("credentials.verification-link")
            }
            Text(waiting.userCode)
                .font(.system(.title, design: .monospaced).weight(.semibold))
                .textSelection(.enabled)
                .accessibilityLabel(waiting.prompt)
                .accessibilityValue(waiting.userCode)
                .accessibilityIdentifier("credentials.user-code")
            HStack(spacing: 6) {
                ProgressView().controlSize(.small)
                Text(waiting.note).foregroundStyle(.secondary)
            }
        }
    }

    private func registrationEntry(_ registration: RegistrationView) -> some View {
        let shown = Binding(
            get: { typedClientId ?? registration.initial },
            set: { typedClientId = $0 }
        )
        let empty = shown.wrappedValue.trimmingCharacters(in: .whitespaces).isEmpty
        let save = {
            guard !empty else { return }
            send(.saveClientRegistration(registration: shown.wrappedValue))
        }
        return VStack(alignment: .leading, spacing: 4) {
            Text(registration.label).font(.subheadline)
            PhraseText(phrase: registration.note, lead: (registration.register, { send(.openRegistrationPage) }))
                .foregroundStyle(.secondary)
                .font(.caption)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityIdentifier("credentials.register-app")
            HStack {
                TextField(text: shown, prompt: Text(registration.placeholder)) {
                    Text(registration.label)
                }
                .textFieldStyle(.roundedBorder)
                .autocorrectionDisabled()
                .disabled(registration.saving)
                .focused($focus, equals: .clientId)
                .onSubmit(save)
                .accessibilityLabel(registration.label)
                .accessibilityIdentifier("credentials.client-id")
                Button(registration.save, action: save)
                    .disabled(empty || registration.saving)
                    .accessibilityIdentifier("credentials.save-client")
            }
        }
    }

    private func tokenEntry(_ entry: TokenView) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(entry.label).font(.subheadline)
            if let create = entry.create {
                Button(create) { send(.openTokenPage) }
                    .accessibilityIdentifier("credentials.open-token-page")
            }
            SecureField(text: $token.text, prompt: Text(entry.placeholder)) {
                Text(entry.label)
            }
            .textFieldStyle(.roundedBorder)
            .autocorrectionDisabled()
            .disabled(entry.verifying)
            .focused($focus, equals: .token)
            .onSubmit(saveToken)
            .accessibilityLabel(entry.label)
            .accessibilityIdentifier("credentials.token-field")
            PhraseText(phrase: entry.note)
                .font(.caption)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        }
    }

    private func saveToken() {
        guard let typed = token.take() else { return }
        send(.saveToken(token: typed))
    }

    private func close() { send(.closeSignIn) }

    private func send(_ intent: CredentialsIntent) {
        actions.send(.credentials(intent))
    }
}

extension View {
    /// The sign-in, over whatever else is on screen. A sheet can only be presented from the one
    /// below it, so each place that can be the top one asks for it with `isTop`.
    func signInSheet(_ view: SignInView?, actions: WindowActions, isTop: Bool) -> some View {
        sheet(item: Binding(
            get: { isTop ? view.map(OpenSignIn.init) : nil },
            set: { _ in }
        )) { open in
            SignInSheet(view: open.view, actions: actions)
                .zoomed()
                .preferredColorScheme(.dark)
        }
    }
}

/// The sign-in told apart by its title, so that one opened for another account is a new sheet.
struct OpenSignIn: Identifiable {
    let view: SignInView
    var id: String { view.title }
}
