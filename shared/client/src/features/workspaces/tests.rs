use crate::api::repository_filter::FilterIntent;
use crate::api::window::DialogContent;
use crate::api::window::WindowIntent;
use crate::api::workspaces::WorkspacesIntent;
use crate::store::testing::{repo, Rig};
use gitdash_core::Repo;
use gitdash_rules::workspaces::WorkspaceRules;
use serde_json::{json, Value};

const MINE: &str = "/code/mine";
const YOURS: &str = "/code/yours";
const THEIRS: &str = "/code/theirs";

fn three() -> Vec<Repo> {
    ["mine", "yours", "theirs"]
        .map(|name| Repo {
            remote: format!("github.com/{name}/{name}"),
            ..repo(name)
        })
        .to_vec()
}

/// A workspace that names these repositories, and is shown.
fn with_members(members: &[&str]) -> (Rig, String) {
    let rig = Rig::with_repos(&three());
    let members = members.iter().map(|path| path.to_string()).collect();
    rig.turn(|ctx| super::create(ctx, "Mine", None, members));
    let id = rig.seen().listing().active_workspace.clone();
    (rig, id)
}

fn answer(rig: &Rig, text: &str) {
    let number = rig.seen().dialog().number;
    rig.send(WindowIntent::AnswerDialog {
        attempt: 0,
        number,
        texts: vec![text.to_string()],
        choice: 0,
    });
}

/// Each workspace as it is saved: its name, its members and its rule.
fn saved(rig: &Rig) -> Vec<(String, Value, Value)> {
    let saved = rig.saved();
    let all = saved["workspaces"].as_array().unwrap().iter();
    all.map(|one| {
        let name = one["name"].as_str().unwrap().to_string();
        (name, one["members"].clone(), one["rules"].clone())
    })
    .collect()
}

#[test]
fn an_active_workspace_that_is_gone_does_not_leave_an_empty_list() {
    let stored = json!({ "id": "a", "name": "A", "members": [], "rules": null });
    for (name, active, expected) in [
        ("known", json!("a"), "a"),
        ("gone", json!("zzz"), ""),
        ("of the wrong type", json!(7), ""),
    ] {
        let settings = json!({ "workspaces": [stored.clone()], "activeWorkspace": active });
        let rig = Rig::with_settings(Some(&settings.to_string()));
        let shown = rig
            .ctx()
            .read(|state| state.workspaces.active_id().to_string());
        assert_eq!(shown, expected, "{name}");
    }
}

#[test]
fn a_new_workspace_is_named_shown_and_saved() {
    let rig = Rig::with_repos(&three());
    rig.send(WorkspacesIntent::NewWorkspace { group: None });
    answer(&rig, "  Client  ");
    assert_eq!(
        saved(&rig),
        [("Client".to_string(), json!([]), Value::Null)]
    );
    let shown = rig.seen().listing().active_workspace.clone();
    assert_eq!(rig.saved()["activeWorkspace"], json!(shown));
    assert!(rig.seen().groups().is_empty(), "it starts empty");

    rig.send(WorkspacesIntent::NewWorkspace { group: None });
    answer(&rig, "   ");
    assert_eq!(saved(&rig).len(), 1, "a workspace needs a name");
}

#[test]
fn two_workspaces_made_in_the_same_instant_are_two() {
    let rig = Rig::new();
    rig.turn(|ctx| {
        super::create(ctx, "one", None, Vec::new());
        super::create(ctx, "two", None, Vec::new());
    });
    let ids = rig.ctx().read(|state| {
        let all = state.workspaces.all().iter();
        all.map(|workspace| workspace.id.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], ids[1]);
}

#[test]
fn from_a_group_it_takes_the_rule_that_describes_it_or_else_the_repositories() {
    let rig = Rig::with_repos(&three());
    let make = |index: usize| {
        let id = rig.seen().listing().groups[index].id.clone();
        rig.send(WorkspacesIntent::NewWorkspace { group: Some(id) });
        answer(&rig, "From a group");
        let made = saved(&rig).pop().unwrap();
        rig.send(WorkspacesIntent::ShowWorkspace { id: String::new() });
        (made.1, made.2)
    };
    let (members, rules) = make(0);
    assert_eq!(members, json!([]));
    assert_eq!(rules["owners"], json!(["github.com/mine"]));

    for path in [YOURS, MINE] {
        rig.send(FilterIntent::Pin {
            path: path.to_string(),
            on: true,
        });
    }
    let (members, rules) = make(0);
    assert_eq!(members, json!([MINE, YOURS]));
    assert_eq!(rules, Value::Null);
}

#[test]
fn a_workspace_narrows_the_list_and_every_batch_but_keeps_the_choices() {
    let (rig, id) = with_members(&[MINE]);
    assert_eq!(rig.seen().listing().targets.selected, [MINE]);
    assert_eq!(rig.seen().places.keys().collect::<Vec<_>>(), [MINE]);

    rig.send(FilterIntent::SelectVisible { on: false });
    let generation = rig.seen().listing().batch_generation;
    rig.send(WorkspacesIntent::ShowWorkspace { id: String::new() });
    assert_ne!(generation, rig.seen().listing().batch_generation);
    let before = rig.engine.call_count();
    rig.run(crate::api::remote_sync::RemoteSyncIntent::Batch {
        command: gitdash_rules::commands::WindowCommand::PullAllVisible,
        generation,
    });
    assert_eq!(before, rig.engine.call_count());
    assert_eq!(rig.seen().listing().targets.selected, [YOURS, THEIRS]);

    rig.send(WorkspacesIntent::ShowWorkspace { id });
    assert!(rig.seen().listing().targets.selected.is_empty());
    rig.send(WorkspacesIntent::ShowWorkspace {
        id: "ghost".to_string(),
    });
    assert!(!rig.seen().listing().active_workspace.is_empty());
}

#[test]
fn only_selected_repositories_it_does_not_hold_are_added() {
    let rig = Rig::with_repos(&three());
    let rules = WorkspaceRules {
        owners: vec!["github.com/mine".to_string()],
        ..WorkspaceRules::default()
    };
    rig.turn(|ctx| super::create(ctx, "Mine", Some(rules), Vec::new()));
    let id = rig.seen().listing().active_workspace.clone();

    rig.send(WorkspacesIntent::AddSelectedToWorkspace { id: id.clone() });
    assert_eq!(
        saved(&rig)[0].1,
        json!([]),
        "inside it, all of them are in it"
    );

    rig.send(WorkspacesIntent::ShowWorkspace { id: String::new() });
    rig.send(WorkspacesIntent::AddSelectedToWorkspace { id: id.clone() });
    assert_eq!(saved(&rig)[0].1, json!([THEIRS, YOURS]));

    // Without the rule, what only the rule brought in has to leave again.
    rig.send(WorkspacesIntent::ToggleWorkspaceOwner {
        id: id.clone(),
        owner: "github.com/mine".to_string(),
    });
    assert_eq!(saved(&rig)[0].2, Value::Null);
    rig.send(WorkspacesIntent::ShowWorkspace { id });
    assert_eq!(
        rig.seen().places.keys().collect::<Vec<_>>(),
        [THEIRS, YOURS]
    );
}

#[test]
fn a_text_rule_can_be_set_and_dropped_again() {
    let (rig, id) = with_members(&[YOURS]);
    rig.send(WorkspacesIntent::SetWorkspaceContains { id: id.clone() });
    answer(&rig, " mine ");
    assert_eq!(saved(&rig)[0].2["contains"], json!("mine"));
    assert_eq!(rig.seen().places.len(), 2);

    rig.send(WorkspacesIntent::SetWorkspaceContains { id: id.clone() });
    let DialogContent::Prompt { prompt } = rig.seen().dialog().content.clone() else {
        panic!("a text is asked for");
    };
    assert_eq!(prompt.fields[0].initial, "mine");

    rig.send(WorkspacesIntent::ForgetWorkspaceContains { id });
    assert_eq!(saved(&rig)[0].2, Value::Null, "an empty rule is no rule");
}

#[test]
fn members_go_in_and_out_by_name() {
    let (rig, id) = with_members(&[MINE]);
    for (path, on, expected) in [
        (YOURS, true, vec![MINE, YOURS]),
        (YOURS, true, vec![MINE, YOURS]),
        (MINE, false, vec![YOURS]),
    ] {
        rig.send(WorkspacesIntent::SetWorkspaceMember {
            id: id.clone(),
            path: path.to_string(),
            on,
        });
        assert_eq!(saved(&rig)[0].1, json!(expected));
    }
}

#[test]
fn renaming_needs_a_name_and_deleting_the_one_shown_goes_back_to_everything() {
    let (rig, id) = with_members(&[MINE]);
    for (text, name) in [("  new  ", "new"), ("   ", "new")] {
        rig.send(WorkspacesIntent::RenameWorkspace { id: id.clone() });
        answer(&rig, text);
        assert_eq!(saved(&rig)[0].0, name);
    }

    rig.send(WorkspacesIntent::DeleteWorkspace { id });
    let number = rig.seen().dialog().number;
    rig.send(WindowIntent::AnswerDialog {
        attempt: 0,
        number,
        texts: Vec::new(),
        choice: 0,
    });
    assert_eq!(saved(&rig), []);
    assert_eq!(rig.seen().listing().active_workspace, "");
    assert_eq!(rig.seen().places.len(), 3);
}

#[test]
fn a_late_save_panel_cannot_export_a_different_workspace() {
    let (rig, _) = with_members(&[MINE]);
    let version = rig.seen().listing().workspace_generation;
    let export = || crate::api::repository_transfer::TransferIntent::ExportList {
        workspace_generation: Some(version),
        target: "/tmp/example.tsv".into(),
    };
    rig.engine.says("", "written", true);
    rig.run(export());
    assert_eq!(rig.engine.asked(&["--export", "--repo", MINE]), 1);
    let number = rig.seen().dialog().number;
    rig.run(WindowIntent::CloseDialog { number, attempt: 0 });
    rig.run(WorkspacesIntent::ShowWorkspace { id: String::new() });
    rig.run(export());
    assert_eq!(rig.engine.asked(&["--export"]), 1);
}
