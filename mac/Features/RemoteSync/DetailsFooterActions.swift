import GitDashBinding
import SwiftUI

/// Transfers are valid only for the opening shown by this footer.
struct DetailsFooterActions: View {
    let context: DetailsContext

    private var idle: Bool { context.cache.idle }

    var body: some View {
        switch context.details.frame.actions {
        case .exit(let exit):
            exitView(exit)
        case .transfer(let transfer):
            HStack(spacing: 8) {
                Button { requestTransfer(.pull) } label: { Icon(.arrowDown, 13); Text("Pull") }
                    .disabled(!idle)
                    .help(transfer.pullHelp)
                    .accessibilityIdentifier("sync.detail.pull")
                Button { requestTransfer(.saveOrSync) } label: { Icon(.arrowDownUp, 13); Text("Sync") }
                .disabled(!idle)
                .help(transfer.syncHelp)
                .accessibilityIdentifier("sync.detail.sync")
                Button { requestTransfer(.push) } label: {
                    Icon(.arrowUp, 13)
                    Text(transfer.toPush > 0 ? "Push (\(transfer.toPush))" : "Push")
                }
                .disabled(!idle || !transfer.canPush)
                .help(transfer.pushHelp)
                .accessibilityIdentifier("sync.detail.push")
            }
            .buttonStyle(CommandButtonStyle())
        }
    }

    private func exitView(_ exit: Exit) -> some View {
        HStack(spacing: 8) {
            VStack(alignment: .leading, spacing: 1) {
                Text(exit.title).font(Look.font(12, .semibold)).foregroundStyle(Look.text1)
                Text(exit.explanation).font(Look.font(11)).foregroundStyle(Look.text2)
                if let solution = exit.solution {
                    Text(solution).font(Look.font(11, .semibold)).foregroundStyle(Look.diffBlue)
                }
            }
            .lineLimit(2)
            .frame(minWidth: 0, maxWidth: 310, alignment: .leading)
            .accessibilityIdentifier(Self.copy(of: exit.action?.id))
            if let action = exit.action {
                Button { press(action.id) } label: {
                    Icon(action.id == .resolve ? .arrowDownUp : .arrowUp, 13)
                    Text(action.label)
                }
                .buttonStyle(CommandButtonStyle(tint: Look.diffBlue))
                    .disabled(!idle)
                    .help(action.help ?? "")
                    .accessibilityIdentifier(Self.surface(of: action.id))
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(exit.accessibleName)
    }

    private func requestTransfer(_ command: WindowCommand) {
        send(.detailTransfer(
            generation: context.details.transferGeneration,
            command: command,
            opening: context.details.number
        ))
    }

    private func send(_ intent: RemoteSyncIntent) {
        context.actions.send(.remoteSync(intent))
    }

    private func press(_ kind: ExitKind) {
        switch kind {
        case .resolve: send(.resolve(path: context.path))
        case .publishBranch: context.actions.send(.branch(.askPublishBranch(path: context.path)))
        case .publishProject: context.actions.send(.publishing(.openPublishProject(path: context.path)))
        case .trust: context.actions.send(.trust(.askTrust(path: context.path)))
        }
    }

    private static func surface(of kind: ExitKind) -> String {
        switch kind {
        case .resolve: "sync.detail.resolve"
        case .publishBranch: "publishing.detail.publish-branch"
        case .publishProject: "publishing.detail.publish-project"
        case .trust: "trust.exit.button"
        }
    }

    private static func copy(of kind: ExitKind?) -> String {
        switch kind {
        case .resolve: "sync.detail.diverged"
        case .publishBranch, .publishProject: "publishing.detail.exit-copy"
        case .trust, nil: ""
        }
    }
}
