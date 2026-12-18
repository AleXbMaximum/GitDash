import GitDashBinding

/// The ledger ids of every dialog the client can open, and of its parts by place. A part the
/// ledger does not name one by one has the shell's own name for it.
struct DialogSurfaces {
    /// Nothing for a discard, whose stage names it (`DiscardDialogView`).
    var dialog: String?
    var fields: [String] = []
    var dismiss: String?
    var actions: [String] = []
    /// The countdown that presses the default action, and the one that closes a report.
    var starts: String?
    var closes: String?

    static func of(_ dialog: DialogView) -> DialogSurfaces {
        switch dialog.kind {
        case .amendCommit: Self(dialog: "changes.commit.amend-dialog", actions: ["changes.commit.amend-confirm"])
        case .undoCommit: Self(dialog: "changes.commit.undo-dialog", actions: ["changes.commit.undo-confirm"])
        case .newWorkspace: Self(dialog: "workspaces.dialog.new")
        case .renameWorkspace: Self(dialog: "workspaces.dialog.rename")
        case .workspaceContains: Self(dialog: "workspaces.dialog.contains")
        case .deleteWorkspace:
            Self(dialog: "workspaces.dialog.delete", actions: ["workspaces.dialog.delete-confirm"])

        case .push:
            Self(
                dialog: "sync.push-plan.dialog", actions: ["sync.push-plan.confirm"],
                starts: "sync.push-plan.countdown", closes: "sync.push-plan.all-clear"
            )
        case .sync:
            Self(
                dialog: "sync.sync-plan.dialog", actions: ["sync.sync-plan.confirm"],
                starts: "sync.sync-plan.countdown", closes: "sync.sync-plan.all-clear"
            )
        case .resolveSync:
            Self(dialog: "sync.resolution.dialog", actions: ["sync.resolution.merge", "sync.resolution.rebase"])
        case .pullWith: Self(dialog: "sync.pull-method.dialog", actions: ["sync.pull-method.confirm"])
        case .autoStash: Self(dialog: "sync.auto-stash.dialog", actions: ["sync.auto-stash.confirm"])

        case .publish: Self(dialog: "publishing.branch.dialog", actions: ["publishing.branch.confirm"])
        case .publishProject: Self(dialog: "publishing.project.dialog")
        case .trust: Self(dialog: "trust.dialog", actions: ["trust.dialog-confirm"])

        // The clone prompt's single field and button are named by the dialog alone.
        case .clone: Self(dialog: "transfer.clone.dialog")
        case .exported: Self(dialog: "transfer.export.result")
        case .restore:
            Self(
                dialog: offersClone(dialog.content) ? "transfer.restore.dialog" : "transfer.restore.failed",
                actions: ["transfer.restore.confirm"], closes: "transfer.restore.all-present"
            )
        case .restoreReport: Self(dialog: "transfer.restore.report")
        case .gitLog: Self(dialog: "git-log.dialog")

        case .nativeCli: Self(dialog: "agent.native-cli.dialog", actions: ["agent.native-cli.confirm"])
        case .nativeCliLaunching: Self(dialog: "agent.native-cli.launching")
        case .nativeCliError: Self(dialog: "agent.native-cli.error")
        case .agentCommands: Self(dialog: "agent.grant-dialog", actions: ["agent.grant-confirm"])
        case .agentProjectSettings: Self(dialog: "agent.project-dialog", actions: ["agent.project-confirm"])
        case .addAgentEndpoint: Self(dialog: "agent.endpoint-dialog")

        case .stashPush:
            Self(
                dialog: "stashes.push-dialog", fields: ["stashes.push-label"], dismiss: "stashes.push-cancel",
                actions: ["stashes.push-staged", "stashes.push-include-new", "stashes.push-tracked"]
            )
        case .stashDrop: Self(dialog: "stashes.drop-dialog", actions: ["stashes.drop-confirm"])
        case .stashDropAll: Self(dialog: "stashes.drop-all-dialog", actions: ["stashes.drop-all-confirm"])
        case .worktreeAdd:
            Self(
                dialog: "worktrees.add-dialog",
                fields: ["worktrees.add-path", "worktrees.add-branch", "worktrees.add-from"],
                dismiss: "worktrees.add-cancel", actions: ["worktrees.add-confirm"]
            )
        case .worktreeRemove:
            Self(dialog: "worktrees.remove-dialog", actions: ["worktrees.remove-confirm", "worktrees.remove-discard"])

        case .discard: Self()
        case .closeFile:
            Self(
                dialog: "editor.close-dialog",
                actions: leaving(dialog.content, save: "editor.close-save", discard: "editor.close-discard")
            )
        case .quitWaiting: Self(dialog: "shell.quit.waiting")
        case .unsavedFile:
            Self(
                dialog: "detail.unsaved.dialog",
                actions: leaving(dialog.content, save: "detail.unsaved.save", discard: "detail.unsaved.discard")
            )

        case .newBranch: Self(dialog: "list.branch.new-dialog")
        case .branch: Self(dialog: "history.dialog.branch")
        case .tag: Self(dialog: "history.dialog.tag", actions: ["history.dialog.tag-submit"])
        case .checkoutCommit:
            Self(dialog: "history.dialog.checkout-commit", actions: ["history.dialog.checkout-commit-confirm"])
        case .deleteTag: Self(dialog: "history.dialog.delete-tag", actions: ["history.dialog.delete-tag-confirm"])
        case .cherryPick: Self(dialog: "history.dialog.cherry-pick", actions: ["history.dialog.cherry-pick-confirm"])
        case .revert: Self(dialog: "history.dialog.revert", actions: ["history.dialog.revert-confirm"])
        case .merge: Self(dialog: "history.dialog.merge", actions: ["history.dialog.merge-confirm"])
        case .rebase: Self(dialog: "history.dialog.rebase", actions: ["history.dialog.rebase-confirm"])
        case .reset:
            Self(
                dialog: "history.dialog.reset",
                actions: ["history.dialog.reset-soft", "history.dialog.reset-mixed", "history.dialog.reset-hard"]
            )
        case .renameBranch: Self(dialog: "history.dialog.rename")
        case .deleteRemoteBranch:
            Self(dialog: "history.dialog.delete-remote", actions: ["history.dialog.delete-remote-confirm"])
        case .deleteBranch:
            Self(
                dialog: "history.dialog.delete-branch",
                actions: ["history.dialog.delete-branch-safe", "history.dialog.delete-branch-force"]
            )
        case .resume: Self(dialog: "history.recovery.dialog", actions: ["history.recovery.dialog-confirm"])
        }
    }

    /// A restore that offers nothing to clone is a report: the preview that failed, or the all-clear.
    private static func offersClone(_ content: DialogContent) -> Bool {
        if case .confirm(let confirmation) = content { return !confirmation.actions.isEmpty }
        return false
    }

    /// Save comes first, where the file can be saved; the last action leaves without saving.
    private static func leaving(_ content: DialogContent, save: String, discard: String) -> [String] {
        guard case .confirm(let confirmation) = content else { return [] }
        return confirmation.actions.count > 1 ? [save, discard] : [discard]
    }
}

extension Array {
    /// The element at `index`, or nothing past either end.
    subscript(safe index: Int) -> Element? {
        indices.contains(index) ? self[index] : nil
    }
}
