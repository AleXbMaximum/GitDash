import ClientCache
import GitDashBinding
import SwiftUI

/// The commit box under the changes list, drawn with the Changes source only. What a button's
/// help says, whether a commit can be made at all and the words of the amend and undo questions
/// are Rust's (`CommitFacts`); the draft is the cache's (`CommitDraft`).
struct CommitBox: View {
    let context: DetailsContext

    @FocusState private var focused: Bool

    private var draft: Binding<String> {
        Binding(get: { context.cache.commitDraft.message }, set: { value in
            context.cache.commitDraft.message = value
            context.act.send(.workingTree(.commitDraftChanged))
        })
    }

    private var message: String { context.cache.commitDraft.message }
    private var facts: CommitFacts? { context.cache.openChanges?.commit }
    private var tree: WorkingTreeView? { context.cache.workingTree }
    private var busy: Bool { !context.cache.idle || tree?.busy == true }
    private var blank: Bool { message.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
    private var canCommit: Bool { facts != nil && facts?.blocked == nil && !blank && !busy }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            field
            HStack(spacing: 6) {
                if !context.cache.idle { ProgressView().controlSize(.small) }
                Spacer()
                commit
                more
            }
        }
        .padding(10)
        .onAppear(perform: follow)
        .onChange(of: context.details.number) { _, _ in follow() }
        .onChange(of: tree?.committed) { _, _ in follow() }
        .background { shortcut }
        .accessibilityElement(children: .contain)
    }

    private var field: some View {
        TextField(text: draft, axis: .vertical) { Text("Commit message") }
            .textFieldStyle(.roundedBorder)
            .lineLimit(1...6)
            .focused($focused)
            .disabled(busy)
            // A non-empty draft owns the first bare Escape, and the draft itself stays.
            .onKeyPress(.escape) {
                guard focused, !message.isEmpty else { return .ignored }
                focused = false
                return .handled
            }
            .accessibilityLabel("Commit message")
            .accessibilityIdentifier("changes.commit.message")
    }

    private var commit: some View {
        Button("Commit") { send(.stagedElseAll) }
            .buttonStyle(.glassProminent)
            .disabled(!canCommit)
            .help(commitHelp)
            .accessibilityIdentifier("changes.commit.commit")
    }

    /// The accelerator commits from anywhere in the box; a bare Return stays a newline.
    private var shortcut: some View {
        Button("Commit") { if canCommit { send(.stagedElseAll) } }
            .keyboardShortcut(.return, modifiers: .command)
            .opacity(0)
            .frame(width: 0, height: 0)
            .accessibilityHidden(true)
            .accessibilityIdentifier("shell.command.commit")
    }

    private var more: some View {
        Menu {
            Button("Commit all changes") { send(.all) }
                .disabled(!canCommit)
                .help(facts?.allHelp ?? "")
                .accessibilityIdentifier("changes.commit.commit-all")
            Button("Amend last commit…") { send(.staged, amend: true) }
                .disabled(busy || facts?.amend == nil)
                .help(facts?.amendHelp ?? "")
                .accessibilityIdentifier("changes.commit.amend")
            Divider()
            Toggle("Sign-off trailer", isOn: Binding(
                get: { tree?.signoff ?? false },
                set: { context.act.send(.workingTree(.setSignoff(on: $0))) }
            ))
            .help(facts?.signoffHelp ?? "")
            .accessibilityIdentifier("changes.commit.signoff")
            Divider()
            Button("Undo last commit…", role: .destructive) {
                if let parent = facts?.undo?.parent {
                    context.act.send(.workingTree(.undoLastCommit(parent: parent)))
                }
            }
                .disabled(busy || facts?.undo == nil)
                .help(facts?.undoHelp ?? "")
                .accessibilityIdentifier("changes.commit.undo-last")
        } label: {
            Image(systemName: "chevron.down").accessibilityHidden(true)
        }
        .menuStyle(.borderlessButton)
        .menuIndicator(.hidden)
        .fixedSize()
        .help(facts?.moreHelp ?? "")
        .accessibilityLabel(facts?.moreHelp ?? "")
        .accessibilityIdentifier("changes.commit.more")
    }

    private var commitHelp: String {
        guard let facts else { return "" }
        if let blocked = facts.blocked { return blocked }
        if blank { return facts.messageFirst }
        return "\(facts.readyHelp) (⌘↩). \(facts.readyNote)"
    }

    private func send(_ scope: CommitScope, amend: Bool = false) {
        context.act.send(.workingTree(.commit(message: message, scope: scope, amend: amend)))
    }

    private func follow() {
        context.cache.commitDraft.follow(opening: context.details.number, committed: tree?.committed ?? 0)
    }
}
