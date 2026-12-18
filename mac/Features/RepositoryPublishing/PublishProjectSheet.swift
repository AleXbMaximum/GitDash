import ClientCache
import GitDashBinding
import SwiftUI

/// The Publish local project wizard. The draft is the client's and outlives this sheet; what is
/// drawn here is the view it describes, and what is typed goes back one line at a time.
struct PublishProjectSheet: View {
    let view: PublishProjectView
    let actions: WindowActions
    let close: () -> Void
    @State private var contentHeight: CGFloat = 0

    static let width: CGFloat = 640
    private static let tallest: CGFloat = 440
    /// A scroll view clips at its edge, where a field draws its border and its focus ring.
    private static let focusRing: CGFloat = 4

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(view.title).font(.headline)
            ScrollView {
                content
                    .padding(.horizontal, Self.focusRing)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { contentHeight = $0 }
            }
            .frame(height: min(max(contentHeight, 1), Self.tallest))
            .padding(.horizontal, -Self.focusRing)
            buttons
        }
    }

    private var content: some View {
        VStack(alignment: .leading, spacing: 12) {
            if let target = view.target {
                summary(target)
            } else if let chooser = view.chooser {
                chooserField(chooser)
            }
            if let empty = view.chooser?.empty {
                Text(empty).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
            if let configure = view.configure {
                destination(configure)
                if configure.destination == .providedRemoteUrl {
                    remoteUrl(configure.remoteUrl)
                } else {
                    GitHubFieldsView(github: configure.github, busy: view.busy, actions: actions)
                }
            }
            if let progress = view.progress {
                HStack(spacing: 6) {
                    ProgressView().controlSize(.small)
                    Text(progress)
                }
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("publishing.project.progress")
            }
            if let hosted = view.hosted { receipt(hosted) }
            if let issue = view.issue { creationIssue(issue) }
            if let error = view.error {
                Label(error, systemImage: "exclamationmark.triangle.fill")
                    .foregroundStyle(.red)
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("publishing.project.error")
            }
            if let warning = view.warning {
                Text(warning).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
            if let success = view.success {
                Label(success, systemImage: "checkmark.circle.fill")
                    .foregroundStyle(.green)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private func summary(_ target: PublishTarget) -> some View {
        Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 16, verticalSpacing: 6) {
            GridRow {
                Text("Path").foregroundStyle(.secondary)
                Text(target.path).lineLimit(2).truncationMode(.middle).help(target.path)
            }
            GridRow {
                Text("Branch").foregroundStyle(.secondary)
                Text(target.branch)
            }
            GridRow {
                Text("HEAD").foregroundStyle(.secondary)
                Text(target.headOid).font(.body.monospaced())
            }
            GridRow {
                Text("Remote name").foregroundStyle(.secondary)
                Text(view.remoteName).font(.body.monospaced())
            }
        }
        .textSelection(.enabled)
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.bottom, 6)
        .overlay(alignment: .bottom) { Divider() }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("publishing.project.summary")
    }

    private func chooserField(_ chooser: RepositoryChooser) -> some View {
        Picker("Local repository", selection: Binding(
            get: { "" },
            set: { if !$0.isEmpty { actions.send(.publishing(.choosePublishRepository(path: $0))) } }
        )) {
            Text(chooser.placeholder).tag("")
            ForEach(chooser.choices, id: \.path) { choice in
                Text(choice.label).tag(choice.path)
            }
        }
        .pickerStyle(.menu)
        .disabled(chooser.choices.isEmpty)
        .accessibilityIdentifier("publishing.project.repository")
    }

    private func destination(_ configure: Configure) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("Remote destination").font(.subheadline).foregroundStyle(.secondary)
            Picker("Remote destination", selection: Binding(
                get: { configure.destination },
                set: { actions.send(.publishing(.setPublishDestination(destination: $0))) }
            )) {
                Text("Empty remote URL")
                    .tag(Destination.providedRemoteUrl)
                    .accessibilityIdentifier("publishing.project.destination-url")
                PhraseText(phrase: configure.githubChoice)
                    .tag(Destination.githubCli)
                    .accessibilityIdentifier("publishing.project.destination-github")
            }
            .pickerStyle(.radioGroup)
            .labelsHidden()
            .disabled(view.busy)
        }
    }

    private func remoteUrl(_ field: RemoteUrlField) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(field.label).font(.subheadline).foregroundStyle(.secondary)
            DraftField(
                value: field.value,
                placeholder: field.placeholder,
                label: field.label,
                disabled: view.busy,
                focused: true
            ) { actions.send(.publishing(.setPublishText(field: .remoteUrl, value: $0))) }
            .accessibilityIdentifier("publishing.project.remote-url")
            Text(field.help).font(.caption).foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        }
    }

    private func receipt(_ hosted: HostedSummary) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(hosted.heading).fontWeight(.semibold)
            Text(hosted.location)
            Text(hosted.remoteUrl).font(.body.monospaced())
            Text(hosted.visibility).foregroundStyle(.secondary)
        }
        .textSelection(.enabled)
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 6).fill(.quaternary))
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("publishing.project.receipt")
    }

    private func creationIssue(_ issue: IssueView) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(issue.heading).fontWeight(.semibold)
            Text(issue.message)
            if let inspect = issue.inspect {
                HStack(spacing: 4) {
                    Text("Inspect:")
                    Text(inspect).font(.body.monospaced())
                }
            }
            Text(issue.advice)
        }
        .textSelection(.enabled)
        .fixedSize(horizontal: false, vertical: true)
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 6).fill(Color.red.opacity(0.1)))
        .accessibilityIdentifier("publishing.project.creation-issue")
    }

    private var buttons: some View {
        HStack {
            Spacer()
            Button(view.dismiss, action: close)
                .keyboardShortcut(.cancelAction)
                .disabled(view.busy)
                .accessibilityIdentifier("publishing.project.cancel")
            ForEach(Array(view.actions.enumerated()), id: \.offset) { _, action in
                actionButton(action)
            }
        }
    }

    /// Return presses the primary action only where no line is being typed: a half-written owner
    /// or address must not be able to create a hosted repository by a stray Return.
    private func actionButton(_ action: PublishAction) -> some View {
        let shortcut: KeyboardShortcut? = action.primary && view.configure == nil ? .defaultAction : nil
        return Button(action.label) { actions.send(.publishing(.pressPublishAction(act: action.act))) }
            .buttonStyle(.glassProminent, when: action.primary)
            .keyboardShortcut(shortcut)
            .disabled(!action.enabled)
            .accessibilityIdentifier(surface(of: action))
    }

    /// Retry is the same act as the first publish, told apart by the setup no longer showing.
    private func surface(of action: PublishAction) -> String {
        switch action.act {
        case .publish: view.configure != nil ? "publishing.project.publish" : "publishing.project.retry"
        case .reset: view.success != nil ? "publishing.project.publish-another" : "publishing.project.start-over"
        case .acknowledge: "publishing.project.return-to-setup"
        }
    }
}

private extension View {
    @ViewBuilder func buttonStyle(_ style: GlassProminentButtonStyle, when condition: Bool) -> some View {
        if condition { buttonStyle(style) } else { buttonStyle(.glass) }
    }
}

/// The GitHub route: where the repository goes, and whether `gh` can create it.
private struct GitHubFieldsView: View {
    let github: GitHubFields
    let busy: Bool
    let actions: WindowActions

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Grid(alignment: .topLeading, horizontalSpacing: 12, verticalSpacing: 10) {
                GridRow {
                    text("GitHub host", .host, github.host, "publishing.project.host")
                    text("Owner or organization", .owner, github.owner, "publishing.project.owner")
                }
                GridRow {
                    text("Repository name", .name, github.name, "publishing.project.name")
                    labeled("Visibility") {
                        Picker("Visibility", selection: Binding(
                            get: { github.visibility },
                            set: { actions.send(.publishing(.setPublishVisibility(visibility: $0))) }
                        )) {
                            Text("Private").tag(RepositoryVisibility.private)
                            Text("Public").tag(RepositoryVisibility.public)
                        }
                        .labelsHidden()
                        .pickerStyle(.segmented)
                        .disabled(busy)
                        .accessibilityIdentifier("publishing.project.visibility")
                    }
                }
                GridRow {
                    text("Description (optional)", .description, github.description, "publishing.project.description")
                        .gridCellColumns(2)
                }
                GridRow {
                    labeled("Clone transport") {
                        Picker("Clone transport", selection: Binding(
                            get: { github.transport },
                            set: { actions.send(.publishing(.setPublishTransport(transport: $0))) }
                        )) {
                            Text("SSH").tag(CloneTransport.ssh)
                            Text("HTTPS").tag(CloneTransport.https)
                        }
                        .labelsHidden()
                        .pickerStyle(.segmented)
                        .disabled(busy)
                        .accessibilityIdentifier("publishing.project.transport")
                    }
                    VStack(alignment: .leading, spacing: 4) {
                        Button(github.check.label) { actions.send(.publishing(.checkPublishAccount)) }
                            .disabled(!github.check.enabled)
                            .accessibilityIdentifier("publishing.project.check-gh")
                        if let probe = github.probe {
                            Label(probe.text, systemImage: probe.ok ? "checkmark.circle.fill" : "xmark.octagon.fill")
                                .foregroundStyle(probe.ok ? .green : .red)
                                .font(.caption)
                                .textSelection(.enabled)
                                .fixedSize(horizontal: false, vertical: true)
                                .accessibilityIdentifier("publishing.project.gh-status")
                        }
                    }
                }
            }
            PhraseText(phrase: github.note)
                .font(.caption)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        }
    }

    private func text(_ label: String, _ field: PublishField, _ value: String, _ surface: String) -> some View {
        labeled(label) {
            DraftField(value: value, placeholder: "", label: label, disabled: busy, focused: false) {
                actions.send(.publishing(.setPublishText(field: field, value: $0)))
            }
            .accessibilityIdentifier(surface)
        }
    }

    private func labeled(_ label: String, @ViewBuilder _ field: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(label).font(.caption).foregroundStyle(.secondary)
            field()
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// A line of the draft: what is typed shows at once and goes to the client; the client's copy
/// replaces it only when it was not typed here.
private struct DraftField: View {
    let value: String
    let placeholder: String
    let label: String
    let disabled: Bool
    let focused: Bool
    let send: (String) -> Void
    @State private var line = EchoedText()
    @FocusState private var focus: Bool

    var body: some View {
        TextField(text: Binding(
            get: { line.text },
            set: { if line.typed($0) { send($0) } }
        ), prompt: Text(placeholder)) {
            Text(label)
        }
        .textFieldStyle(.roundedBorder)
        .autocorrectionDisabled()
        .disabled(disabled)
        .focused($focus)
        .accessibilityLabel(label)
        .onChange(of: value, initial: true) { _, arrived in line.arrived(arrived) }
        .onAppear { focus = focused }
    }
}
