import ClientCache
import GitDashBinding
import SwiftUI

/// The left column while the source is Work trees: which tree, where the other two sources answer
/// which files. What it says and what its buttons do are the client's.
struct WorktreePane: View {
    let context: DetailsContext

    private var view: WorktreesView? {
        context.cache.worktrees.flatMap { $0.opening == context.details.number ? $0 : nil }
    }

    var body: some View {
        VStack(spacing: 0) {
            if let view {
                WorktreeActions(context: context, view: view)
                Divider()
                WorktreeBody(context: context, view: view)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                Spacer()
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        // Once for each opening: a read that failed is asked again by Retry, not by its own answer.
        .task(id: context.details.number) {
            if view?.loaded != true, view?.loading != true { context.act.send(.worktrees(.loadWorktrees)) }
        }
    }
}

private struct WorktreeActions: View {
    let context: DetailsContext
    let view: WorktreesView

    var body: some View {
        let free = context.cache.idle
        HStack(spacing: 10) {
            if view.loading || !free { ProgressView().controlSize(.small) }
            if let prune = view.words.prune {
                Button(prune) { context.act.send(.worktrees(.pruneWorktrees)) }
                    .disabled(!free)
                    .help(view.words.pruneHint)
                    .accessibilityIdentifier("worktrees.clear-stale")
            }
            Spacer(minLength: 0)
            Button("Add Work Tree…") { context.act.send(.worktrees(.askAddWorktree)) }
                .disabled(!free)
                .help(view.words.addHint)
                .accessibilityIdentifier("worktrees.add")
        }
        .buttonStyle(.link)
        .controlSize(.small)
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
    }
}

private struct WorktreeBody: View {
    let context: DetailsContext
    let view: WorktreesView

    var body: some View {
        if let error = view.error {
            ContentUnavailableView {
                Label(view.words.unreadable, systemImage: "exclamationmark.triangle")
                    .accessibilityIdentifier("worktrees.error")
            } description: {
                Text(error).textSelection(.enabled)
            } actions: {
                Button("Retry") { context.act.send(.worktrees(.loadWorktrees)) }
                    .disabled(view.loading)
                    .accessibilityIdentifier("worktrees.error-retry")
            }
        } else if !view.loaded {
            VStack(spacing: 8) {
                ProgressView().controlSize(.small)
                Text(view.words.listing).foregroundStyle(.secondary)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("worktrees.loading")
        } else if view.rows.isEmpty {
            ContentUnavailableView {
                Label(view.words.alone, systemImage: "arrow.triangle.branch")
            } description: {
                Text(view.words.aloneHint)
            }
            .accessibilityIdentifier("worktrees.single")
        } else {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    ForEach(view.rows, id: \.path) { row in
                        WorktreeLine(context: context, view: view, row: row)
                        Divider()
                    }
                }
            }
            .accessibilityElement(children: .contain)
            .accessibilityLabel("Work trees")
            .accessibilityIdentifier("worktrees.list")
        }
    }
}

private struct WorktreeLine: View {
    let context: DetailsContext
    let view: WorktreesView
    let row: WorktreeRow

    var body: some View {
        let free = context.cache.idle
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 6) {
                Text(row.branch)
                    .font(.callout.monospaced().weight(.medium))
                    .lineLimit(1)
                    .truncationMode(.tail)
                    .layoutPriority(1)
                    .help(row.branch)
                    .accessibilityIdentifier("worktrees.row-branch")
                if row.main {
                    WorktreeBadge(text: "original checkout", color: .secondary)
                        .help(view.words.mainHint)
                        .accessibilityIdentifier("worktrees.row-main")
                }
                if row.here {
                    WorktreeBadge(text: "you are here", color: .teal)
                        .accessibilityIdentifier("worktrees.row-here")
                }
                if let locked = row.lockedHint {
                    Image(systemName: "lock.fill")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .help(locked)
                        .accessibilityLabel(locked)
                        .accessibilityIdentifier("worktrees.row-locked")
                }
                if let stale = row.staleHint {
                    WorktreeBadge(text: "stale", color: .orange)
                        .help(stale)
                        .accessibilityIdentifier("worktrees.row-stale")
                }
                Spacer(minLength: 4)
                if let remove = row.removeHint {
                    Button("Remove…", role: .destructive) {
                        context.act.send(.worktrees(.askRemoveWorktree(path: row.path)))
                    }
                    .buttonStyle(.link)
                    .foregroundStyle(.red)
                    .controlSize(.small)
                    .disabled(!free)
                    .help(remove)
                    .accessibilityIdentifier("worktrees.row-remove")
                }
            }
            HStack(spacing: 6) {
                Button { Effects.reveal(row.path) } label: { Image(systemName: "folder") }
                    .buttonStyle(.borderless)
                    .help("Reveal in Finder")
                    .accessibilityLabel("Reveal in Finder")
                    .accessibilityIdentifier("worktrees.row-reveal")
                Text(row.path)
                    .font(.caption.monospaced())
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .help(row.path)
                    .accessibilityIdentifier("worktrees.row-path")
                if let outside = row.outsideFolder {
                    Spacer(minLength: 4)
                    Button("Add Its Folder") { context.actions.send(.catalog(.addFolder(path: outside))) }
                        .buttonStyle(.link)
                        .controlSize(.small)
                        .help(view.words.addFolderHint)
                        .accessibilityIdentifier("worktrees.row-add-folder")
                }
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 7)
        .background(row.here ? Color.accentColor.opacity(0.08) : .clear)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(row.branch)
    }
}

private struct WorktreeBadge: View {
    let text: String
    let color: Color

    var body: some View {
        Text(text)
            .font(.caption2.weight(.medium))
            .foregroundStyle(color)
            .padding(.horizontal, 6)
            .padding(.vertical, 1)
            .background(Capsule().fill(color.opacity(0.14)))
            .lineLimit(1)
            .fixedSize()
    }
}
