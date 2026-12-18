//! The commit graph as it is drawn: lanes, their colours, ref badges and columns.
//!
//! A row depends only on the commits above it, so the rows of a page stay the same when a deeper
//! page arrives; only the new ones need sending.

use crate::time::{self, LocalTime};
use gitdash_core::{GraphCommit, Repo};
use serde::Serialize;
use specta::Type;

/// Lanes touching a commit row above, at, and below its dot.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GraphRow {
    pub sha: String,
    pub lane: u32,
    /// Straight across the row.
    pub through: Vec<u32>,
    /// From the top edge into the dot.
    pub froms: Vec<u32>,
    /// From the dot to the bottom edge, one per parent.
    pub tos: Vec<u32>,
}

/// Assign lanes with a topological sweep; parents outside the window remain open at its edge.
pub fn rows<'a>(commits: impl IntoIterator<Item = (&'a str, &'a [String])>) -> Vec<GraphRow> {
    let mut active: Vec<Option<&str>> = Vec::new();
    let mut rows = Vec::new();
    for (sha, parents) in commits {
        let before = active.clone();
        let arriving: Vec<u32> = (0..active.len())
            .filter(|&index| active[index] == Some(sha))
            .map(|index| index as u32)
            .collect();
        let lane = match arriving.first() {
            Some(&lane) => lane as usize,
            None => free_lane(&mut active),
        };
        for &index in &arriving {
            active[index as usize] = None;
        }
        let mut tos = Vec::new();
        for (index, parent) in parents.iter().enumerate() {
            let target = match active
                .iter()
                .position(|open| *open == Some(parent.as_str()))
            {
                Some(target) => target,
                None => {
                    let target = if index == 0 && active[lane].is_none() {
                        lane
                    } else {
                        free_lane(&mut active)
                    };
                    active[target] = Some(parent.as_str());
                    target
                }
            };
            tos.push(target as u32);
        }
        let through = before
            .iter()
            .enumerate()
            .filter(|&(index, open)| {
                open.is_some()
                    && index != lane
                    && !arriving.contains(&(index as u32))
                    && active[index].is_some()
            })
            .map(|(index, _)| index as u32)
            .collect();
        rows.push(GraphRow {
            sha: sha.to_string(),
            lane: lane as u32,
            through,
            froms: arriving,
            tos,
        });
    }
    rows
}

fn free_lane(active: &mut Vec<Option<&str>>) -> usize {
    match active.iter().position(Option::is_none) {
        Some(free) => free,
        None => {
            active.push(None);
            active.len() - 1
        }
    }
}

pub fn lane_count(rows: &[GraphRow]) -> u32 {
    let lanes = rows.iter().flat_map(|row| {
        std::iter::once(row.lane)
            .chain(row.through.iter().copied())
            .chain(row.froms.iter().copied())
            .chain(row.tos.iter().copied())
    });
    lanes.max().unwrap_or(0) + 1
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum RefKind {
    Local,
    Remote,
    Tag,
}

pub fn ref_kind(repo: &Repo, name: &str) -> RefKind {
    if name.starts_with("tag: ") {
        RefKind::Tag
    } else if repo.branches.iter().any(|branch| branch == name) {
        RefKind::Local
    } else if repo.remote_branches.iter().any(|branch| branch == name) || name.contains('/') {
        RefKind::Remote
    } else {
        RefKind::Local
    }
}

pub fn ref_label(name: &str) -> &str {
    name.strip_prefix("tag: ").unwrap_or(name)
}

/// A 40-hex sha shortens to seven characters; anything else — a tag or branch name, an
/// already-short sha — reads best exactly as given. A tag such as `v1.10.0-rc1` must not be
/// announced as `v1.10.0`, very likely a different real tag. Mirrors `short` in
/// core/src/features/history/command/actions.rs.
pub fn short_sha(sha: &str) -> &str {
    if sha.len() == 40 && sha.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        &sha[..7]
    } else {
        sha
    }
}

/// `Jan 15, 12:00`, on the user's clock. Empty for no moment.
pub fn commit_time(unix: i64, local: &dyn Fn(i64) -> LocalTime) -> String {
    if unix <= 0 {
        return String::new();
    }
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let at = local(unix);
    let month = MONTHS[usize::from(at.month.clamp(1, 12)) - 1];
    format!("{month} {:02}, {:02}:{:02}", at.day, at.hour, at.minute)
}

/// How many colours the lanes cycle through.
pub const LANE_COLORS: u32 = 8;

/// Lanes beyond this clip away rather than eating the description column; a repository this
/// wide is past reading as a picture anyway.
pub const MAX_LANES: u32 = 8;

/// A row draws at most this many chips beside its subject. Measuring what fits would make the
/// collapse depend on fonts and window width; a count keeps every row predictable.
const MAX_REF_CHIPS: usize = 2;

/// One line of a lane picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Line {
    pub lane: u32,
    pub color: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct RefBadge {
    /// As git spells it, which is what an action names.
    pub name: String,
    pub label: String,
    pub kind: RefKind,
    /// The checked-out branch.
    pub current: bool,
}

/// One commit as its row draws it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct DrawnRow {
    pub sha: String,
    pub short: String,
    pub subject: String,
    pub author: String,
    pub time: String,
    pub time_hint: String,
    /// HEAD points here.
    pub head: bool,
    pub lane: Line,
    pub through: Vec<Line>,
    pub froms: Vec<Line>,
    pub tos: Vec<Line>,
    /// Drawn beside the subject.
    pub refs: Vec<RefBadge>,
    /// Behind a `+N` chip whose hint names them.
    pub more_refs: Vec<RefBadge>,
    pub more_hint: String,
}

pub fn draw(
    repo: &Repo,
    commit: &GraphCommit,
    row: &GraphRow,
    local: &dyn Fn(i64) -> LocalTime,
) -> DrawnRow {
    let line = |lane: u32| Line {
        lane,
        color: lane % LANE_COLORS,
    };
    let lines = |lanes: &[u32]| lanes.iter().copied().map(line).collect();
    let mut refs: Vec<RefBadge> = commit
        .refs
        .iter()
        .map(|name| {
            let kind = ref_kind(repo, name);
            RefBadge {
                name: name.clone(),
                label: ref_label(name).to_string(),
                kind,
                current: kind == RefKind::Local && *name == repo.branch,
            }
        })
        .collect();
    // When they overflow, the chip takes the last slot.
    let more_refs = if refs.len() > MAX_REF_CHIPS {
        refs.split_off(MAX_REF_CHIPS - 1)
    } else {
        Vec::new()
    };
    let more_hint = if more_refs.is_empty() {
        String::new()
    } else {
        let names: Vec<&str> = more_refs.iter().map(|badge| badge.name.as_str()).collect();
        format!("{} more refs: {}", more_refs.len(), names.join(", "))
    };
    DrawnRow {
        sha: commit.sha.clone(),
        short: short_sha(&commit.sha).to_string(),
        subject: commit.subject.clone(),
        author: commit.author.clone(),
        time: commit_time(commit.time, local),
        time_hint: if commit.time > 0 {
            time::absolute(local(commit.time))
        } else {
            String::new()
        },
        head: commit.head,
        lane: line(row.lane),
        through: lines(&row.through),
        froms: lines(&row.froms),
        tos: lines(&row.tos),
        refs,
        more_refs,
        more_hint,
    }
}

/// What the graph pane says around its rows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct GraphWords {
    pub whole: String,
    pub partial: String,
    /// Under a HEAD that is outside the loaded history.
    pub pinned: String,
    pub empty: String,
    pub reading: String,
    pub load_all_hint: String,
}

pub fn words(branch: &str) -> GraphWords {
    let branch = if branch.is_empty() {
        "detached HEAD"
    } else {
        branch
    };
    GraphWords {
        whole: "(the whole history, remote branches included)".to_string(),
        partial: "(remote branches included — scroll for more)".to_string(),
        pinned: format!("You are here — {branch} is outside the loaded history"),
        empty: "No commits yet".to_string(),
        reading: "Reading further back…".to_string(),
        load_all_hint: "Every commit in the repository. On a very large one this takes a moment and makes a very long list".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(sha: &str, refs: &[&str]) -> GraphCommit {
        GraphCommit {
            sha: sha.to_string(),
            refs: refs.iter().map(|name| name.to_string()).collect(),
            ..GraphCommit::default()
        }
    }

    #[test]
    fn a_row_shows_two_chips_at_most_and_colours_cycle() {
        let repo = Repo {
            branch: "main".to_string(),
            branches: vec!["main".to_string()],
            ..Repo::default()
        };
        let local = |_| LocalTime {
            year: 2026,
            month: 1,
            day: 1,
            hour: 0,
            minute: 0,
        };
        let row = GraphRow {
            lane: 9,
            ..GraphRow::default()
        };
        struct Case {
            refs: &'static [&'static str],
            inline: usize,
            hint: &'static str,
        }
        for case in [
            Case {
                refs: &["main", "tag: v1"],
                inline: 2,
                hint: "",
            },
            Case {
                refs: &["main", "origin/main", "tag: v1"],
                inline: 1,
                hint: "2 more refs: origin/main, tag: v1",
            },
        ] {
            let drawn = draw(&repo, &commit("a", case.refs), &row, &local);
            assert_eq!(drawn.refs.len(), case.inline, "{:?}", case.refs);
            assert_eq!(drawn.more_hint, case.hint, "{:?}", case.refs);
            assert!(drawn.refs[0].current && drawn.refs[0].kind == RefKind::Local);
            assert_eq!(drawn.lane, Line { lane: 9, color: 1 });
        }
    }
}
