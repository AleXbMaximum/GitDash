import ClientCache
import GitDashBinding
import SwiftUI

/// The expanded commit under its row: what it is, who made it, what it says and which files it
/// changed, or the words that stand in for it while it is read and when it could not be.
struct CommitPanel: View {
    let view: HistoryView?

    var body: some View {
        Group {
            if view == nil || view?.loading == true {
                HStack(spacing: 8) {
                    ProgressView().controlSize(.small)
                    Text(view?.loadingWords ?? "")
                }
                .foregroundStyle(.secondary)
                .accessibilityIdentifier("history.commit.loading")
            } else if let commit = view?.commit {
                CommitDetails(commit: commit)
            } else {
                Text(view?.unreadable ?? "")
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("history.commit.error")
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 12)
        .padding(.vertical, 10)
        .background(.quaternary.opacity(0.5))
        .overlay(alignment: .bottom) { Divider() }
        .accessibilityIdentifier("history.commit.panel")
    }
}

private struct CommitDetails: View {
    let commit: CommitView

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 10, verticalSpacing: 3) {
                meta("Commit", commit.sha, mono: true)
                if !commit.parents.isEmpty { meta("Parents", commit.parents, mono: true) }
                meta("Author", commit.author)
                if !commit.date.isEmpty { meta("Date", commit.date) }
            }
            Text(commit.message)
                .textSelection(.enabled)
                .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 8) {
                Text("Files").font(.subheadline.weight(.semibold))
                Text(String(commit.files.count)).foregroundStyle(.secondary).monospacedDigit()
                if !commit.churn.isEmpty { Text(commit.churn).foregroundStyle(.secondary).font(.caption) }
            }
            VStack(alignment: .leading, spacing: 2) {
                ForEach(Array(commit.tree.enumerated()), id: \.offset) { _, line in
                    if let file = line.file {
                        FileLine(file: commit.files[Int(file)], name: line.name)
                            .padding(.leading, CGFloat(line.depth) * 14 + 4)
                    } else {
                        Label(line.name, systemImage: "folder")
                            .labelStyle(.titleAndIcon)
                            .foregroundStyle(.secondary)
                            .padding(.leading, CGFloat(line.depth) * 14)
                    }
                }
            }
        }
        .font(.callout)
    }

    private func meta(_ key: String, _ value: String, mono: Bool = false) -> some View {
        GridRow {
            Text(key).foregroundStyle(.secondary).gridColumnAlignment(.trailing)
            Text(value)
                .font(mono ? .system(.callout, design: .monospaced) : .callout)
                .textSelection(.enabled)
        }
    }
}

private struct FileLine: View {
    let file: CommitFileRow
    let name: String

    var body: some View {
        HStack(spacing: 8) {
            Text(file.status)
                .font(.system(.caption, design: .monospaced).weight(.semibold))
                .foregroundStyle(ChangeTone.color(file.tone))
                .frame(minWidth: 22, alignment: .leading)
                .accessibilityLabel(file.label)
            Text(name).lineLimit(1).truncationMode(.middle).help(file.file)
            Text(file.label).foregroundStyle(.secondary).font(.caption)
            Spacer(minLength: 8)
            Text(file.churn).foregroundStyle(.secondary).font(.caption.monospacedDigit())
        }
        .accessibilityElement(children: .combine)
    }
}
