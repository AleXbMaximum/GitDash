import SwiftUI

/// The colour of a changed file's letter. Rust names the tone in one word; the colour is drawn here.
enum ChangeTone {
    static func color(_ tone: String) -> Color {
        switch tone {
        case "added": .green
        case "modified", "copied": .orange
        case "renamed": .blue
        case "deleted", "conflict": .red
        default: .secondary
        }
    }
}
