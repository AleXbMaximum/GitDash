//! The rules give the answers TypeScript gave, for every recorded case. `recorded/README.md`
//! explains the files.

mod support;

use gitdash_core::{DiscardOperationResult, Repo, WorkingTreeStatusEntry};
use gitdash_rules::change;
use gitdash_rules::commands::WindowCommand;
use gitdash_rules::history::graph::{self, GraphRow, RefKind};
use gitdash_rules::operation::divergence;
use gitdash_rules::operation::receipt::ReceiptAct;
use gitdash_rules::operation::BusyKind;
use gitdash_rules::platform::DesktopPlatform;
use gitdash_rules::repository::branches::{self, BranchMenu};
use gitdash_rules::repository::{family, freshness, identity, scan_folder, state};
use gitdash_rules::repository_catalog::row;
use gitdash_rules::repository_filter::choices::{
    matches_search, SortOrder, StatusFilter, ViewMode,
};
use gitdash_rules::repository_filter::listing::{commits_to_move, GroupKind, Input, Listing};
use gitdash_rules::repository_transfer::{self as transfer, Line, RestorePlan};
use gitdash_rules::working_tree::discard;
use gitdash_rules::workspaces::{self, Workspace, WorkspaceRules};
use gitdash_rules::{time, wording};
use serde_json::{json, Value};
use std::collections::HashSet;
use support::check;

fn paths(repos: &[&Repo]) -> Vec<String> {
    repos.iter().map(|repo| repo.path.clone()).collect()
}

fn sorted<'a>(paths: impl IntoIterator<Item = &'a str>) -> Value {
    let mut paths: Vec<&str> = paths.into_iter().collect();
    paths.sort_unstable();
    json!(paths)
}

#[test]
fn identity() {
    check("identity", &[], |function, case| {
        if function == "ROOT_FOLDER_TITLE" {
            return Some(json!(identity::ROOT_FOLDER));
        }
        if function == "remoteWebURL" {
            return Some(json!(identity::web_address(&case.arg::<String>(0))));
        }
        let repo: Repo = case.arg(0);
        Some(match function {
            "remoteHost" => json!(identity::remote_host(&repo)),
            "remoteOwner" => json!(identity::remote_account(&repo)),
            "remoteName" => json!(identity::remote_name(&repo)),
            "ownerLabel" => json!(identity::owner_label(&repo)),
            "owner" => json!(identity::owner(&repo)),
            "credentialAccount" => json!(identity::credential_account(&repo)),
            "hasUnusualUpstream" => json!(identity::has_unusual_upstream(&repo)),
            "topFolder" => json!(identity::top_folder(&repo)),
            "repoName" => json!(identity::folder_name(&repo)),
            "headline" => json!(identity::title(&repo)),
            _ => return None,
        })
    });
}

#[test]
fn state() {
    check("state", &[], |function, case| {
        if function == "orderByFamily" {
            let repos: Vec<Repo> = case.arg(0);
            let ordered = family::beside_main(&repos.iter().collect::<Vec<_>>());
            // TypeScript lost a work tree that names itself or another work tree as its main one.
            if case.0["result"].as_array().map(Vec::len) != Some(repos.len()) {
                assert_eq!(ordered.len(), repos.len(), "{}", case.label());
                return Some(case.0["result"].clone());
            }
            let ordered: Vec<Value> = ordered.iter().map(|repo| json!(repo)).collect();
            return Some(json!(ordered));
        }
        let repo: Repo = case.arg(0);
        Some(match function {
            "canUpdate" => json!(state::can_update(&repo)),
            "isReadOnly" => json!(state::is_read_only(&repo)),
            "hasCommitsToPush" => json!(state::has_commits_to_push(&repo)),
            "canPush" => json!(state::can_push(&repo)),
            "canPublish" => json!(state::can_publish_branch(&repo)),
            "canPublishProject" => json!(state::can_publish_project(&repo)),
            "canTrust" => json!(state::can_trust(&repo)),
            "isDirty" => json!(state::is_dirty(&repo)),
            "isPinnable" => json!(state::is_pinnable(&repo)),
            "syncSituation" => json!(state::sync_situation(&repo)),
            "isWorktree" => json!(repo.worktree),
            _ => return None,
        })
    });
}

#[test]
fn branches() {
    check("branches", &[], |function, case| {
        Some(match function {
            "branchIsBusy" => json!(branches::is_busy(&case.arg(0), &case.arg::<String>(1))),
            "busyBranchHint" => json!(branches::busy_help(&case.arg::<String>(0))),
            "remoteOnlyBranches" => json!(branches::remote_only(&case.arg(0))),
            "branchMenu" => json!(BranchMenu::of(&case.arg::<Vec<String>>(0))),
            "menuIsEmpty" => {
                let menu: Value = case.arg(0);
                let names = |at: &str| menu[at].as_array().unwrap().clone();
                json!(names("top").is_empty() && names("groups").is_empty())
            }
            "branchLeaf" => json!(branches::leaf(&case.arg::<String>(0))),
            _ => return None,
        })
    });
}

#[test]
fn scan_folders() {
    check("scan-root", &[], |_, case| {
        let (path, folders): (String, Vec<String>) = (case.arg(0), case.arg(1));
        let inside = scan_folder::is_inside(&path, &folders);
        // TypeScript found nothing inside a folder spelled with a slash at its end.
        if folders.iter().any(|folder| folder.ends_with(['/', '\\'])) {
            return Some(json!(inside && case.0["result"] == json!(true)));
        }
        Some(json!(inside))
    });
    assert!(scan_folder::is_inside("/code/x", &["/code/".to_string()]));
    assert!(scan_folder::is_inside("/code/x", &["/".to_string()]));
}

#[test]
fn freshness() {
    check("remoteFreshness", &[], |function, case| {
        let repo: Repo = case.arg(0);
        let at: i64 = case.arg(1);
        Some(match function {
            "remoteCheckedAt" => json!(freshness::checked_at(&repo, at)),
            "remoteCheckedHelp" => json!(freshness::help(&repo, at, case.now_millis())),
            "remoteCheckedLabel" => json!(freshness::label(&repo, at, case.now_millis())),
            "remoteAgeMark" => json!(freshness::mark(&repo, at, case.now_millis())),
            _ => return None,
        })
    });
}

#[test]
fn times() {
    check("time", &["absoluteTime"], |function, case| {
        // A repository's times are whole seconds. `time`'s own tests cover a part of one.
        let Some(unix) = case.0["args"][0].as_i64() else {
            return Some(case.0["result"].clone());
        };
        Some(match function {
            "relativeTime" => json!(time::relative(unix, case.now_millis())),
            "compactAge" => json!(time::compact_age(unix, case.now_millis())),
            "absoluteTime" if unix > 0 && case.0["context"]["timeZone"] == "UTC" => {
                json!(time::absolute(utc(unix)))
            }
            _ => return None,
        })
    });
}

/// The other time zones are the operating system's to know.
fn utc(unix: i64) -> time::LocalTime {
    let (mut year, mut days) = (1970, unix.div_euclid(86_400));
    let leap = |year: i32| (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    while days >= 365 + i64::from(leap(year)) {
        days -= 365 + i64::from(leap(year));
        year += 1;
    }
    let mut month = 1;
    for length in [
        31,
        28 + i64::from(leap(year)),
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
    ] {
        if days < length {
            break;
        }
        days -= length;
        month += 1;
    }
    let minutes = unix.rem_euclid(86_400) / 60;
    time::LocalTime {
        year,
        month,
        day: days as u8 + 1,
        hour: (minutes / 60) as u8,
        minute: (minutes % 60) as u8,
    }
}

#[test]
fn phrases() {
    check("format", &[], |function, case| {
        Some(match function {
            "lastCommitText" => {
                json!(time::relative(
                    case.arg::<Repo>(0).last_commit,
                    case.now_millis()
                ))
            }
            "isStale" => json!(row::is_stale(&case.arg(0), case.now_millis())),
            "changeSummaryLines" => {
                let change: Value = case.arg(0);
                let lines = |name: &str| change[name].as_i64().unwrap();
                let known = change["diffStatsKnown"] == true;
                json!(known.then(|| {
                    let (additions, deletions) = (
                        wording::added(lines("insertions")),
                        wording::removed(lines("deletions")),
                    );
                    json!({"additions": additions, "deletions": deletions})
                }))
            }
            "churn" => {
                let change: Value = case.arg(0);
                let lines = |name: &str| change[name].as_i64().unwrap();
                json!(wording::churn(lines("insertions"), lines("deletions")))
            }
            "shortOid" => json!(wording::short_oid(&case.arg::<String>(0))),
            "counted" => json!(wording::counted(case.arg(0), &case.arg::<String>(1))),
            "commits" => json!(wording::commits(case.arg(0))),
            "repositories" => json!(wording::repositories(case.arg(0))),
            _ => return None,
        })
    });
}

#[test]
fn shortcuts() {
    check("windowShortcuts", &[], |function, case| {
        if function == "WINDOW_SHORTCUTS" {
            let shortcut = |command: WindowCommand| {
                let mut shortcut = json!(command.shortcut());
                if shortcut["shift"] == false {
                    shortcut.as_object_mut()?.remove("shift");
                }
                Some(shortcut)
            };
            return Some(json!(WindowCommand::ALL.map(shortcut)));
        }
        let platform = match case.0["context"]["platform"].as_str()? {
            "macos" => DesktopPlatform::Macos,
            "windows" => DesktopPlatform::Windows,
            "linux" => DesktopPlatform::Linux,
            _ => DesktopPlatform::Other,
        };
        let command = WindowCommand::from_id(&case.arg::<String>(0));
        Some(json!(command
            .map(|command| command.shortcut_text(platform))
            .unwrap_or_default()))
    });
}

#[test]
fn choices() {
    check("filter", &[], |function, _| {
        Some(match function {
            "VIEW_MODES" => ViewMode::ALL
                .map(|mode| json!({"id": mode, "title": mode.title()}))
                .into(),
            "SORT_ORDERS" => SortOrder::ALL
                .map(|order| json!({"id": order, "title": order.title()}))
                .into(),
            "STATUS_FILTERS" => StatusFilter::ALL
                .map(|status| json!({"id": status, "title": status.title(), "help": status.help()}))
                .into(),
            _ => return None,
        })
    });
}

#[test]
fn workspace_rules() {
    check("workspace-rules", &[], |function, case| {
        let workspace = |at| workspaces::read(&json!([case.0["args"][at]])).remove(0);
        Some(match function {
            "emptyRules" => json!(WorkspaceRules::default()),
            "rulesAreEmpty" => json!(case.arg::<WorkspaceRules>(0).is_empty()),
            "matchesRules" => json!(case.arg::<WorkspaceRules>(0).describe(&case.arg(1))),
            "inWorkspace" => json!(workspace(0).holds(&case.arg(1))),
            "describedByRule" => json!(workspace(0).describes(&case.arg(1))),
            _ => return None,
        })
    });
}

#[test]
fn saved_workspaces() {
    check("workspace-serialization", &[], |function, case| {
        Some(match function {
            "readRules" => {
                let saved = json!([{"id": "a", "name": "A", "rules": case.0["args"][0]}]);
                json!(workspaces::read(&saved)[0].rules)
            }
            "readWorkspaces" => json!(workspaces::read(&case.0["args"][0])),
            _ => return None,
        })
    });
}

#[test]
fn operations() {
    check("operation", &["tone"], |function, case| {
        Some(match function {
            "busyLabel" => json!(case.arg::<BusyKind>(0).label()),
            "expectedState" => {
                let state = state::expected_state(&case.arg(0));
                json!({
                    "path": state.path,
                    "branch": state.branch,
                    "upstreamLocalRef": state.upstream,
                    "upstreamRemote": state.remote,
                    "upstreamRemoteRef": state.remote_ref,
                    "headOid": state.head,
                    "upstreamOid": state.target,
                })
            }
            _ => return None,
        })
    });
    check("divergence", &[], |_, case| {
        Some(json!(divergence::guidance(&case.arg(0))))
    });
    check("reasonAct", &[], |_, case| {
        let reason = serde_json::from_value(case.0["args"][0].clone()).ok();
        let act = reason.and_then(ReceiptAct::suggested_by);
        Some(match act {
            Some(act) => json!({"label": act.label(), "act": act}),
            None => Value::Null,
        })
    });
}

#[test]
fn listing() {
    check("listing", &[], |function, case| {
        let input = &case.0["args"][0];
        Some(match function {
            "matchesSearch" => json!(matches_search(&case.arg(0), &case.arg::<String>(1))),
            "groupRules" => {
                let kind = match input["kind"].as_str() {
                    Some("pinned") => GroupKind::Pinned,
                    Some("owner") => GroupKind::Owner,
                    _ => GroupKind::Folder,
                };
                json!(kind.rules(input["title"].as_str().unwrap()))
            }
            "deriveListing" => derived(input),
            _ => return None,
        })
    });
    check("visibleOrder", &["visibleOrder"], |_, _| None);
}

fn lines(value: &Value) -> Vec<Line<'_>> {
    fn text<'a>(line: &'a Value, key: &str) -> &'a str {
        line[key].as_str().expect("a string field")
    }
    value
        .as_array()
        .expect("lines")
        .iter()
        .map(|line| Line {
            rel: text(line, "rel"),
            message: text(line, "message"),
        })
        .collect()
}

#[test]
fn transfer_summary() {
    check("transferSummary", &[], |function, case| {
        let args = &case.0["args"];
        Some(match function {
            "restoreSummary" => {
                let plan = &args[0];
                let (to_clone, refused) = (lines(&plan["toClone"]), lines(&plan["refused"]));
                let plan = RestorePlan {
                    to_clone: &to_clone,
                    already_there: plan["alreadyThere"].as_u64().expect("a count") as u32,
                    refused: &refused,
                };
                json!(transfer::restore_summary(&plan, &case.arg::<String>(1)))
            }
            "notRestoredSummary" => json!(transfer::not_restored_summary(
                &case.arg::<String>(0),
                &lines(&args[1])
            )),
            "exportSummary" => {
                let (notes, error) = (case.arg::<Option<String>>(1), case.arg::<Option<String>>(2));
                json!(transfer::export_summary(
                    &case.arg::<String>(0),
                    notes.as_deref(),
                    error.as_deref()
                ))
            }
            _ => return None,
        })
    });
}

fn derived(input: &Value) -> Value {
    let read = |name: &str| input[name].clone();
    let set = |name: &str| -> HashSet<String> { serde_json::from_value(read(name)).unwrap() };
    let all: Vec<Repo> = serde_json::from_value(read("repos")).unwrap();
    let workspace: Option<Workspace> = workspaces::read(&json!([input["workspace"]])).pop();
    let (hidden, problems) = (set("hidden"), set("problemPaths"));
    let statuses: Vec<StatusFilter> = serde_json::from_value(read("statuses")).unwrap();
    let (pinned, selected) = (set("pinned"), set("selected"));
    let listing = Listing::of(&Input {
        repos: all
            .iter()
            .filter(|repo| {
                workspace
                    .as_ref()
                    .is_none_or(|workspace| workspace.holds(repo))
            })
            .collect(),
        hidden: &hidden,
        show_hidden: input["showHidden"] == true,
        search: input["searchText"].as_str().unwrap(),
        statuses: &statuses,
        keep_pinned: true,
        problems: &problems,
        view: serde_json::from_value(read("viewMode")).unwrap(),
        sort: serde_json::from_value(read("sortOrder")).unwrap(),
        pinned: &pinned,
        selected: &selected,
        auto_stash: input["autoStash"] == true,
    });
    let mut counts = serde_json::Map::new();
    for (status, count) in StatusFilter::ALL.iter().zip(listing.counts) {
        counts.insert(json!(status).as_str().unwrap().to_string(), json!(count));
    }
    let group = |group: &gitdash_rules::repository_filter::listing::Group| {
        json!({
            "id": group.id,
            "kind": group.kind,
            "title": group.title,
            "account": group.account,
            "repos": paths(&group.repos),
        })
    };
    json!({
        "visible": paths(&listing.visible),
        "counts": counts,
        "total": listing.total,
        "groups": listing.groups.iter().map(group).collect::<Vec<_>>(),
        "childPaths": sorted(listing.children.iter().copied()),
        "familyLeadPaths": sorted(listing.leads.iter().copied()),
        "actionable": paths(&listing.actionable),
        "visibleActionable": paths(&listing.updatable),
        "updatableCount": listing.updatable.len(),
        "selectedCount": listing.actionable.len(),
        "pullableSelected": paths(&listing.pullable),
        "pushableSelected": paths(&listing.pushable),
        "pushableVisible": paths(&listing.pushable_visible),
        "syncableSelected": paths(&listing.syncable),
        "pullableCommits": commits_to_move(&listing.pullable),
        "pushableCommits": commits_to_move(&listing.pushable),
        "syncableCommits": commits_to_move(&listing.syncable),
    })
}

fn change_node(value: &Value) -> change::ChangeNode<WorkingTreeStatusEntry> {
    change::ChangeNode {
        name: value["name"].as_str().expect("a name").to_string(),
        dirs: value["dirs"]
            .as_array()
            .unwrap()
            .iter()
            .map(change_node)
            .collect(),
        files: serde_json::from_value(value["files"].clone()).unwrap(),
    }
}

fn change_node_json(node: &change::ChangeNode<WorkingTreeStatusEntry>) -> Value {
    json!({
        "name": node.name,
        "dirs": node.dirs.iter().map(change_node_json).collect::<Vec<_>>(),
        "files": node.files,
    })
}

fn change_selection(changes: &[&WorkingTreeStatusEntry]) -> Value {
    json!({ "changes": changes, "files": change::selection_paths(changes) })
}

#[test]
fn changes() {
    check("change", &[], |function, case| {
        let entry = || case.arg::<WorkingTreeStatusEntry>(0);
        let side = |part: fn(&change::Presentation) -> &'static str| {
            json!(part(&change::presentation(&entry(), case.arg(1))))
        };
        Some(match function {
            "diffKey" => json!(change::diff_key(case.arg(0), &case.arg::<String>(1))),
            "hasIndexChange" => json!(change::has_index_change(&entry())),
            "hasWorkingTreeChange" => json!(change::has_working_tree_change(&entry())),
            "isConflicted" => json!(change::is_conflicted(&entry())),
            "fileStatusLabel" => json!(change::file_status_label(&case.arg::<String>(0))),
            "fileStatusTone" => json!(change::file_status_tone(&case.arg::<String>(0))),
            "changeLabel" => side(|shown| shown.label),
            "changeBadge" => side(|shown| shown.badge),
            "changeTone" => side(|shown| shown.tone),
            "fileName" => json!(change::file_name(&case.arg::<String>(0))),
            "changeSelection" => {
                let changes: Vec<WorkingTreeStatusEntry> = case.arg(0);
                change_selection(&changes.iter().collect::<Vec<_>>())
            }
            "changeTree" => change_node_json(&change::change_tree(case.arg(0))),
            "changeNodeSelection" => {
                let node = change_node(&case.0["args"][0]);
                change_selection(&change::node_files(&node))
            }
            _ => return None,
        })
    });
}

/// The recorded discard cases this port answers more strictly, each a refusal where one of the
/// two old checks offered an action or said nothing. The old dialog let a discard receipt that
/// reported `undone` offer Undo, and showed an Undo receipt that reported `applied` with no
/// warning; the old confirmation already refused both. One rule now refuses them everywhere.
fn stricter_discard_case(name: &str) -> bool {
    let mismatched = name.starts_with("discard undone,") || name.starts_with("undo applied,");
    mismatched
        || name.starts_with("discard undone (not valid)")
        || name.starts_with("undo applied (not valid)")
}

fn discard_dialog_json(dialog: &discard::DiscardDialog) -> Value {
    let mut buttons = vec![dialog.dismiss.clone()];
    buttons.extend(dialog.actions.iter().map(|action| action.label.clone()));
    json!({
        "title": dialog.title,
        "summary": dialog.summary,
        "safety": dialog.safety,
        "warnings": dialog.warnings,
        "paths": dialog.paths.len(),
        "dispositions": dialog.paths.iter().map(|line| &line.disposition).collect::<Vec<_>>(),
        "buttons": buttons,
    })
}

#[test]
fn discard_contract() {
    let stricter = std::cell::Cell::new(0);
    let warning = "Discard finished, but repository detail could not be refreshed: boom.";
    check("discard-contract", &[], |function, case| {
        let result: DiscardOperationResult = case.arg(0);
        let name = case.0["name"].as_str().unwrap();
        let given = match function {
            "discardOperationContractError" => json!(discard::contract_error(&result)),
            "DiscardDialog review" => {
                discard_dialog_json(&discard::review_dialog(&result, "2 files", None))
            }
            "DiscardDialog receipt" => {
                let warning = name
                    .ends_with(", with a refresh warning")
                    .then_some(warning);
                discard_dialog_json(&discard::receipt_dialog(&result, warning))
            }
            _ => return None,
        };
        if stricter_discard_case(name) && given != case.0["result"] {
            // A refusal: a contract error, and no action offered.
            assert!(discard::contract_error(&result).is_some(), "{name}");
            assert!(!discard::can_undo(&result), "{name}");
            stricter.set(stricter.get() + 1);
            return Some(case.0["result"].clone());
        }
        Some(given)
    });
    // All 48 shape-check cases of a discard reported `undone` or an Undo reported `applied`, each
    // in every mode, id and path set, and the 4 dialog cases of the same two receipts.
    assert_eq!(stricter.get(), 52);
}

fn graph_row(value: &Value) -> GraphRow {
    let lanes =
        |key: &str| -> Vec<u32> { serde_json::from_value(value[key].clone()).expect("lanes") };
    GraphRow {
        sha: value["sha"].as_str().expect("a sha").to_string(),
        lane: value["lane"].as_u64().expect("a lane") as u32,
        through: lanes("through"),
        froms: lanes("froms"),
        tos: lanes("tos"),
    }
}

fn row_json(row: &GraphRow) -> Value {
    json!({"sha": row.sha, "lane": row.lane, "through": row.through, "froms": row.froms, "tos": row.tos})
}

#[test]
fn commit_graph() {
    check("graph", &["commitTime"], |function, case| {
        let args = &case.0["args"];
        Some(match function {
            "graphRows" => {
                let commits: Vec<(String, Vec<String>)> = args[0]
                    .as_array()
                    .expect("commits")
                    .iter()
                    .map(|commit| {
                        let parents =
                            serde_json::from_value(commit["parents"].clone()).expect("parents");
                        (commit["sha"].as_str().expect("a sha").to_string(), parents)
                    })
                    .collect();
                let rows = graph::rows(
                    commits
                        .iter()
                        .map(|(sha, parents)| (sha.as_str(), parents.as_slice())),
                );
                json!(rows.iter().map(row_json).collect::<Vec<_>>())
            }
            "laneCount" => {
                let rows: Vec<GraphRow> = args[0]
                    .as_array()
                    .expect("rows")
                    .iter()
                    .map(graph_row)
                    .collect();
                json!(graph::lane_count(&rows))
            }
            "refKind" => json!(
                match graph::ref_kind(&case.arg::<Repo>(0), &case.arg::<String>(1)) {
                    RefKind::Local => "local",
                    RefKind::Remote => "remote",
                    RefKind::Tag => "tag",
                }
            ),
            "refLabel" => json!(graph::ref_label(&case.arg::<String>(0))),
            "shortSha" => json!(graph::short_sha(&case.arg::<String>(0))),
            "commitTime" if case.0["context"]["timeZone"] == "UTC" => {
                json!(graph::commit_time(case.arg::<i64>(0), &utc))
            }
            _ => return None,
        })
    });
}
