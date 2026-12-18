import GitDashBinding
import SwiftUI

/// The files of the picked entry as the tree Rust laid them out in, each one picked through to its
/// diff.
struct StashFiles: View {
    let context: DetailsContext
    let row: StashRow

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text("In \(row.reference)").font(.caption.weight(.semibold)).foregroundStyle(.secondary)
                Text(String(row.files.count)).font(.caption).foregroundStyle(.tertiary)
                Spacer()
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 5)
            .accessibilityElement(children: .combine)
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    ForEach(Array(row.tree.enumerated()), id: \.offset) { _, line in
                        if let file = line.file {
                            fileLine(row.files[Int(file)], name: line.name)
                                .padding(.leading, indent(line))
                        } else {
                            Label(line.name, systemImage: "folder")
                                .font(.callout)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                                .padding(.vertical, 2)
                                .padding(.leading, indent(line))
                                .accessibilityLabel(line.name)
                        }
                    }
                }
            }
            .accessibilityIdentifier("changes.path-tree")
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("stashes.entry-files")
    }

    private func fileLine(_ file: StashFile, name: String) -> some View {
        let active = context.details.diffs.target == file.key
        return Button {
            context.send(.focusDiff(key: file.key))
        } label: {
            HStack(spacing: 6) {
                Text(name).lineLimit(1).truncationMode(.middle)
                if !file.note.isEmpty {
                    Text(file.note)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .accessibilityIdentifier("stashes.entry-file-new")
                }
                Spacer(minLength: 0)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .padding(.vertical, 2)
        .background(active ? Color.accentColor.opacity(0.18) : .clear)
        .help(file.file)
        .accessibilityAddTraits(active ? .isSelected : [])
    }

    private func indent(_ line: TreeLine) -> CGFloat { 12 + 14 * CGFloat(line.depth) }
}
