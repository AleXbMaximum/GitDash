import ClientCache
import GitDashBinding
import SwiftUI

/// One bounded UTF-8 working-copy file in the Content pane, in the diff's place. What it says and
/// whether it may be saved are Rust's (`FileEditorView`); the text typed lives in the cache, so it
/// is still there when the sheet closes and opens again. Leaving with unsaved text is asked by the
/// client.
struct FileEditorPane: View {
    let context: DetailsContext
    let view: FileEditorView

    private var readOnly: Bool { view.saveBlocked != nil }

    var body: some View {
        VStack(spacing: 0) {
            title
            Divider()
            if view.loading, view.document == nil {
                ContentUnavailableView { ProgressView().controlSize(.small); Text(view.words.loading) }
                    .accessibilityIdentifier("editor.loading")
            } else if let document = view.document {
                notices
                buffer(document)
                Divider()
                status
            } else {
                ContentUnavailableView {
                    Label(view.words.openFailed, systemImage: "exclamationmark.triangle")
                } description: {
                    Text(view.error ?? view.words.unavailable).textSelection(.enabled)
                }
                .accessibilityIdentifier("editor.open-error")
            }
        }
        .accessibilityElement(children: .contain)
    }

    private var title: some View {
        HStack(spacing: 8) {
            Button { context.actions.send(.fileEditor(.closeFile)) } label: {
                Image(systemName: "arrow.left")
            }
            .buttonStyle(.borderless)
            .disabled(view.saving)
            .help(view.words.back)
            .accessibilityLabel(view.words.back)
            .accessibilityIdentifier("editor.back")
            Text(view.words.mode).font(.subheadline.weight(.semibold)).accessibilityIdentifier("editor.mode")
            if let document = view.document {
                Text(document.path)
                    .font(.callout.monospaced())
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .help(document.path)
                    .accessibilityIdentifier("editor.path")
                Spacer(minLength: 8)
                Text(document.encoding)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .accessibilityIdentifier("editor.encoding")
                save
            } else {
                Spacer()
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
    }

    private var save: some View {
        Button(view.words.save) { context.actions.send(.fileEditor(.saveFile)) }
            .buttonStyle(.glassProminent)
            .controlSize(.small)
            .keyboardShortcut("s", modifiers: .command)
            .disabled(!view.dirty || view.saving || readOnly)
            .help("\(view.words.saveHelp) (⌘S)")
            .accessibilityIdentifier("editor.save")
            .background {
                Color.clear.accessibilityIdentifier("shell.command.editor-save")
            }
    }

    @ViewBuilder private var notices: some View {
        if let error = view.error {
            Label(error, systemImage: "exclamationmark.triangle")
                .foregroundStyle(.red)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 12)
                .padding(.vertical, 4)
                .accessibilityIdentifier("editor.error")
        }
        if let warning = view.warning {
            Label(warning, systemImage: "exclamationmark.triangle")
                .foregroundStyle(.orange)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 12)
                .padding(.vertical, 4)
                .accessibilityIdentifier("editor.warning")
        }
        if let blocked = view.saveBlocked {
            Text(blocked)
                .foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 12)
                .padding(.vertical, 4)
                .accessibilityIdentifier("editor.save-blocked")
        }
    }

    private func buffer(_ document: FileDocumentView) -> some View {
        let file = context.cache.fileText
        return EditorText(
            text: context.cache.fileDraft.shown(file),
            revision: file?.revision ?? 0,
            readOnly: readOnly,
            label: "\(view.words.mode) \(document.path)",
            edit: { text, revision in
                guard let file else { return }
                context.cache.fileDraft.edit(text, over: file)
                context.actions.send(.fileEditor(.editFile(revision: revision, text: text)))
            }
        )
        .accessibilityIdentifier("editor.buffer")
    }

    private var status: some View {
        HStack {
            Text(view.words.status)
            Spacer()
            Text(view.words.statusNote).foregroundStyle(.secondary)
        }
        .font(.caption)
        .padding(.horizontal, 12)
        .padding(.vertical, 4)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("editor.status")
    }
}
