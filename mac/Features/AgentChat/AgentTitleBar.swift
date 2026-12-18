import GitDashBinding
import SwiftUI

/// The bar is the same in every state, including the ones that cannot hold a conversation: which
/// agent this is, what it may do, and where it was found are what someone looking at "isn't
/// installed" wants to see.
struct AgentTitleBar: View {
    let pane: AgentPane
    let context: DetailsContext

    var body: some View {
        HStack(spacing: 10) {
            providerMenu
            if let tiers = pane.tiers { tierBar(tiers) }
            Spacer(minLength: 8)
            if let settings = pane.projectSettings {
                Button(settings.label) {
                    send(.setAgentProjectSettings(path: pane.path, on: !settings.on))
                }
                .buttonStyle(.link)
                .help(settings.title)
                .accessibilityIdentifier("agent.project-settings")
            }
            Button("New") { send(.newAgentConversation(path: pane.path)) }
                .buttonStyle(.link)
                .disabled(!pane.newConversation.enabled)
                .help(pane.newConversation.title)
                .accessibilityIdentifier("agent.new")
            if let version = pane.version {
                Text(version.text)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .help(version.title)
                    .accessibilityIdentifier("agent.version")
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
    }

    private var providerMenu: some View {
        Menu(pane.label) {
            ForEach(pane.picker.items, id: \.id) { item in
                Toggle(item.label, isOn: Binding(
                    get: { item.checked },
                    set: { _ in send(.setAgentProvider(path: pane.path, provider: item.id)) }
                ))
                .help(item.title ?? "")
            }
            Divider()
            if let configure = pane.picker.configure {
                Button(configure) { send(.configureAgent(provider: pane.provider)) }
                    .accessibilityIdentifier("agent.provider-configure")
            }
            Button(pane.picker.add) { send(.addAgentEndpoint) }
                .accessibilityIdentifier("agent.provider-add")
        }
        .menuStyle(.borderlessButton)
        .fixedSize()
        .disabled(pane.streaming)
        .help(pane.picker.title)
        .accessibilityIdentifier("agent.provider-menu")
    }

    /// One button per tier the client lists. A tier that brings a shell asks first; the client
    /// holds the grant until it is answered, so the control shows only what the client says is on.
    private func tierBar(_ tiers: TierBar) -> some View {
        GlassEffectContainer(spacing: 4) {
            HStack(spacing: 4) {
                ForEach(tiers.choices, id: \.tier) { choice in
                    tierButton(choice)
                        .accessibilityAddTraits(choice.on ? .isSelected : [])
                }
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(tiers.label)
        .accessibilityIdentifier("agent.tiers")
    }

    @ViewBuilder
    private func tierButton(_ choice: TierChoice) -> some View {
        // The mark says which one is on where the tint cannot: an inactive window draws both alike.
        let button = Button {
            send(.setAgentTier(path: pane.path, tier: choice.tier))
        } label: {
            if choice.on {
                Label(choice.name, systemImage: "checkmark")
            } else {
                Text(choice.name)
            }
        }
        if choice.on {
            button.buttonStyle(.glassProminent).controlSize(.small).help(choice.help)
        } else {
            button.buttonStyle(.glass).controlSize(.small).help(choice.help)
        }
    }

    private func send(_ intent: AgentChatIntent) {
        context.actions.send(.agentChat(intent))
    }
}
