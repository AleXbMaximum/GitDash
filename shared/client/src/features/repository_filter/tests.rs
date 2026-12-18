use crate::api::repository_catalog::CatalogIntent;
use crate::api::repository_filter::FilterIntent;
use crate::store::testing::{repo, Rig};
use gitdash_core::{Repo, RepoSkipKind};
use gitdash_rules::repository_filter::choices::{
    Density, Layout, SortOrder, StatusFilter, ViewMode,
};
use gitdash_rules::repository_filter::groups::GroupSelection;
use serde_json::{json, Value};

type Choices = (ViewMode, SortOrder, Layout, Density);

const DEFAULTS: Choices = (
    ViewMode::Owner,
    SortOrder::Name,
    Layout::List,
    Density::Standard,
);

fn choices(rig: &Rig) -> Choices {
    rig.ctx().read(|state| {
        let filter = &state.filter;
        (filter.view, filter.sort, filter.layout, filter.density)
    })
}

#[test]
fn choices_come_back_at_the_next_start_and_nonsense_becomes_the_default() {
    let cases = [
        ("nothing saved", json!({}), DEFAULTS),
        (
            "everything saved",
            json!({ "viewMode": "path", "sortOrder": "recent", "layoutMode": "cards",
                "listDensity": "compact" }),
            (
                ViewMode::Path,
                SortOrder::Recent,
                Layout::Cards,
                Density::Compact,
            ),
        ),
        (
            "unknown names",
            json!({ "viewMode": "grid", "sortOrder": "size", "layoutMode": "grid",
                "listDensity": "tiny" }),
            DEFAULTS,
        ),
        (
            "values of the wrong type",
            json!({ "viewMode": 3, "sortOrder": null, "layoutMode": [], "listDensity": {} }),
            DEFAULTS,
        ),
    ];
    for (name, settings, expected) in cases {
        let rig = Rig::with_settings(Some(&settings.to_string()));
        assert_eq!(choices(&rig), expected, "{name}");
    }
}

#[test]
fn only_lasting_choices_are_saved() {
    let rig = Rig::new();
    rig.send(FilterIntent::SetSearch {
        text: "  Mixed Case  ".to_string(),
    });
    rig.send(FilterIntent::ToggleStatus {
        additive: false,
        status: StatusFilter::Behind,
    });
    rig.send(FilterIntent::ShowHidden { on: true });
    assert_eq!(rig.saved(), Value::Null, "these are about this moment");
    assert_eq!(rig.seen().listing().search, "  Mixed Case  ");

    rig.send(FilterIntent::SetView {
        view: ViewMode::Path,
    });
    rig.send(FilterIntent::SetSort {
        sort: SortOrder::Recent,
    });
    rig.send(FilterIntent::SetLayout {
        layout: Layout::Cards,
    });
    rig.send(FilterIntent::SetDensity {
        density: Density::Compact,
    });
    let saved = rig.saved();
    for (key, value) in [
        ("viewMode", "path"),
        ("sortOrder", "recent"),
        ("layoutMode", "cards"),
        ("listDensity", "compact"),
    ] {
        assert_eq!(saved[key], json!(value), "{key}");
    }
}

#[test]
fn a_pinned_repository_moves_to_its_own_group_and_back() {
    let rig = Rig::with_repos(&[repo("ordinary"), repo("project")]);
    let pin = |on| FilterIntent::Pin {
        path: "/code/project".to_string(),
        on,
    };
    rig.send(pin(true));
    assert_eq!(
        rig.seen().groups(),
        [
            ("Pinned", vec!["/code/project"]),
            ("github.com/ada", vec!["/code/ordinary"]),
        ]
    );
    assert!(rig.seen().places["/code/project"].pinned);
    assert_eq!(rig.saved()["pinned"], json!(["/code/project"]));

    rig.send(pin(false));
    assert_eq!(
        rig.seen().groups(),
        [("github.com/ada", vec!["/code/ordinary", "/code/project"])]
    );
    assert_eq!(rig.saved()["pinned"], json!([]));
}

#[test]
fn choosing_a_group_chooses_what_in_it_can_be_updated() {
    let blocked = Repo {
        skip: "no upstream branch".to_string(),
        skip_kind: RepoSkipKind::NoUpstream,
        ..repo("beta")
    };
    let rig = Rig::with_repos(&[blocked, repo("alpha")]);
    assert_eq!(
        rig.seen().groups(),
        [("github.com/ada", vec!["/code/alpha", "/code/beta"])],
        "every state stays in the list"
    );
    let id = rig.seen().listing().groups[0].id.clone();

    // A repository found for the first time takes part without being asked about.
    for (on, selection, selected) in [
        (true, GroupSelection::All, vec!["/code/alpha"]),
        (false, GroupSelection::None, vec![]),
        (true, GroupSelection::All, vec!["/code/alpha"]),
    ] {
        rig.send(FilterIntent::SelectGroup { id: id.clone(), on });
        let seen = rig.seen();
        assert_eq!(seen.listing().groups[0].selection, selection);
        assert_eq!(seen.listing().targets.selected, selected);
    }
}

#[test]
fn a_choice_made_in_a_narrowed_list_reaches_only_what_is_in_it() {
    let rig = Rig::with_repos(&[repo("mine"), repo("yours")]);
    rig.send(FilterIntent::SetSearch {
        text: "mine".to_string(),
    });
    rig.send(FilterIntent::SelectVisible { on: false });
    rig.send(FilterIntent::SetSearch {
        text: String::new(),
    });
    assert_eq!(
        rig.seen().listing().targets.selected,
        ["/code/yours"],
        "clearing the rest would undo a choice nobody could see"
    );
    assert_eq!(rig.saved()["excluded"], json!(["/code/mine"]));
}

#[test]
fn a_repository_that_cannot_be_updated_for_now_keeps_its_choice() {
    let rig = Rig::with_repos(&[repo("a")]);
    rig.send(FilterIntent::Select {
        path: "/code/a".to_string(),
        on: false,
    });
    for skip in [RepoSkipKind::DetachedHead, RepoSkipKind::None] {
        let skipped = Repo {
            skip_kind: skip,
            ..repo("a")
        };
        rig.engine.prints(&crate::store::testing::list(&[skipped]));
        rig.engine.prints("[]");
        rig.run(CatalogIntent::Rescan);
    }
    assert!(!rig.seen().places["/code/a"].selected);
}

#[test]
fn hiding_takes_a_repository_out_of_the_list_and_out_of_batches() {
    let rig = Rig::with_repos(&[repo("a"), repo("b")]);
    rig.send(FilterIntent::Hide {
        path: "/code/a".to_string(),
        on: true,
    });
    assert_eq!(rig.seen().listing().targets.selected, ["/code/b"]);
    assert_eq!(rig.seen().groups(), [("github.com/ada", vec!["/code/b"])]);
    assert_eq!(rig.saved()["hidden"], json!(["/code/a"]));
    rig.send(FilterIntent::ShowHidden { on: true });
    assert!(rig.seen().places["/code/a"].hidden);
}

#[test]
fn status_clicks_replace_toggle_and_clear_inside_the_search_scope() {
    use StatusFilter::{Ahead, Behind, Stash};
    let rig = Rig::with_repos(&[
        Repo {
            behind: 1,
            ..repo("team-in")
        },
        Repo {
            ahead: 1,
            ..repo("team-out")
        },
        Repo {
            stash: 1,
            ..repo("team-saved")
        },
        repo("other"),
    ]);
    let saved = rig.saved();
    let click = |status, additive| rig.send(FilterIntent::ToggleStatus { status, additive });
    let visible = || rig.seen().listing().targets.all_visible.clone();
    rig.send(FilterIntent::SetSearch {
        text: "team-".into(),
    });
    assert_eq!(rig.seen().listing().filter.total, 3);
    click(Behind, false);
    assert_eq!(visible(), ["/code/team-in"]);
    click(Ahead, true);
    assert_eq!(visible(), ["/code/team-in", "/code/team-out"]);
    click(Behind, true);
    assert_eq!(visible(), ["/code/team-out"]);
    click(Stash, true);
    assert_eq!(visible(), ["/code/team-out", "/code/team-saved"]);
    assert!(rig
        .seen()
        .listing()
        .filter
        .more_statuses
        .iter()
        .any(|s| s.id == Stash && s.chosen));
    click(Ahead, false);
    assert_eq!(visible(), ["/code/team-out"]);
    click(Ahead, false);
    assert_eq!(visible().len(), 3);
    click(Stash, false);
    click(Behind, true);
    rig.send(FilterIntent::ClearStatuses);
    assert_eq!(rig.seen().listing().search, "team-");
    assert_eq!(visible().len(), 3);
    assert!(!rig.seen().listing().filter.filtered);
    assert_eq!(rig.saved(), saved);
}

#[test]
fn pins_stay_visible_without_widening_status_counts_or_batches() {
    let rig = Rig::with_repos(&[
        Repo {
            ahead: 1,
            ..repo("out")
        },
        Repo {
            behind: 1,
            ..repo("in")
        },
        repo("quiet"),
    ]);
    for name in ["out", "in"] {
        rig.send(FilterIntent::Pin {
            path: format!("/code/{name}"),
            on: true,
        });
    }
    let toggle = |status| {
        rig.send(FilterIntent::ToggleStatus {
            status,
            additive: true,
        })
    };
    toggle(StatusFilter::Behind);
    {
        let seen = rig.seen();
        let listing = seen.listing();
        assert!(listing.filter.keep_pinned);
        assert_eq!(listing.filter.pinned_count, 2);
        assert_eq!(listing.filter.statuses[0].count, 1);
        assert_eq!(seen.groups(), [("Pinned", vec!["/code/in", "/code/out"])]);
        assert_eq!(listing.groups[0].selection, GroupSelection::All);
        assert_eq!(listing.targets.selected, ["/code/in"]);
        assert_eq!(listing.targets.all_visible, ["/code/in"]);
        assert!(listing.targets.pushable.is_empty() && listing.targets.all_pushable.is_empty());
        let push_all = listing.batch_commands.iter().find(|c| {
            c.command == gitdash_rules::commands::WindowCommand::PushAllVisible
        }).unwrap();
        assert!(!push_all.available);
        assert!(push_all.reason.is_some());
        assert!(!seen.places["/code/out"].selected);
        assert!(seen.places["/code/out"].outside_status_help.is_some());
    }
    rig.send(FilterIntent::SelectGroup {
        id: "pinned".into(),
        on: false,
    });
    rig.send(FilterIntent::Select {
        path: "/code/out".into(),
        on: false,
    });
    assert_eq!(rig.saved()["excluded"], json!(["/code/in"]));
    toggle(StatusFilter::Ahead);
    assert_eq!(rig.seen().listing().targets.pushable, ["/code/out"]);
    assert!(rig.seen().places["/code/out"].outside_status_help.is_none());
    toggle(StatusFilter::Ahead);

    rig.send(FilterIntent::KeepPinned { on: false });
    assert_eq!(rig.seen().groups(), [("Pinned", vec!["/code/in"])]);
    assert_eq!(rig.seen().listing().filter.pinned_count, 2);
    rig.send(FilterIntent::ClearStatuses);
    assert!(!rig.seen().listing().filter.keep_pinned);
    assert!(rig.seen().places["/code/out"].selected);
    let saved = rig.saved();
    assert_eq!(saved["keepPinned"], false);
    let reopened = Rig::with_settings(Some(&saved.to_string()));
    assert!(!reopened.seen().listing().filter.keep_pinned);
}

#[test]
fn pins_respect_search_and_hidden_scope_even_when_no_status_matches() {
    let rig = Rig::with_repos(&[repo("a"), repo("b")]);
    rig.send(FilterIntent::Pin {
        path: "/code/a".into(),
        on: true,
    });
    rig.send(FilterIntent::ToggleStatus {
        status: StatusFilter::Dirty,
        additive: false,
    });
    assert_eq!(rig.seen().groups(), [("Pinned", vec!["/code/a"])]);
    assert_eq!(
        rig.seen().listing().groups[0].selection,
        GroupSelection::Unavailable
    );
    assert!(rig.seen().listing().targets.selected.is_empty());
    rig.send(FilterIntent::SetSearch {
        text: "unrelated".into(),
    });
    assert_eq!(rig.seen().listing().filter.pinned_count, 0);
    assert!(rig.seen().groups().is_empty());
    rig.send(FilterIntent::SetSearch {
        text: String::new(),
    });
    rig.send(FilterIntent::Hide {
        path: "/code/a".into(),
        on: true,
    });
    assert_eq!(rig.seen().listing().filter.pinned_count, 0);
    assert!(rig.seen().groups().is_empty());
    rig.send(FilterIntent::ShowHidden { on: true });
    assert_eq!(rig.seen().listing().filter.pinned_count, 1);
    rig.send(FilterIntent::Pin {
        path: "/code/a".into(),
        on: false,
    });
    assert!(rig.seen().groups().is_empty());
}
