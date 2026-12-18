import AppKit
import GitDashBinding
import SwiftUI

/// The dock's pane while the Agent tab is open: a conversation about this one repository with
/// whichever agent is picked. Everything it says and every choice it offers comes from the client
/// as finished text; what is typed and not sent yet is the only thing kept here.
struct AgentDock: View {
    let context: DetailsContext

    var body: some View {
        if let pane = context.cache.agent?.pane, pane.path == context.path {
            AgentPaneView(pane: pane, context: context)
        }
    }
}

private struct AgentPaneView: View {
    let pane: AgentPane
    let context: DetailsContext

    var body: some View {
        VStack(spacing: 0) {
            AgentTitleBar(pane: pane, context: context)
            Divider()
            if let problem = pane.problem {
                AgentProblem(pane: pane, problem: problem, context: context)
            } else {
                AgentTranscript(blocks: context.cache.transcript.blocks)
                Divider()
                AgentComposer(pane: pane, context: context)
            }
        }
        // Asked every time the tab is opened, so "sign in, then try again" has something on the
        // other side of it.
        .task(id: pane.provider) { context.actions.send(.agentChat(.probeAgent(provider: pane.provider))) }
        .sheet(item: configBinding) { config in
            AgentConfigSheet(config: config, context: context)
                .zoomed()
                .preferredColorScheme(.dark)
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(pane.composer.label)
    }

    private var configBinding: Binding<ConfiguredProvider?> {
        Binding(
            get: { context.cache.agent?.config.map(ConfiguredProvider.init) },
            set: { _ in }
        )
    }
}

/// The settings sheet's presentation, told apart by provider so that another provider's is a new
/// sheet.
struct ConfiguredProvider: Identifiable {
    let config: AgentConfig
    var id: String { config.provider }
}

/// Why the provider cannot answer, in place of the conversation, with the one thing that gets it
/// working again where there is one.
private struct AgentProblem: View {
    let pane: AgentPane
    let problem: ProblemView
    let context: DetailsContext

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 10) {
                Label(problem.title, systemImage: "exclamationmark.triangle")
                    .font(.headline)
                // Before the message, which can be long: the way out stays in view.
                if let fix = problem.fix { fixButton(fix) }
                Text(problem.message)
                    .foregroundStyle(.secondary)
                    .textSelection(.enabled)
            }
            .padding(16)
            .frame(maxWidth: 720, alignment: .leading)
            .frame(maxWidth: .infinity)
        }
        .accessibilityIdentifier("agent.problem")
    }

    @ViewBuilder
    private func fixButton(_ fix: Fix) -> some View {
        switch fix {
        case .chooseExecutable(let label):
            Button(label, action: chooseExecutable)
                .accessibilityIdentifier("agent.problem-choose-exe")
        case .copyCommand(let label, let command):
            Button(label) { Effects.copy(command) }
                .accessibilityIdentifier("agent.problem-copy-command")
        case .configure(let label):
            Button(label) { context.actions.send(.agentChat(.configureAgent(provider: pane.provider))) }
                .accessibilityIdentifier("agent.problem-configure")
        }
    }

    private func chooseExecutable() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = false
        panel.canChooseFiles = true
        panel.allowsMultipleSelection = false
        panel.message = pane.label
        guard panel.runModal() == .OK, let url = panel.url else { return }
        context.actions.send(.agentChat(.setAgentExe(provider: pane.provider, path: url.path(percentEncoded: false))))
    }
}
