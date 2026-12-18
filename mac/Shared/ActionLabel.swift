import SwiftUI

/// A button's words, red when pressing it loses something. A destructive role alone leaves an
/// ordinary macOS button looking like the one beside it.
struct ActionLabel: View {
    let text: String
    let danger: Bool

    var body: some View {
        if danger {
            Text(text).foregroundStyle(.red)
        } else {
            Text(text)
        }
    }
}
