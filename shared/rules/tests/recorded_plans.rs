//! Compare Push and Sync plans with the TypeScript recordings and flag deliberate changes.
//!
//! TypeScript kept a list per outcome. Here each repository has one verdict, so the lists are made
//! from the verdicts to compare them, and the verdicts from the lists.

mod support;

use gitdash_core::{OpResult, Repo};
use gitdash_rules::operation::receipt::Receipt;
use gitdash_rules::remote_sync::plan::{Fetched, Plan, Press, Problem, Target, Verdict};
use gitdash_rules::remote_sync::plan_view::{self, PlanEntry, PlanSection, PlanView};
use gitdash_rules::remote_sync::resolution::{self, Method};
use serde_json::{json, Value};
use std::cell::Cell;
use std::collections::HashMap;
use support::{check, Case};

/// The list TypeScript put a repository in.
fn list(verdict: &Verdict) -> &'static str {
    match verdict {
        Verdict::Pull => "pulls",
        Verdict::Push => "pushes",
        Verdict::Level => "equal",
        Verdict::Behind => "behind",
        Verdict::Dirty => "protectedDirty",
        Verdict::Diverged => "diverged",
        Verdict::ReadOnly => "readonlyPushes",
        Verdict::Unavailable => "unavailable",
        Verdict::Blocked(_) => "fetchBlocked",
        Verdict::FetchFailed(_) => "fetchFailures",
    }
}

fn press(function: &str, arg: &Value) -> Press {
    match (function.contains("ync"), arg["pushReadOnly"].as_bool()) {
        (true, _) => Press::SyncSelected {
            auto_stash: arg["dirtyPolicy"] == "stash",
        },
        (false, Some(true)) => Press::PushOne,
        (false, _) => Press::PushSelected,
    }
}

fn repos(value: &Value) -> Vec<Repo> {
    serde_json::from_value(value.clone()).expect("repositories")
}

fn receipt(value: &Value) -> Option<Receipt> {
    let result: Option<OpResult> = serde_json::from_value(value.clone()).expect("a result");
    result.as_ref().map(Receipt::from)
}

#[test]
fn classification_preserves_recorded_results_except_a_changed_remote_url() {
    check("planClassification", VERDICTS, |function, case| {
        if !function.starts_with("classify") {
            return None;
        }
        let arg = &case.0["args"][0];
        let by_path = |pairs: &Value| -> HashMap<String, Repo> {
            serde_json::from_value::<Vec<(String, Repo)>>(pairs.clone())
                .expect("pairs")
                .into_iter()
                .collect()
        };
        let read = arg["probeSucceeded"] == true;
        let failure = arg["probeFailure"].as_str().unwrap_or_default();
        let results: Vec<(String, OpResult)> =
            serde_json::from_value(arg["results"].clone()).expect("pairs");
        let fetched = Fetched {
            pressed: repos(&arg["original"]),
            fresh: if read {
                Ok(by_path(&arg["fresh"]))
            } else {
                Err(failure.to_string())
            },
            results: results.into_iter().collect(),
            no_result: arg["missingResultMessage"].as_str().unwrap().to_string(),
        };
        let plan = Plan::of(press(function, arg), &fetched);

        let expected = &case.0["result"];
        // The old classifier allowed a different remote behind the same name.
        // Preserve the original recording and verify the stricter decision.
        if case.0["name"] == "pressed state vs fetched reading: the remote url only" {
            assert_eq!(expected["unchangedSincePress"], true);
            assert!(!plan.unchanged_since_press && plan.requires_review);
            assert!(!plan.has_work() && !plan.is_routine());
            assert_eq!(plan.targets.len(), 1);
            assert_eq!(plan.targets[0].repo, fetched.pressed[0]);
            assert!(matches!(&plan.targets[0].verdict, Verdict::Blocked(_)));
            return Some(expected.clone());
        }
        if read {
            assert_eq!(
                json!(plan.unchanged_since_press),
                expected["unchangedSincePress"],
                "{}",
                case.label()
            );
        } else {
            // TypeScript was given fresh readings beside a failed read here. The app never did.
            assert!(!plan.unchanged_since_press, "{}", case.label());
        }
        compare(&plan, case, &fetched);
        Some(expected.clone())
    });
}

/// Every list TypeScript made holds the same repositories for the same reasons, in order.
fn compare(plan: &Plan, case: &Case, fetched: &Fetched) {
    let lists = case.0["result"].as_object().expect("a plan");
    let paths = plan.targets.iter().map(|target| target.repo.path.as_str());
    let targets = lists["targets"].as_array().expect("targets");
    let before = targets.iter().filter_map(|target| target["path"].as_str());
    assert!(paths.eq(before), "{}", case.label());
    // Of each repository the recording keeps what tells one reading from another.
    let short = |repo: &Repo| {
        let fresh = fetched.fresh.as_ref().ok();
        let fresh = fresh.and_then(|fresh| fresh.get(&repo.path)) == Some(repo);
        json!({
            "path": repo.path,
            "ahead": repo.ahead,
            "behind": repo.behind,
            "headOid": repo.head_oid,
            "source": if fresh { "fresh" } else { "original" },
        })
    };
    let mut found = 0;
    for (name, entries) in lists
        .iter()
        .filter(|(name, list)| list.is_array() && *name != "targets")
    {
        let matching = plan.targets.iter();
        let matching: Vec<&Target> = matching
            .filter(|target| list(&target.verdict) == name)
            .collect();
        let entries = entries.as_array().expect("a list");
        assert_eq!(matching.len(), entries.len(), "{}: {name}", case.label());
        found += entries.len();
        for (target, entry) in matching.iter().zip(entries) {
            let mut repo = entry.get("repo").unwrap_or(entry).clone();
            if fetched.fresh.is_err() {
                repo["source"] = json!("original");
            }
            assert_eq!(short(&target.repo), repo, "{}: {name}", case.label());
            if let Verdict::Blocked(problem) | Verdict::FetchFailed(problem) = &target.verdict {
                assert_eq!(json!(problem.message), entry["message"], "{}", case.label());
                let before = receipt(&entry["result"]);
                assert_eq!(
                    problem.receipt.as_deref(),
                    before.as_ref(),
                    "{}",
                    case.label()
                );
            }
        }
    }
    assert_eq!(found, plan.targets.len(), "{}", case.label());
}

const VERDICTS: &[&str] = &[
    "pushPlanIsAllClear",
    "syncPlanIsAllClear",
    "pushPlanIsRoutine",
    "syncPlanIsRoutine",
    "pushPlanAppliesAtOnce",
    "syncPlanAppliesAtOnce",
];

/// Plans whose lists disagree with their targets, or with what was pressed. `Plan::of` cannot make
/// one.
const CONTRADICTORY: &[&str] = &[
    "a target missing from equal",
    "equal holds a stranger of the same length",
    "equal longer than targets",
    "duplicates in equal hide a missing target",
    "the same repository twice in targets and equal",
    "the same repository twice",
    "a read-only repository pushing without the override",
    "a read-only repository pushing without the override; unchanged since press true",
];

#[test]
fn judged_as_before() {
    let classifiers = ["classifyPushPlan", "classifySyncPlan"];
    let contradictory = Cell::new(0);
    check("planClassification", &classifiers, |function, case| {
        if !VERDICTS.contains(&function) {
            return None;
        }
        if CONTRADICTORY.contains(&case.0["name"].as_str().unwrap_or_default()) {
            contradictory.set(contradictory.get() + 1);
            return Some(case.0["result"].clone());
        }
        let arg = &case.0["args"][0];
        let plan = Plan {
            press: press(function, arg),
            targets: targets(arg),
            requires_review: false,
            unchanged_since_press: arg["unchangedSincePress"] == true,
        };
        Some(json!(match &function[8..] {
            "IsAllClear" => plan.is_all_level(),
            "IsRoutine" => plan.is_routine(),
            _ => plan.applies_at_once(),
        }))
    });
    assert_eq!(contradictory.get(), 9);
}

fn targets(lists: &Value) -> Vec<Target> {
    let problem = |entry: &Value| Problem {
        message: entry["message"].as_str().unwrap_or_default().to_string(),
        receipt: receipt(entry.get("result").unwrap_or(&Value::Null)).map(Box::new),
    };
    let verdicts: [fn(Problem) -> Verdict; 10] = [
        |_| Verdict::Pull,
        |_| Verdict::Push,
        |_| Verdict::Level,
        |_| Verdict::Behind,
        |_| Verdict::Dirty,
        |_| Verdict::Diverged,
        |_| Verdict::ReadOnly,
        |_| Verdict::Unavailable,
        Verdict::Blocked,
        Verdict::FetchFailed,
    ];
    let of = |verdict: fn(Problem) -> Verdict| {
        let entries = lists[list(&verdict(problem(&Value::Null)))].as_array();
        let entries = entries.cloned().unwrap_or_default().into_iter();
        entries.map(move |entry| {
            let repo = entry.get("repo").unwrap_or(&entry).clone();
            Target {
                repo: serde_json::from_value(repo).expect("a repository"),
                verdict: verdict(problem(&entry)),
            }
        })
    };
    verdicts.into_iter().flat_map(of).collect()
}

fn built(press: Press, lists: &Value) -> Plan {
    // In the order of the targets, which the first one of a row's plan depends on.
    let mut targets = targets(lists);
    let order = repos(&lists["targets"]);
    let place = |target: &Target| order.iter().position(|repo| repo.path == target.repo.path);
    targets.sort_by_key(place);
    Plan {
        press,
        targets,
        requires_review: false,
        unchanged_since_press: false,
    }
}

/// What the dialog for this plan says, as it was recorded.
fn plan_says(plan: &Plan) -> Value {
    let level = plan.is_all_level();
    let view = PlanView::of(plan);
    let entries = |section: &PlanSection| -> Vec<Value> {
        let entry = |entry: &PlanEntry| {
            let receipt = entry.receipt.as_ref();
            let detail = receipt.map_or(&entry.detail, |receipt| &receipt.message);
            json!({ "name": entry.name, "fact": entry.fact, "detail": detail })
        };
        section.entries.iter().map(entry).collect()
    };
    let section = |section: &PlanSection| {
        json!({
            "heading": section.heading,
            "writes": section.writes,
            "entries": entries(section),
        })
    };
    let sections: Vec<Value> = view.sections.iter().map(section).collect();
    json!({
        "title": view.title,
        "message": plan_view::all_level(plan).map(|report| report.message),
        "note": view.note.filter(|_| !level),
        "sections": if level { json!([]) } else { json!(sections) },
        "footnote": (!level).then_some(view.footnote),
        "actions": view.action.into_iter().collect::<Vec<_>>(),
        "starts": plan.is_routine(),
        "closes": level,
    })
}

fn resolution_says(press: resolution::Press, repo: &Repo) -> Value {
    let choices = resolution::choices(press, repo);
    json!({
        "title": resolution::title(press, repo),
        "message": resolution::message(press, repo),
        "note": null,
        "sections": [],
        "footnote": null,
        "actions": choices.into_iter().map(|(_, label)| label).collect::<Vec<_>>(),
        "starts": false,
        "closes": false,
    })
}

/// The recording lists every button, the one that closes first, and the countdown by name.
fn recorded_dialog(case: &Case) -> Value {
    let mut said = case.0["result"].clone();
    let buttons = said["buttons"].as_array().cloned().unwrap_or_default();
    let labels: Vec<Value> = buttons
        .iter()
        .skip(1)
        .map(|one| one["label"].clone())
        .collect();
    said["actions"] = json!(labels);
    said["starts"] = json!(said["countdown"] == "starts");
    said["closes"] = json!(said["countdown"] == "closes");
    let said = said.as_object_mut().expect("a dialog");
    said.remove("buttons");
    said.remove("countdown");
    json!(said)
}

#[test]
fn dialogs_say_the_same() {
    let workflow = ["planResolution", "syncWith"];
    let compared = Cell::new(0);
    check("remoteSyncDialogs", &workflow, |function, case| {
        let method = match case.0["args"][1].as_str() {
            Some("rebase") => Method::Rebase,
            _ => Method::Merge,
        };
        let said = match function {
            "PushPlanDialog" => {
                let lists = &case.0["args"][0];
                let press = match (&case.0["args"][1], case.0["args"][2] == true) {
                    (_, false) => Press::PushSelected,
                    (intent, _) if intent == "sync" => Press::SyncOne,
                    _ => Press::PushOne,
                };
                plan_says(&built(press, lists))
            }
            "SyncPlanDialog" => {
                let lists = &case.0["args"][0];
                plan_says(&built(press("syncPlan", lists), lists))
            }
            "SyncResolutionDialog" => {
                resolution_says(resolution::Press::Resolve, &case.arg::<Repo>(0))
            }
            "PullMethodDialog" => {
                resolution_says(resolution::Press::Pull(method), &case.arg::<Repo>(0))
            }
            _ => return None,
        };
        compared.set(compared.get() + 1);
        assert_eq!(said, recorded_dialog(case), "{}", case.label());
        Some(case.0["result"].clone())
    });
    assert_eq!(compared.get(), 73);
}

/// The receipt a resolution leaves where it cannot go on.
#[test]
fn resolutions_stop_with_the_same_words() {
    let dialogs = [
        "PushPlanDialog",
        "SyncPlanDialog",
        "SyncResolutionDialog",
        "PullMethodDialog",
    ];
    check("remoteSyncDialogs", &dialogs, |function, case| {
        let arg = &case.0["args"][0];
        let repo: Repo = serde_json::from_value(arg["repo"].clone()).ok()?;
        match function {
            "planResolution" => {
                let press = match case.0["args"][1].as_str() {
                    Some("Pull") => resolution::Press::Pull(Method::Merge),
                    _ => resolution::Press::Resolve,
                };
                let stopped = match &arg["fresh"] {
                    _ if arg["fetch"] != "fetched" => None,
                    Value::String(reason) => Some(resolution::not_read_again(press, &repo, reason)),
                    fresh => match repos(fresh).first() {
                        None => Some(resolution::disappeared(press, &repo)),
                        Some(fresh) => resolution::refusal(press, fresh),
                    },
                };
                let no_upstream = repo.upstream.is_empty();
                let error = no_upstream.then(|| resolution::no_upstream(&repo));
                let recorded = &case.0["result"];
                assert_eq!(
                    json!(stopped),
                    message_of(&recorded["receipt"]),
                    "{}",
                    case.label()
                );
                assert_eq!(json!(error), recorded["error"], "{}", case.label());
                let planned = arg["fetch"] == "fetched" && stopped.is_none();
                assert_eq!(json!(planned), recorded["planned"], "{}", case.label());
            }
            "syncWith" => {
                let method = match case.0["args"][1].as_str() {
                    Some("rebase") => Method::Rebase,
                    _ => Method::Merge,
                };
                let integrated: OpResult =
                    serde_json::from_value(arg["integrated"].clone()).ok()?;
                let current: Option<Repo> = serde_json::from_value(arg["current"].clone()).ok()?;
                let push: Option<OpResult> = serde_json::from_value(arg["push"].clone()).ok()?;
                let current = current.as_ref();
                let error = arg["error"].as_str();
                let said = if !resolution::is_integrated(&integrated) {
                    None
                } else {
                    match resolution::check_before_push(method, &repo, &integrated, current) {
                        Err(reason) => Some(reason),
                        Ok(()) if !resolution::pushes_after(&repo) => None,
                        Ok(()) => Some(match &push {
                            Some(push) => resolution::pushed(method, &integrated, push),
                            None => resolution::push_said_nothing(method, &integrated, error),
                        }),
                    }
                };
                assert_eq!(
                    json!(said),
                    message_of(&case.0["result"]),
                    "{}",
                    case.label()
                );
            }
            _ => return None,
        }
        Some(case.0["result"].clone())
    });
}

fn message_of(receipt: &Value) -> Value {
    receipt.get("message").cloned().unwrap_or(Value::Null)
}
