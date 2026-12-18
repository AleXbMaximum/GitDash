//! A plan as its confirmation shows it: a line per repository, grouped by what will happen to it.
//!
//! Repositories that are up to date are only counted. A list of them would hide the rest.

use super::plan::{Plan, Press, Problem, Target, Verdict};
use crate::dialog::Confirmation;
use crate::operation::divergence;
use crate::operation::receipt::Receipt;
use crate::repository::identity;
use crate::repository::state::is_read_only;
use crate::wording::{commits, repositories, short_oid};
use gitdash_core::Repo;
use serde::Serialize;
use specta::Type;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct PlanView {
    pub title: String,
    /// Something that changes what applying the plan does. Most plans have none.
    pub note: Option<String>,
    pub sections: Vec<PlanSection>,
    pub footnote: String,
    /// The button that applies the plan, when it holds something to do.
    pub action: Option<String>,
    pub dismiss: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct PlanSection {
    /// Left out where the dialog's title already says it.
    pub heading: Option<String>,
    /// Whether these repositories are changed or left alone.
    pub writes: bool,
    pub entries: Vec<PlanEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct PlanEntry {
    pub path: String,
    pub name: String,
    /// A few words opposite the name.
    pub fact: String,
    /// Branches, remote names and commits, or the reason nothing is planned.
    pub detail: String,
    /// Shown instead of `detail` where an operation is the reason.
    pub receipt: Option<Receipt>,
}

fn title(plan: &Plan) -> String {
    let ready = plan.targets.iter().filter(|target| target.is_work());
    let ready = ready.count();
    let all = repositories(plan.targets.len() as i64);
    let first = plan.targets.first();
    let name = first.map_or("Repository", |target| identity::folder_name(&target.repo));
    let verb = match plan.press {
        Press::PushOne | Press::PushSelected => "Push",
        Press::SyncOne | Press::SyncSelected { .. } => "Sync",
    };
    match plan.press {
        Press::PushOne | Press::SyncOne if ready > 0 => format!("{verb} {name}?"),
        Press::PushOne | Press::SyncOne if plan.is_all_level() => {
            format!("{name} is already up to date")
        }
        Press::PushOne | Press::SyncOne => format!("{name} is not ready to {verb}"),
        _ if ready > 0 => format!("{verb} {ready} of {all}?"),
        _ if plan.is_all_level() => format!("Already up to date — {all}"),
        _ => format!("Nothing is ready to {verb} in {all}"),
    }
}

fn action(plan: &Plan) -> Option<String> {
    if !plan.has_work() {
        return None;
    }
    let mut pushes = plan.pushes();
    let only_push = pushes.next().filter(|_| pushes.next().is_none());
    let only_push = only_push.map(|repo| commits(repo.ahead));
    Some(match (plan.press, only_push) {
        (Press::PushOne, Some(commits)) => format!("Push {commits}"),
        (Press::SyncOne, Some(commits)) => format!("Sync and push {commits}"),
        (Press::SyncOne, None) => "Sync and push".to_string(),
        (Press::PushOne | Press::PushSelected, _) => "Push exact plan".to_string(),
        (Press::SyncSelected { .. }, _) => "Apply exact plan".to_string(),
    })
}

/// What is said in place of a plan when every repository is up to date.
pub fn all_level(plan: &Plan) -> Option<Confirmation> {
    let message = if plan.press.is_sync_of_selection() {
        "Fetched just now. No Pull or Push is needed."
    } else {
        "Fetched just now. Nothing needs to be pushed."
    };
    plan.is_all_level()
        .then(|| Confirmation::report(title(plan), message.to_string()))
}

impl PlanView {
    pub fn of(plan: &Plan) -> Self {
        let sync = plan.press.is_sync_of_selection();
        let mut sections = if sync {
            sync_sections(plan)
        } else {
            push_sections(plan)
        };
        sections.retain(|section| !section.entries.is_empty());
        if let [only] = sections.as_mut_slice() {
            if only.writes {
                only.heading = None;
            }
        }
        let stashes = plan.stashes_work().then_some(
            "Auto-stash: tracked changes are stashed, pulled over, then restored. The backup \
             stays whenever restoring it is incomplete.",
        );
        let footnote = if sync {
            "Fetched just now. Pull is fast-forward only and Push never uses --force. A \
             repository whose branch, upstream or commits moved since that fetch stops instead \
             of running its step."
        } else {
            "Fetched just now. Fast-forward only, and --force is never used. A repository whose \
             branch, upstream or commits moved since that fetch stops instead of pushing."
        };
        let action = action(plan);
        let dismiss = if action.is_some() { "Cancel" } else { "Close" };
        Self {
            title: title(plan),
            note: stashes.map(str::to_string),
            sections,
            footnote: footnote.to_string(),
            action,
            dismiss: dismiss.to_string(),
        }
    }
}

/// A heading, whether its repositories are changed, the verdict it gathers, and its line.
type Section = (&'static str, bool, fn(&Verdict) -> bool, fn(&Repo) -> Line);

struct Line {
    fact: String,
    detail: String,
}

fn push_sections(plan: &Plan) -> Vec<PlanSection> {
    let sections: [Section; 5] = [
        (
            "Push",
            true,
            |verdict| matches!(verdict, Verdict::Push),
            |repo| Line {
                // Said where it applies: it is this clone's mark, not a property of the press.
                fact: if is_read_only(repo) {
                    format!("{} · explicit read-only override", commits(repo.ahead))
                } else {
                    commits(repo.ahead)
                },
                detail: format!("{} · {}", destination(repo), pinned(repo)),
            },
        ),
        (
            "Remote is ahead — Pull first",
            false,
            |verdict| matches!(verdict, Verdict::Behind),
            |repo| Line {
                fact: format!("{} behind", commits(repo.behind)),
                detail: destination(repo),
            },
        ),
        (
            "History diverged",
            false,
            |verdict| matches!(verdict, Verdict::Diverged),
            |repo| Line {
                fact: both_ways(repo),
                detail: format!(
                    "{} ↔ {} · {}",
                    repo.branch,
                    repo.upstream,
                    divergence::guidance(repo).solution
                ),
            },
        ),
        (
            "Read-only — use its own Push button to override",
            false,
            |verdict| matches!(verdict, Verdict::ReadOnly),
            |repo| Line {
                fact: format!("{} waiting", commits(repo.ahead)),
                detail: format!("{} · {}", destination(repo), pinned(repo)),
            },
        ),
        UNAVAILABLE,
    ];
    let mut sections = gather(plan, &sections);
    sections.extend(problems(
        plan,
        "Blocked while fetching or pinning local state",
    ));
    sections
}

fn sync_sections(plan: &Plan) -> Vec<PlanSection> {
    let sections: [Section; 6] = [
        (
            "Pull",
            true,
            |verdict| matches!(verdict, Verdict::Pull),
            |repo| Line {
                fact: format!("{} in", commits(repo.behind)),
                detail: format!("{} ← {} · {}", repo.branch, repo.upstream, tracked(repo)),
            },
        ),
        (
            "Push",
            true,
            |verdict| matches!(verdict, Verdict::Push),
            |repo| Line {
                fact: format!("{} out", commits(repo.ahead)),
                detail: format!("{} → {} · {}", repo.branch, repo.upstream, tracked(repo)),
            },
        ),
        (
            "Uncommitted work — left alone by the protect policy",
            false,
            |verdict| matches!(verdict, Verdict::Dirty),
            |repo| Line {
                fact: format!("{} waiting", commits(repo.behind)),
                detail: format!("{} ← {}", repo.branch, repo.upstream),
            },
        ),
        (
            "History diverged",
            false,
            |verdict| matches!(verdict, Verdict::Diverged),
            |repo| Line {
                fact: both_ways(repo),
                detail: format!(
                    "{} ↔ {} · {} · {}",
                    repo.branch,
                    repo.upstream,
                    tracked(repo),
                    divergence::guidance(repo).solution
                ),
            },
        ),
        (
            "Read-only — use that repository's Push button to override",
            false,
            |verdict| matches!(verdict, Verdict::ReadOnly),
            |repo| Line {
                fact: format!("{} waiting", commits(repo.ahead)),
                detail: format!("{} → {}", repo.branch, repo.upstream),
            },
        ),
        UNAVAILABLE,
    ];
    let mut sections = gather(plan, &sections);
    sections.extend(problems(plan, "Blocked while fetching or classifying"));
    sections
}

const UNAVAILABLE: Section = (
    "Unavailable",
    false,
    |verdict| matches!(verdict, Verdict::Unavailable),
    |repo| Line {
        fact: "skipped".to_string(),
        detail: repo.skip.clone(),
    },
);

fn gather(plan: &Plan, sections: &[Section]) -> Vec<PlanSection> {
    let section = |(heading, writes, belongs, line): &Section| {
        let targets = plan
            .targets
            .iter()
            .filter(|target| belongs(&target.verdict));
        PlanSection {
            heading: Some(heading.to_string()),
            writes: *writes,
            entries: targets
                .map(|target| entry(&target.repo, line(&target.repo), None))
                .collect(),
        }
    };
    sections.iter().map(section).collect()
}

fn problems(plan: &Plan, blocked: &str) -> [PlanSection; 2] {
    let of = |which: fn(&Target) -> Option<&Problem>| {
        let problems = plan.targets.iter();
        let problems = problems.filter_map(|target| Some((&target.repo, which(target)?)));
        let entries = problems.map(|(repo, problem)| {
            let line = Line {
                fact: "not planned".to_string(),
                detail: problem.message.clone(),
            };
            entry(repo, line, problem.receipt.as_deref().cloned())
        });
        entries.collect()
    };
    let section = |heading: &str, entries| PlanSection {
        heading: Some(heading.to_string()),
        writes: false,
        entries,
    };
    [
        section(
            blocked,
            of(|target| match &target.verdict {
                Verdict::Blocked(problem) => Some(problem),
                _ => None,
            }),
        ),
        section(
            "Fetch failed",
            of(|target| match &target.verdict {
                Verdict::FetchFailed(problem) => Some(problem),
                _ => None,
            }),
        ),
    ]
}

fn entry(repo: &Repo, line: Line, receipt: Option<Receipt>) -> PlanEntry {
    PlanEntry {
        path: repo.path.clone(),
        name: repo.rel.clone(),
        fact: line.fact,
        detail: line.detail,
        receipt,
    }
}

fn both_ways(repo: &Repo) -> String {
    format!("{} local / {} remote", repo.ahead, repo.behind)
}

fn destination(repo: &Repo) -> String {
    let (remote, tracked) = (&repo.upstream_remote, &repo.upstream_remote_ref);
    format!("{} → {remote}:{tracked}", repo.branch)
}

fn tracked(repo: &Repo) -> String {
    let (remote, tracked) = (&repo.upstream_remote, &repo.upstream_remote_ref);
    format!("{remote}:{tracked} · {}", pinned(repo))
}

fn pinned(repo: &Repo) -> String {
    let name = |oid| match short_oid(oid) {
        "" => "unknown",
        short => short,
    };
    let (head, upstream) = (name(&repo.head_oid), name(&repo.upstream_oid));
    format!("HEAD {head} · upstream {upstream}")
}
