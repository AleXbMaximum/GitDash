import ClientCache
import GitDashBinding
import SwiftUI

/// Where a direct endpoint gets its address, its model and its key. What the fields hold is this
/// sheet's own until Save or List models sends it; everything else it shows, the model list and
/// the endpoint's answer included, comes from the client.
///
/// The key leaves and does not come back: the field is cleared the moment it is sent, and the
/// client keeps only whether one is stored, so the placeholder says which of the two it is.
struct AgentConfigSheet: View {
    let config: ConfiguredProvider
    let context: DetailsContext

    @State private var address = ""
    @State private var model = ""
    @State private var key = TokenEntry()
    @FocusState private var focus: Field?

    private enum Field { case address, model }

    var body: some View {
        let config = config.config
        VStack(alignment: .leading, spacing: 12) {
            Text(config.title).font(.headline)
            Form {
                addressRow(config.address)
                HStack {
                    TextField("Model", text: $model, prompt: Text(config.modelPlaceholder))
                        .focused($focus, equals: .model)
                        .accessibilityIdentifier("agent.config-model")
                    if !config.models.isEmpty {
                        Menu {
                            ForEach(config.models, id: \.self) { name in
                                Button(name) { model = name }
                            }
                        } label: {
                            Image(systemName: "chevron.down.circle")
                        }
                        .menuStyle(.borderlessButton)
                        .fixedSize()
                        .accessibilityLabel("Models")
                    }
                }
                SecureField("API key", text: $key.text, prompt: Text(config.keyPlaceholder))
                    .accessibilityIdentifier("agent.config-key")
            }
            .formStyle(.columns)
            Text(config.message)
                .font(.callout)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            HStack {
                Spacer()
                Button("Cancel") { context.actions.send(.agentChat(.closeAgentConfig)) }
                    .keyboardShortcut(.cancelAction)
                    .accessibilityIdentifier("agent.config-cancel")
                Button(config.listLabel, action: listModels)
                    .disabled(config.listing)
                    .accessibilityIdentifier("agent.config-list-models")
                Button("Save", action: save)
                    .keyboardShortcut(.defaultAction)
                    .accessibilityIdentifier("agent.config-save")
            }
        }
        .padding(20)
        .frame(width: 440)
        .onAppear {
            if case .editable(let value, _) = config.address { address = value }
            model = config.model
            focus = isEditable(config.address) ? .address : .model
        }
        .accessibilityIdentifier("agent.config-dialog")
    }

    @ViewBuilder
    private func addressRow(_ address: Address) -> some View {
        switch address {
        case .none:
            EmptyView()
        case .fixed(let origin):
            LabeledContent("Address") { Text(origin).textSelection(.enabled) }
                .accessibilityIdentifier("agent.config-address")
        case .editable(_, let placeholder):
            TextField("Address", text: $address, prompt: Text(placeholder))
                .focused($focus, equals: .address)
                .accessibilityIdentifier("agent.config-address")
        }
    }

    private func isEditable(_ address: Address) -> Bool {
        if case .editable = address { return true }
        return false
    }

    private func save() {
        let provider = config.config.provider
        context.actions.send(.agentChat(.saveAgentConfig(
            provider: provider, baseUrl: address, model: model, key: key.take()
        )))
    }

    private func listModels() {
        let provider = config.config.provider
        context.actions.send(.agentChat(.listAgentModels(
            provider: provider, baseUrl: address, model: model, key: key.take()
        )))
    }
}
