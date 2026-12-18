import ClientCache
import GitDashBinding
import SwiftUI

/// The left column while the source is Stash: the entries, newest first, and the files of the one
/// picked. What the buttons do and what they say are the client's; picking an entry is what fills
/// the wide pane beside it.
struct StashPane: View {
    let context: DetailsContext

    private var view: StashesView? {
        context.cache.stashes.flatMap { $0.opening == context.details.number ? $0 : nil }
    }

    var body: some View {
        VStack(spacing: 0) {
            if let view {
                StashActions(context: context, view: view)
                Divider()
                StashBody(context: context, view: view)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                Spacer()
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        // Read only now: every entry costs an extra `stash show`. Once for each opening, because a
        // read that failed is asked again by Retry and not by its own answer.
        .task(id: context.details.number) {
            if view?.loaded != true, view?.loading != true { context.act.send(.stashes(.loadStashes)) }
        }
    }
}

/// Drop all and Stash changes, above the entries.
private struct StashActions: View {
    let context: DetailsContext
    let view: StashesView

    var body: some View {
        let free = context.cache.idle
        HStack(spacing: 10) {
            if !free { ProgressView().controlSize(.small) }
            Spacer(minLength: 0)
            if !view.rows.isEmpty, view.error == nil {
                Button("Drop All…", role: .destructive) { context.act.send(.stashes(.askDropAllStashes)) }
                    .foregroundStyle(.red)
                    .disabled(!free)
                    .help(view.words.dropAllHint)
                    .accessibilityIdentifier("stashes.drop-all")
            }
            Button("Stash Changes…") { context.act.send(.stashes(.askStashPush)) }
                .disabled(!view.canPush || !free)
                .help(view.words.pushHint)
                .accessibilityIdentifier("stashes.push")
        }
        .buttonStyle(.link)
        .controlSize(.small)
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
    }
}

private struct StashBody: View {
    let context: DetailsContext
    let view: StashesView

    var body: some View {
        if let error = view.error {
            ContentUnavailableView {
                Label(view.words.unreadable, systemImage: "exclamationmark.triangle")
                    .accessibilityIdentifier("stashes.error")
            } description: {
                Text(error).textSelection(.enabled)
            } actions: {
                Button("Retry") { context.act.send(.stashes(.loadStashes)) }
                    .disabled(view.loading)
                    .accessibilityIdentifier("stashes.error-retry")
            }
        } else if !view.loaded {
            VStack(spacing: 8) {
                ProgressView().controlSize(.small)
                Text(view.words.reading).foregroundStyle(.secondary)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("stashes.loading")
        } else if view.rows.isEmpty {
            ContentUnavailableView {
                Label(view.words.empty, systemImage: "tray")
            }
            .accessibilityIdentifier("stashes.empty")
        } else {
            StashEntries(context: context, view: view)
        }
    }
}

/// The entries as a list, and under it the files of the picked one.
private struct StashEntries: View {
    let context: DetailsContext
    let view: StashesView

    private var selected: StashRow? {
        view.rows.first { $0.sha == context.details.stash }
    }

    var body: some View {
        VStack(spacing: 0) {
            List(selection: Binding(
                get: { context.details.stash },
                set: { sha in if let sha { pick(sha) } }
            )) {
                ForEach(view.rows, id: \.sha) { row in
                    StashEntryRow(context: context, row: row)
                        .zoomed()
                        .tag(row.sha)
                }
            }
            .listStyle(.plain)
            .scrollContentBackground(.hidden)
            .unzoomed()
            .frame(minHeight: 90, idealHeight: 40 + 52 * CGFloat(min(view.rows.count, 4)))
            .accessibilityLabel("Stash entries")
            .accessibilityIdentifier("stashes.list")
            .onAppear(perform: pickNewest)
            .onChange(of: view.rows.first?.sha) { pickNewest() }
            if let selected {
                Divider()
                StashFiles(context: context, row: selected)
            }
        }
    }

    /// Opens on the newest entry rather than on a question: the pane beside the list would
    /// otherwise ask for the thing that is always picked first.
    private func pickNewest() {
        if context.details.stash == nil, let first = view.rows.first { pick(first.sha) }
    }

    /// The sha rather than the position, since dropping any entry renumbers every one below it.
    private func pick(_ sha: String) {
        if sha != context.details.stash { context.send(.showStash(sha: sha)) }
    }
}

private struct StashEntryRow: View {
    let context: DetailsContext
    let row: StashRow

    var body: some View {
        let free = context.cache.idle
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 8) {
                Text(row.reference).font(.caption.monospaced()).foregroundStyle(.secondary)
                Text(row.message).lineLimit(1).truncationMode(.tail).help(row.message)
                Spacer(minLength: 4)
                Text(row.date).font(.caption).foregroundStyle(.secondary).lineLimit(1).fixedSize()
            }
            HStack(spacing: 10) {
                Button("Apply") { move(.apply) }
                    .help(row.applyHint)
                    .accessibilityIdentifier("stashes.apply")
                Button("Pop") { move(.pop) }
                    .help(row.popHint)
                    .accessibilityIdentifier("stashes.pop")
                Button("Drop…", role: .destructive) { context.act.send(.stashes(.askDropStash(sha: row.sha))) }
                    .foregroundStyle(.red)
                    .help(row.dropHint)
                    .accessibilityIdentifier("stashes.drop")
                Spacer(minLength: 4)
                Text(row.filesSummary)
                    .font(.caption.monospaced())
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .help(row.filesHint)
            }
            .buttonStyle(.link)
            .controlSize(.small)
            .disabled(!free)
        }
        .padding(.vertical, 2)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel([row.reference, row.message, row.date, row.filesSummary].filter { !$0.isEmpty }.joined(separator: ", "))
        .accessibilityAction(named: "Apply") { if free { move(.apply) } }
        .accessibilityAction(named: "Pop") { if free { move(.pop) } }
        .accessibilityAction(named: "Drop…") { if free { context.act.send(.stashes(.askDropStash(sha: row.sha))) } }
    }

    private func move(_ action: StashMove) {
        context.act.send(.stashes(.moveStash(action: action, sha: row.sha)))
    }
}
