import SwiftUI

/// The dock's pane while the Terminal tab is open. The session belongs to the client and outlives
/// this view: a view that is built later attaches to the same process and shows what it printed
/// meanwhile. The pane is rebuilt when the client replaces the session, which is what starts a
/// new shell.
struct TerminalDock: View {
    let context: DetailsContext

    var body: some View {
        if let terminal = context.cache.terminal, terminal.path == context.path {
            TerminalPane(terminal: terminal, context: context)
                .id("\(terminal.path):\(terminal.mount)")
        }
    }
}
