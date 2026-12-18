import ClientCache
import GitDashBinding
import SwiftUI

/// Every changed file's diff in one scroll, with the change list as its index. Colour only: no
/// side by side, no staging of single hunks. What the notes, the churn and the empty states say is
/// Rust's; the text of a patch is the engine's.
struct DiffPane: View {
    let context: DetailsContext

    var body: some View {
        let diffs = context.details.diffs
        VStack(spacing: 0) {
            title(diffs)
            Divider()
            content(diffs)
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Diff")
        .accessibilityIdentifier("changes.diff.pane")
    }

    private func title(_ diffs: DiffsView) -> some View {
        HStack(spacing: 6) {
            Text("Diff").font(.subheadline.weight(.semibold))
            if let files = context.cache.openDiffs, !files.isEmpty {
                Text(String(files.count)).font(.caption.monospacedDigit()).foregroundStyle(.secondary)
            }
            if !diffs.churn.isEmpty {
                Text(diffs.churn).font(.caption.monospacedDigit()).foregroundStyle(.secondary)
            }
            Spacer()
            if diffs.loading { ProgressView().controlSize(.small) }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
    }

    @ViewBuilder private func content(_ diffs: DiffsView) -> some View {
        if let files = context.cache.openDiffs {
            if files.isEmpty {
                ContentUnavailableView {
                    Label("No changes", systemImage: "doc")
                } description: {
                    Text(diffs.words.clean)
                }
                .accessibilityIdentifier("changes.diff.empty")
            } else {
                DiffScroll(context: context, files: files)
            }
        } else if diffs.loading {
            ContentUnavailableView {
                ProgressView().controlSize(.small)
                Text("Reading the diff…")
            }
            .accessibilityIdentifier("changes.diff.loading")
        } else {
            ContentUnavailableView {
                Label(diffs.words.failed, systemImage: "exclamationmark.triangle")
            } description: {
                Text(diffs.error ?? diffs.words.noReason)
                    .textSelection(.enabled)
            } actions: {
                Button("Retry") { context.send(.reloadDiffs) }
                    .accessibilityIdentifier("changes.diff.error-retry")
            }
            .accessibilityIdentifier("changes.diff.error")
        }
    }
}

private struct DiffScroll: View {
    let context: DetailsContext
    let files: [DiffFile]
    @State private var position = ScrollPosition()

    var body: some View {
        let diffs = context.details.diffs
        ScrollView(.vertical) {
            LazyVStack(alignment: .leading, spacing: 0) {
                ForEach(files) { file in
                    DiffSection(context: context, file: file, active: diffs.target == file.key)
                }
            }
        }
        .scrollPosition($position)
        .onChange(of: diffs.focusStamp) { _, _ in scroll(to: diffs.target) }
        .onAppear { scroll(to: diffs.target) }
        .accessibilityIdentifier("changes.diff.body")
    }

    /// Every section's height is known from its line count, so the offset of the one asked for is
    /// the sum of those above it, though a lazy stack has drawn none of them.
    private func scroll(to key: String?) {
        guard let key else { return }
        var offset: CGFloat = 0
        for file in files {
            if file.key == key {
                position.scrollTo(y: offset)
                return
            }
            offset += DiffSection.height(of: file)
        }
    }
}

private struct DiffSection: View {
    let context: DetailsContext
    let file: DiffFile
    let active: Bool

    static let headerHeight: CGFloat = 34
    private static let noteHeight: CGFloat = 38
    private static let cutHeight: CGFloat = 24

    static func height(of file: DiffFile) -> CGFloat {
        let body = file.words.note != nil
            ? noteHeight
            : DiffText.height(of: file) + (file.words.cut != nil ? cutHeight : 0)
        return headerHeight + body + 1
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            header
            if let note = file.words.note {
                Text(note)
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 12)
                    .frame(height: Self.noteHeight, alignment: .leading)
            } else {
                DiffText(file: file)
                    .frame(height: DiffText.height(of: file))
                if let cut = file.words.cut {
                    Text(cut).font(.caption).foregroundStyle(.secondary).padding(.horizontal, 12)
                        .frame(height: Self.cutHeight, alignment: .leading)
                }
            }
            Divider()
        }
        .frame(height: Self.height(of: file), alignment: .top)
    }

    private var header: some View {
        HStack(spacing: 8) {
            Text(file.file).font(.callout.monospaced()).lineLimit(1).truncationMode(.middle).help(file.file)
            if let help = file.words.stagedHelp {
                Text("staged")
                    .font(.caption)
                    .padding(.horizontal, 5)
                    .background(.green.opacity(0.2), in: Capsule())
                    .help(help)
                    .accessibilityIdentifier("changes.diff.staged-badge")
            }
            Spacer(minLength: 8)
            if !file.words.churn.isEmpty {
                Text(file.words.churn).font(.caption.monospacedDigit()).foregroundStyle(.secondary)
            }
            if context.details.source == .changes {
                Button("Edit working copy") { context.act.send(.openFile(.openFile(path: file.file))) }
                    .buttonStyle(.link)
                    .accessibilityIdentifier("changes.diff.edit")
            }
        }
        .padding(.horizontal, 12)
        .frame(height: Self.headerHeight)
        .background(active ? AnyShapeStyle(.tint.opacity(0.12)) : AnyShapeStyle(.quaternary.opacity(0.5)))
        .accessibilityElement(children: .contain)
        .accessibilityLabel(file.file)
        .accessibilityIdentifier("changes.diff.file-header")
    }
}
