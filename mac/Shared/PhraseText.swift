import GitDashBinding
import SwiftUI

/// A sentence in which a few words are set apart: commands in the code face, emphasis in bold.
/// A `lead` is an act that opens the sentence, drawn as a link and followed by the phrase.
struct PhraseText: View {
    let phrase: Phrase
    var lead: (title: String, act: () -> Void)?

    var body: some View {
        Text(attributed)
            .environment(\.openURL, OpenURLAction { _ in
                lead?.act()
                return .handled
            })
    }

    private var attributed: AttributedString {
        var result = AttributedString()
        if let lead {
            var link = AttributedString(lead.title + " ")
            link.link = URL(string: "act:lead")
            result += link
        }
        for span in phrase {
            var piece = AttributedString(span.text)
            switch span.mark {
            case .plain: break
            case .code: piece.inlinePresentationIntent = .code
            case .strong: piece.inlinePresentationIntent = .stronglyEmphasized
            }
            result += piece
        }
        return result
    }
}
