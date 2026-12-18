import ClientCache
import GitDashBinding
import SwiftUI

/// The card behind a row's line counts: a few files' diffs, each cut short, read when the card
/// opens. What it says while reading, when nothing is to show and when it shows only some of the
/// files is Rust's.
struct DiffPreviewCard: View {
    let preview: DiffPreviewView?

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 6) {
                Image(systemName: "text.alignleft").font(.caption)
                Text("Content diff").font(.headline)
                if let preview, preview.phase == .ready {
                    Text(String(preview.count)).font(.caption.monospacedDigit()).foregroundStyle(.secondary)
                }
                if preview == nil || preview?.phase == .loading { ProgressView().controlSize(.small) }
            }
            if let preview {
                switch preview.phase {
                case .loading:
                    Text(preview.reading).foregroundStyle(.secondary)
                case .error:
                    Text(preview.message ?? "").foregroundStyle(.orange)
                case .ready:
                    ready(preview)
                }
            }
        }
        .frame(width: 400, alignment: .leading)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("list.row.change-preview-diff")
    }

    @ViewBuilder private func ready(_ preview: DiffPreviewView) -> some View {
        let files = preview.files.map(DiffFile.init)
        if files.isEmpty {
            Text(preview.none).foregroundStyle(.secondary)
        } else {
            ScrollView {
                VStack(alignment: .leading, spacing: 8) {
                    ForEach(files) { file in
                        VStack(alignment: .leading, spacing: 2) {
                            HStack(spacing: 6) {
                                Text(file.file).font(.caption.monospaced()).lineLimit(1).truncationMode(.middle)
                                if let help = file.words.stagedHelp {
                                    Text("staged").font(.caption2).padding(.horizontal, 4)
                                        .background(.green.opacity(0.2), in: Capsule()).help(help)
                                }
                                Spacer(minLength: 0)
                                Text(file.words.churn).font(.caption2.monospacedDigit()).foregroundStyle(.secondary)
                            }
                            if let note = file.words.note {
                                Text(note).font(.caption).foregroundStyle(.secondary)
                            } else {
                                DiffText(file: file).frame(height: min(DiffText.height(of: file), 220))
                                if let cut = file.words.cut { Text(cut).font(.caption2).foregroundStyle(.secondary) }
                            }
                        }
                    }
                }
            }
            .frame(maxHeight: 360)
        }
        if let footer = preview.footer { Text(footer).font(.caption).foregroundStyle(.secondary) }
    }
}
