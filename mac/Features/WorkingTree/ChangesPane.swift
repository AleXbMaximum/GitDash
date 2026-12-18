import ClientCache
import GitDashBinding
import SwiftUI

/// The left column's list of changed files while the source is Changes: conflicts, staged and
/// unstaged, each a folder tree. What is listed, in which section and what every act names is
/// Rust's (`gitdash_rules::change::list`); the commit box under this view is `CommitBox`.
struct ChangesPane: View {
    let context: DetailsContext

    var body: some View {
        VStack(spacing: 0) {
            RecoveryInventory(context: context)
            if let list = context.cache.openChanges, !list.sections.isEmpty {
                ChangeTable(context: context, list: list)
            } else {
                clean
            }
        }
        .onAppear { context.act.send(.workingTree(.loadDiscardRecoveries)) }
    }

    private var clean: some View {
        VStack(spacing: 6) {
            Image(systemName: "checkmark.seal").font(.title2).foregroundStyle(.green)
            Text("Working tree clean").foregroundStyle(.secondary)
            if let note = context.details.nothingLeft {
                Text(note).font(.caption).foregroundStyle(.secondary).multilineTextAlignment(.center)
            }
        }
        .padding()
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("changes.clean")
    }
}

/// The rows, drawn only as far as they scroll. Choosing a file row asks the client to bring that
/// file's diff into view, and the diff the client is showing is what is chosen here.
private struct ChangeTable: View {
    let context: DetailsContext
    let list: ChangeList

    var body: some View {
        let lines = ChangeLine.flatten(list)
        let busy = !context.cache.idle || (context.cache.workingTree?.busy ?? false)
        let scale = Zoom.shared.scale
        List(lines, selection: selection) { line in
            ChangeLineView(context: context, line: line, busy: busy, focus: focus)
                .zoomed()
                .selectionDisabled(line.key == nil)
                .listRowInsets(EdgeInsets(top: scale, leading: 8 * scale, bottom: scale, trailing: 8 * scale))
                .listRowSeparator(.hidden)
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .environment(\.defaultMinListRowHeight, 22 * scale)
        .unzoomed()
        .accessibilityLabel(context.details.frame.accessibleName)
    }

    private var selection: Binding<String?> {
        Binding(
            get: { context.details.diffs.target },
            set: { key in
                guard let key, key != context.details.diffs.target, list.keys.contains(key) else { return }
                context.send(.focusDiff(key: key))
            }
        )
    }

    /// A second press on the file already chosen brings its diff into view again.
    private func focus(_ key: String) {
        context.send(.focusDiff(key: key))
    }
}

private struct ChangeLineView: View {
    let context: DetailsContext
    let line: ChangeLine
    let busy: Bool
    let focus: (String) -> Void

    var body: some View {
        switch line.content {
        case .section(let title, let count, let action, let note, let kind):
            SectionHeader(context: context, line: line, title: title, count: count, action: action, note: note, kind: kind, busy: busy)
        case .folder(let folder):
            FolderRow(context: context, line: line, folder: folder, busy: busy)
        case .file(let row):
            FileRow(context: context, line: line, row: row, busy: busy, focus: focus)
        }
    }
}

private struct SectionHeader: View {
    let context: DetailsContext
    let line: ChangeLine
    let title: String
    let count: UInt32
    let action: UInt32
    let note: String?
    let kind: SectionKind
    let busy: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 6) {
                Text(title).font(.subheadline.weight(.semibold))
                Text(String(count)).font(.caption.monospacedDigit()).foregroundStyle(.secondary)
                Spacer()
                Button("\(line.verb) all") {
                    context.act.send(.workingTree(.applyChange(action: action, discard: false)))
                }
                .buttonStyle(.link)
                .disabled(busy)
                .accessibilityIdentifier("changes.section-act-all")
            }
            if let note {
                Text(note).font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(.top, 6)
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.isHeader)
        .accessibilityLabel(title)
        .accessibilityIdentifier(kind.surface)
    }
}

private struct FolderRow: View {
    let context: DetailsContext
    let line: ChangeLine
    let folder: ChangeFolder
    let busy: Bool

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: "folder").foregroundStyle(.secondary).font(.caption)
            Text(folder.name).lineLimit(1).truncationMode(.middle)
            Spacer(minLength: 0)
        }
        .padding(.leading, CGFloat(line.depth) * 14)
        .help(folder.path)
        .contextMenu { menu }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(folder.path) directory")
        .accessibilityAction(named: "\(line.verb) Tree") { actOnTree() }
        .accessibilityIdentifier("changes.dir-row")
    }

    @ViewBuilder private var menu: some View {
        OpenInEditor(context: context, path: folder.path)
            .accessibilityIdentifier("changes.menu.dir-open")
        Divider()
        Button("\(line.verb) Tree", action: actOnTree)
            .disabled(busy)
            .help(folder.actTitle)
            .accessibilityIdentifier("changes.menu.dir-act")
        if line.discardable {
            Divider()
            Button("Discard tree changes…", role: .destructive) {
                context.act.send(.workingTree(.applyChange(action: folder.action, discard: true)))
            }
            .disabled(busy)
            .accessibilityIdentifier("changes.menu.dir-discard")
        }
    }

    private func actOnTree() {
        context.act.send(.workingTree(.applyChange(action: folder.action, discard: false)))
    }
}

private struct FileRow: View {
    let context: DetailsContext
    let line: ChangeLine
    let row: ChangeRow
    let busy: Bool
    let focus: (String) -> Void

    var body: some View {
        HStack(spacing: 6) {
            Button(action: act) {
                Image(systemName: line.staged ? "minus.circle" : "plus.circle")
            }
            .buttonStyle(.borderless)
            .disabled(busy)
            .help(row.actTitle)
            .accessibilityIdentifier("changes.row-act")
            Text(row.badge)
                .font(.caption.monospaced().weight(.semibold))
                .foregroundStyle(ChangeTone.color(row.tone))
                .frame(width: 14)
            Text(row.name).lineLimit(1).truncationMode(.middle)
            Text(row.label)
                .font(.caption)
                .foregroundStyle(.secondary)
                .lineLimit(1)
                .layoutPriority(-1)
            Spacer(minLength: 0)
        }
        .padding(.leading, CGFloat(line.depth) * 14)
        .contentShape(Rectangle())
        .onTapGesture {
            if context.details.diffs.target == row.key { focus(row.key) }
        }
        .help(row.title)
        .contextMenu { menu }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(row.name), \(row.label)")
        .accessibilityHint(row.title)
        .accessibilityAction(named: row.actTitle) { act() }
        .accessibilityAction(named: editTitle) { edit() }
        .accessibilityIdentifier("changes.row")
    }

    private var editTitle: String { line.staged ? "Edit working copy" : "Edit in GitDash" }

    @ViewBuilder private var menu: some View {
        Button(editTitle, action: edit)
            .accessibilityIdentifier("changes.menu.file-edit")
        OpenInEditor(context: context, path: row.file)
            .accessibilityIdentifier("changes.menu.file-open")
        Divider()
        Button(line.verb, action: act)
            .disabled(busy)
            .accessibilityIdentifier("changes.menu.file-act")
        if line.discardable {
            Divider()
            Button("Discard changes…", role: .destructive) {
                context.act.send(.workingTree(.applyChange(action: row.action, discard: true)))
            }
            .disabled(busy)
            .accessibilityIdentifier("changes.menu.file-discard")
        }
    }

    private func act() {
        context.act.send(.workingTree(.applyChange(action: row.action, discard: false)))
    }

    private func edit() {
        context.act.send(.openFile(.openFile(path: row.file)))
    }
}

private struct OpenInEditor: View {
    let context: DetailsContext
    /// Within the repository.
    let path: String

    var body: some View {
        Button(ClientConnection.openInEditorTitle) {
            ExternalOpen.editor("\(context.details.path)/\(path)", actions: context.actions)
        }
        .disabled(!ExternalOpen.hasEditor(context.actions))
    }
}
