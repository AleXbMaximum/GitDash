import GitDashBinding
import SwiftUI

/// The Content tab of a stash source with no entry picked: a question waiting for an answer, not
/// a failure to read a diff.
struct StashPrompt: View {
    let context: DetailsContext

    var body: some View {
        let frame = context.details.frame
        ContentUnavailableView {
            Label(frame.stashPickTitle, systemImage: "tray")
        } description: {
            Text(frame.stashPickHint)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .accessibilityIdentifier("detail.stash-pick")
    }
}
