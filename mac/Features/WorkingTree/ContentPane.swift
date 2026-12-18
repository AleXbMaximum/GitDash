import SwiftUI

/// The wide pane's Content tab: the file editor where the client says it has this opening's file,
/// and the diff of what the left column picked otherwise. A stash with nothing picked is the
/// Stashes package's `StashPrompt` instead, so this view always has one of the two to show.
struct ContentPane: View {
    let context: DetailsContext

    var body: some View {
        if let editor = context.cache.fileEditor, editor.shown {
            FileEditorPane(context: context, view: editor)
        } else {
            DiffPane(context: context)
        }
    }
}
