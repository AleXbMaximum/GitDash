import GitDashBinding

/// The ledger ids of the history menus, by what Rust says each item does.
enum HistorySurfaces {
    enum Menu {
        case commit, branch, tag
    }

    /// The menu as a whole: a commit's, or a branch's or tag's, which a ref chip opens.
    static func surface(of menu: Menu) -> String {
        switch menu {
        case .commit: "history.graph.row-menu"
        case .branch, .tag: "history.graph.ref-badge"
        }
    }

    /// `nil` for an action this menu does not offer.
    static func menuItem(_ menu: Menu, action: MenuAction) -> String? {
        switch menu {
        case .commit:
            switch action {
            case .toggle: "history.menu.commit.toggle"
            case .branch: "history.menu.commit.branch"
            case .tag: "history.menu.commit.tag"
            case .checkout: "history.menu.commit.checkout"
            case .cherryPick: "history.menu.commit.cherry-pick"
            case .revert: "history.menu.commit.revert"
            case .merge: "history.menu.commit.merge"
            case .rebase: "history.menu.commit.rebase"
            case .reset: "history.menu.commit.reset"
            case .archive: "history.menu.commit.archive"
            case .copyHash: "history.menu.commit.copy-hash"
            case .copySubject: "history.menu.commit.copy-subject"
            case .rename, .publish, .delete, .deleteRemote, .copyName: nil
            }
        case .branch:
            switch action {
            case .checkout: "history.menu.branch.checkout"
            case .merge: "history.menu.branch.merge"
            case .rebase: "history.menu.branch.rebase"
            case .rename: "history.menu.branch.rename"
            case .publish: "history.menu.branch.publish"
            case .delete: "history.menu.branch.delete"
            case .deleteRemote: "history.menu.branch.delete-remote"
            case .archive: "history.menu.branch.archive"
            case .copyName: "history.menu.branch.copy-name"
            case .toggle, .branch, .tag, .cherryPick, .revert, .reset, .copyHash, .copySubject: nil
            }
        case .tag:
            switch action {
            case .checkout: "history.menu.tag.checkout"
            case .archive: "history.menu.tag.archive"
            case .delete: "history.menu.tag.delete"
            case .copyName: "history.menu.tag.copy-name"
            case .toggle, .branch, .tag, .cherryPick, .revert, .merge, .rebase, .reset, .rename, .publish,
                 .deleteRemote, .copyHash, .copySubject: nil
            }
        }
    }
}
