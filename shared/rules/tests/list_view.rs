//! What the main window draws from a scan, beyond the sentences the recorded cases cover.

use gitdash_core::{PublishEligibility, PushAccess, Repo, RepoSkipKind, UnpushedBranch};
use gitdash_rules::operation::progress::{Progress, Running, RunningBatch};
use gitdash_rules::operation::{BusyKind, WorkflowKind};
use gitdash_rules::platform::DesktopPlatform;
use gitdash_rules::repository_catalog::badges::BadgeKind;
use gitdash_rules::repository_catalog::empty::{EmptyKind, EmptyList, Situation};
use gitdash_rules::repository_catalog::folders::short_name;
use gitdash_rules::repository_catalog::row::{ExitKind, Row};
use gitdash_rules::repository_filter::bar::{Chosen, FilterBar};
use gitdash_rules::repository_filter::batch::BatchBar;
use gitdash_rules::repository_filter::choices::{
    Density, Layout, SortOrder, StatusFilter, ViewMode,
};
use gitdash_rules::repository_filter::groups::{GroupSelection, GroupView, Marks, Place};
use gitdash_rules::repository_filter::listing::{Input, Listing};
use gitdash_rules::time::{LocalTime, Now};
use gitdash_rules::workspaces::bar::{self, WorkspaceBar};
use gitdash_rules::workspaces::{Workspace, WorkspaceRules};
use std::collections::HashSet;

fn repo(rel: &str) -> Repo {
    Repo {
        path: format!("/code/{rel}"),
        rel: rel.to_string(),
        remote: format!("github.com/ada/{rel}"),
        branch: "main".to_string(),
        upstream: "origin/main".to_string(),
        head_oid: "a".repeat(40),
        ..Repo::default()
    }
}

/// How the user left the list.
#[derive(Default)]
struct List {
    repos: Vec<Repo>,
    selected: HashSet<String>,
    pinned: HashSet<String>,
    hidden: HashSet<String>,
    statuses: Vec<StatusFilter>,
    view: ViewMode,
    workspaces: Vec<Workspace>,
    nowhere: HashSet<String>,
}

impl List {
    fn all_selected(repos: Vec<Repo>) -> Self {
        Self {
            selected: repos.iter().map(|repo| repo.path.clone()).collect(),
            repos,
            ..Self::default()
        }
    }

    fn listing(&self) -> Listing<'_> {
        Listing::of(&Input {
            repos: self.repos.iter().collect(),
            hidden: &self.hidden,
            show_hidden: false,
            search: "",
            statuses: &self.statuses,
            keep_pinned: true,
            problems: &self.nowhere,
            view: self.view,
            sort: SortOrder::Name,
            pinned: &self.pinned,
            selected: &self.selected,
            auto_stash: false,
        })
    }

    fn groups(&self) -> Vec<GroupView> {
        GroupView::all_of(&self.listing(), &self.selected, &[])
    }

    fn places(&self) -> Vec<Place> {
        let marks = Marks {
            selected: &self.selected,
            pinned: &self.pinned,
            hidden: &self.hidden,
            workspaces: &self.workspaces,
        };
        Place::all_of(&self.listing(), marks)
    }

    fn workspace_bar(&self) -> Option<WorkspaceBar> {
        let listing = self.listing();
        WorkspaceBar::of(&bar::Input {
            workspaces: &self.workspaces,
            active: "",
            repos: &self.repos.iter().collect::<Vec<_>>(),
            hidden: &self.hidden,
            show_hidden: false,
            actionable: &listing.actionable,
        })
    }
}

fn row(repo: &Repo) -> Row {
    let local = |_| LocalTime {
        year: 2026,
        month: 1,
        day: 15,
        hour: 6,
        minute: 0,
    };
    let now = Now {
        millis: 1_768_478_400_000,
        local: &local,
    };
    Row::of(repo, 0, false, &[], &now)
}

#[test]
fn a_batch_button_counts_the_repositories_it_would_act_on() {
    let ahead = |rel, ahead| Repo { ahead, ..repo(rel) };
    let behind = |rel, behind| Repo {
        behind,
        ..repo(rel)
    };
    let busy = List::all_selected(vec![
        ahead("a", 7),
        ahead("b", 5),
        behind("c", 9),
        repo("d"),
    ]);
    let quiet = List::all_selected(vec![repo("a"), repo("b")]);
    let labels = |list: &List| {
        let bar = BatchBar::of(&list.listing(), false, DesktopPlatform::Macos);
        [bar.fetch, bar.push, bar.sync, bar.pull].map(|button| button.label)
    };
    assert_eq!(
        labels(&busy),
        ["Fetch (4)", "Push (2)", "Sync (3)", "Pull (1)"]
    );
    assert_eq!(labels(&quiet), ["Fetch (2)", "Push", "Sync", "Pull"]);

    let bar = BatchBar::of(&busy.listing(), false, DesktopPlatform::Macos);
    assert_eq!(bar.selection, "Selected 4 / 4");
    assert!(bar.push.help.contains(
        "2 of the 4 selected repositories currently have local commits (12 commits in all) (⌘P; \
         all in current view ⇧⌘P)"
    ));
    assert!(bar
        .pull
        .help
        .contains("The last scan shows 1 eligible for this batch Pull (9 commits in all)"));

    let bar = BatchBar::of(&quiet.listing(), false, DesktopPlatform::Macos);
    assert!(bar.sync.available, "Sync still asks every remote");
    assert!(!bar.push.available);
}

#[test]
fn primary_filters_stay_visible_even_at_zero() {
    let list = List {
        repos: vec![repo("a")],
        statuses: vec![StatusFilter::Behind],
        ..List::default()
    };
    let chosen = Chosen {
        view: ViewMode::Owner,
        sort: SortOrder::Name,
        layout: Layout::List,
        statuses: &list.statuses,
        show_hidden: false,
        density: Density::Standard,
    };
    let bar = FilterBar::of(&list.listing(), 2, chosen, DesktopPlatform::Macos);
    let ids = |choices: &[_]| -> Vec<StatusFilter> {
        let id = |choice: &gitdash_rules::repository_filter::bar::StatusChoice| choice.id;
        choices.iter().map(id).collect()
    };
    assert_eq!(
        ids(&bar.statuses),
        [
            StatusFilter::Behind,
            StatusFilter::Ahead,
            StatusFilter::Dirty,
            StatusFilter::Problem
        ]
    );
    assert_eq!(
        ids(&bar.more_statuses),
        [
            StatusFilter::OtherBranches,
            StatusFilter::Stash,
            StatusFilter::Diverged
        ]
    );
    assert!(bar.statuses[0].chosen && bar.filtered);
    assert!(bar.statuses.iter().all(|s| s.count == 0));
    assert_eq!(bar.total, 1);
    assert_eq!(
        bar.hidden.map(|hidden| hidden.label).as_deref(),
        Some("2 hidden")
    );
}

#[test]
fn a_group_knows_what_to_call_itself_and_how_much_of_it_is_selected() {
    let mut list = List::all_selected(vec![
        repo("one"),
        repo("two"),
        Repo {
            remote: String::new(),
            skip_kind: RepoSkipKind::NoRemote,
            ..repo("local")
        },
        repo("kept"),
    ]);
    list.selected.remove("/code/two");
    list.pinned.insert("/code/kept".to_string());
    let groups = list.groups();
    let seen: Vec<_> = groups
        .iter()
        .map(|group| (group.scope.as_str(), group.selection))
        .collect();
    assert_eq!(
        seen,
        [
            ("Pinned repositories", GroupSelection::All),
            ("github.com/ada account", GroupSelection::Some),
            ("(no remote) group", GroupSelection::Unavailable),
        ]
    );
    let shows_account = |path: &str| {
        let places = list.places();
        let place = places.iter().find(|place| place.path == path);
        place.expect("a place").shows_account
    };
    assert!(shows_account("/code/kept"));
    assert!(!shows_account("/code/one"), "the heading says it");

    list.view = ViewMode::Path;
    assert!(list
        .groups()
        .iter()
        .any(|group| group.scope == "(root) folder"));
}

#[test]
fn a_workspace_says_how_big_it_is_and_why() {
    let workspace = |id: &str, members: &[&str], rules| Workspace {
        id: id.to_string(),
        name: id.to_uppercase(),
        members: members.iter().map(|rel| format!("/code/{rel}")).collect(),
        rules,
    };
    let of = |owner: &str, contains: &str| {
        Some(WorkspaceRules {
            owners: vec![owner.to_string()],
            prefixes: Vec::new(),
            contains: contains.to_string(),
        })
    };
    let other = Repo {
        remote: "github.com/bob/x".to_string(),
        ..repo("x")
    };
    let list = List {
        repos: vec![repo("a"), repo("b"), other],
        hidden: ["/code/b".to_string()].into(),
        workspaces: vec![
            workspace("named", &["a", "gone"], None),
            workspace("hidden", &["b"], None),
            workspace("new", &[], None),
            workspace("ruled", &["x"], of("github.com/ada", "")),
            workspace("narrow", &[], of("github.com/ada", " ada/a ")),
        ],
        ..List::default()
    };
    let bar = list.workspace_bar().expect("a bar");
    let help: Vec<&str> = bar.chips.iter().map(|chip| chip.help.as_str()).collect();
    assert_eq!(
        help,
        [
            "NAMED — 1 repository, each put in by name",
            "HIDDEN — 1 repository, all of them hidden",
            "NEW — nothing in it yet",
            "RULED — 2 repositories: everything in github.com/ada, plus 1 put in by name",
            "NARROW — 1 repository: everything in github.com/ada, with \"ada/a\" in the name",
        ]
    );
    assert_eq!(bar.all_count, 2);
    assert!(bar.chips[0].folders.is_empty(), "(root) is no folder");
    assert!(List::default().workspace_bar().is_none());
}

#[test]
fn an_empty_list_gives_the_outermost_reason() {
    let folders = ["/code".to_string()];
    let fine = Situation {
        error: None,
        scanning: false,
        scanned: true,
        folders: &folders,
        repositories: 3,
        workspace: Some(("Client", 2)),
        visible: 1,
    };
    let kind = |situation: Situation| EmptyList::of(&situation).map(|empty| empty.kind);
    for (situation, expected) in [
        (fine, None),
        (
            Situation {
                error: Some("gone"),
                ..fine
            },
            None,
        ),
        (
            Situation {
                error: Some("gone"),
                repositories: 0,
                scanning: true,
                ..fine
            },
            Some(EmptyKind::Failed),
        ),
        (
            Situation {
                scanned: false,
                ..fine
            },
            Some(EmptyKind::Scanning),
        ),
        (
            Situation {
                scanning: true,
                ..fine
            },
            None,
        ),
        (
            Situation {
                repositories: 0,
                ..fine
            },
            Some(EmptyKind::NoRepositories),
        ),
        (
            Situation {
                workspace: Some(("Client", 0)),
                visible: 0,
                ..fine
            },
            Some(EmptyKind::EmptyWorkspace),
        ),
        (Situation { visible: 0, ..fine }, Some(EmptyKind::NoMatches)),
    ] {
        assert_eq!(kind(situation), expected, "{situation:?}");
    }
}

#[test]
fn a_folder_is_named_by_its_last_two_parts() {
    for (path, name) in [
        ("/Users/ada/Code", "…/ada/Code"),
        ("/Code", "/Code"),
        ("C:\\Users\\ada\\Code", "…\\ada\\Code"),
        ("/", "/"),
    ] {
        assert_eq!(short_name(path), name);
    }
}

#[test]
fn a_running_batch_is_announced_without_its_count() {
    let pushing = Running {
        batch: Some(RunningBatch {
            kind: BusyKind::Pushing,
            done: 3,
            total: 30,
        }),
        ..Running::default()
    };
    let alone = Progress::of(&pushing).expect("progress");
    assert_eq!(alone.text, "Pushing 3/30");
    assert_eq!(alone.announcement, "Pushing 30 repositories");
    assert_eq!(alone.stop.label, "Stop");

    let inside = Progress::of(&Running {
        workflow: Some(WorkflowKind::PushPlan),
        workflow_stopping: true,
        ..pushing
    })
    .expect("progress");
    assert_eq!(inside.text, "Pushing 3/30");
    assert_eq!(inside.stop.label, "Stopping after this step…");
    assert!(!inside.stop.available);
    assert!(Progress::of(&Running::default()).is_none());
}

#[test]
fn one_exit_takes_the_place_of_verbs_that_cannot_work() {
    let skipped = |skip_kind| Repo {
        skip: "a reason".to_string(),
        skip_kind,
        ..repo("a")
    };
    for (name, repo, expected) in [
        ("ordinary", repo("a"), None),
        (
            "diverged",
            Repo {
                ahead: 2,
                behind: 1_234,
                ..repo("a")
            },
            Some(ExitKind::Resolve),
        ),
        (
            "unpublished branch",
            Repo {
                publish_eligibility: PublishEligibility::Branch,
                ..skipped(RepoSkipKind::NoUpstream)
            },
            Some(ExitKind::PublishBranch),
        ),
        (
            "no remote",
            Repo {
                publish_eligibility: PublishEligibility::Project,
                ..skipped(RepoSkipKind::NoRemote)
            },
            Some(ExitKind::PublishProject),
        ),
        (
            // Nothing else about such a repository could be read, so nothing else may win.
            "owned by somebody else",
            Repo {
                safe_directory_path: "/code/a".to_string(),
                publish_eligibility: PublishEligibility::Branch,
                ..skipped(RepoSkipKind::Unreadable)
            },
            Some(ExitKind::Trust),
        ),
        ("detached", skipped(RepoSkipKind::DetachedHead), None),
    ] {
        let actions = row(&repo).actions;
        assert_eq!(actions.exit.map(|exit| exit.kind), expected, "{name}");
        let verbs = expected.is_none() && repo.skip.is_empty();
        assert_eq!(actions.transfer.is_some(), verbs, "{name}");
    }
}

#[test]
fn a_read_only_remote_leaves_one_press_that_overrides_the_record() {
    let ahead = Repo {
        ahead: 2,
        push_access: PushAccess::Readonly,
        push_access_remote: "origin".to_string(),
        ..repo("a")
    };
    let push = row(&ahead).actions.transfer.expect("verbs").push;
    assert!(push.available);
    assert!(
        push.help.contains("press to push 2 commits anyway"),
        "{}",
        push.help
    );
    let list = List::all_selected(vec![ahead]);
    assert!(list.listing().pushable.is_empty(), "never part of a batch");
}

#[test]
fn badges_stand_in_a_fixed_order_and_a_skipped_row_has_no_remote_ones() {
    let busy = Repo {
        worktrees: 2,
        unpushed_branches: vec![UnpushedBranch {
            name: "idea".to_string(),
            upstream: None,
            ahead: None,
        }],
        sequencer: "rebase".to_string(),
        stash: 1,
        upstream: "fork/main".to_string(),
        push_access: PushAccess::Readonly,
        ..repo("a")
    };
    let kinds = |repo: &Repo| -> Vec<BadgeKind> {
        row(repo).badges.iter().map(|badge| badge.kind).collect()
    };
    let local = [
        BadgeKind::WorkTrees,
        BadgeKind::UnpushedBranches,
        BadgeKind::Sequencer,
        BadgeKind::Stashes,
    ];
    let remote = [BadgeKind::UnusualUpstream, BadgeKind::ReadOnly];
    assert_eq!(kinds(&busy), [local.as_slice(), &remote].concat());
    let skipped = Repo {
        skip_kind: RepoSkipKind::DetachedHead,
        ..busy
    };
    assert_eq!(kinds(&skipped), local);
}

#[test]
fn a_heading_offers_a_sign_in_only_where_a_remote_could_ask_for_one() {
    let remote = |url: &str| Repo {
        remote_url: url.to_string(),
        ..repo("a")
    };
    let cases = [
        ("https", "https://github.com/ada/a.git", true),
        ("a folder", "/srv/git/a.git", false),
        ("a file URL", "file:///srv/git/a.git", false),
    ];
    for (label, url, offered) in cases {
        let list = List::all_selected(vec![remote(url)]);
        assert_eq!(list.groups()[0].sign_in.is_some(), offered, "{label}");
    }
}

#[test]
fn the_remote_entry_of_open_in_says_where_it_goes_or_why_it_goes_nowhere() {
    let with = |remote: &str| {
        row(&Repo {
            remote: remote.to_string(),
            ..repo("a")
        })
    };
    let cases = [
        ("github.com/owner/name", "https://github.com/owner/name"),
        ("", "Can't work out a web URL for this remote"),
        ("workstation/name.git", "Can't work out a web URL for this remote"),
    ];
    for (remote, shown) in cases {
        assert_eq!(with(remote).web_address_help, shown, "{remote:?}");
    }
}

#[test]
fn union_counts_sync_state_without_widening_batch_permissions() {
    use StatusFilter::*;
    let mut list = List::all_selected(vec![
        Repo {
            behind: 1,
            ..repo("in")
        },
        Repo {
            ahead: 1,
            ..repo("out")
        },
        Repo {
            ahead: 1,
            behind: 2,
            ..repo("both")
        },
        Repo {
            ahead: 2,
            push_access: PushAccess::Readonly,
            ..repo("protected")
        },
        Repo {
            stash: 1,
            ..repo("saved")
        },
        Repo {
            untracked: 1,
            ..repo("new")
        },
    ]);
    list.statuses = vec![Behind, Ahead];
    let result = list.listing();
    assert_eq!(result.counts, [2, 3, 1, 2, 0, 1, 1]);
    assert_eq!(result.visible.len(), 4);
    assert_eq!(result.pushable.len(), 1);
    assert_eq!(result.pushable[0].rel, "out");
    assert_eq!(result.pullable.len(), 1);
    assert_eq!(result.pullable[0].rel, "in");
    list.statuses = vec![Dirty];
    assert_eq!(list.listing().visible[0].rel, "new");
    list.statuses = vec![Stash];
    assert_eq!(list.listing().visible[0].rel, "saved");
    list.statuses = vec![Diverged];
    assert_eq!(list.listing().visible[0].rel, "both");
}
