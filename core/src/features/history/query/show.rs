//! One commit in full (--show): the metadata and per-file churn behind the graph's
//! expanded row. Read-only — `git show` and `git diff` are queries here.

use crate::domain::repository::Repo;
use crate::git;
use crate::support::json::{self, Obj};
use std::collections::HashMap;
use std::path::Path;

/// Also the wire shape: the JSON is written from these fields and ts-rs exports
/// `app/src/client/generated/engine/CommitDetail.ts` from the same declaration.
#[derive(Default)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(export, export_to = "../../app/src/client/generated/engine/")
)]
#[cfg_attr(feature = "wire", derive(serde::Serialize, serde::Deserialize))]
pub struct CommitDetail {
    pub sha: String,
    pub short: String,
    pub parents: Vec<String>,
    pub author: String,
    pub email: String,
    /// unix timestamp of the commit
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub time: i64,
    /// Ref decorations, spelled the same way as `GraphCommit::refs`
    pub refs: Vec<String>,
    pub subject: String,
    /// The message body below the subject, verbatim; empty for a one-line message
    pub body: String,
    pub files: Vec<CommitFile>,
}

#[derive(Default)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(export, export_to = "../../app/src/client/generated/engine/")
)]
#[cfg_attr(feature = "wire", derive(serde::Serialize, serde::Deserialize))]
pub struct CommitFile {
    pub file: String,
    /// git's own letter for what happened: `A`, `M`, `D`…
    pub status: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub insertions: i64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub deletions: i64,
    pub binary: bool,
}

impl CommitFile {
    pub fn to_json(&self) -> String {
        Obj::new()
            .s("file", &self.file)
            .s("status", &self.status)
            .n("insertions", self.insertions)
            .n("deletions", self.deletions)
            .b("binary", self.binary)
            .done()
    }
}

impl CommitDetail {
    pub fn to_json(&self) -> String {
        let files: Vec<String> = self.files.iter().map(CommitFile::to_json).collect();
        Obj::new()
            .s("sha", &self.sha)
            .s("short", &self.short)
            .arr("parents", &self.parents)
            .s("author", &self.author)
            .s("email", &self.email)
            .n("time", self.time)
            .arr("refs", &self.refs)
            .s("subject", &self.subject)
            .s("body", &self.body)
            .raw("files", &json::raw_array(&files))
            .done()
    }
}

/// None = no such commit in this repository.
pub fn collect(repo: &Repo, sha: &str) -> Option<CommitDetail> {
    let dir = Path::new(&repo.path);

    // The body (%b) sits last precisely because it is the one field free to contain
    // anything, newlines included: everything before it splits on the separator, and
    // whatever remains after the eighth is the body verbatim.
    //
    // --end-of-options is load-bearing, not politeness: the sha arrives verbatim from
    // argv, git log is diff porcelain, and an option-shaped value like --output=<file>
    // would otherwise be taken as git's own flag and **overwrite that file** — on the one
    // path this tool documents as safe to run anywhere.
    let meta = git::command::run(
        dir,
        &[
            "log",
            "-1",
            "--pretty=format:%H\u{1f}%h\u{1f}%P\u{1f}%an\u{1f}%ae\u{1f}%at\u{1f}%D\u{1f}%s\u{1f}%b",
            "--end-of-options",
            sha,
        ],
    );
    if !meta.ok() {
        return None;
    }

    let mut it = meta.stdout.splitn(9, '\u{1f}');
    let full = it.next()?.trim().to_string();
    if full.is_empty() {
        return None;
    }
    let short = it.next()?.to_string();
    let parents: Vec<String> = it
        .next()?
        .split_whitespace()
        .map(|s| s.to_string())
        .collect();
    let author = it.next()?.to_string();
    let email = it.next()?.to_string();
    let time = it.next()?.parse().unwrap_or(0);
    let (_, refs) = super::detail::parse_refs(it.next()?);
    let subject = it.next()?.to_string();
    let body = it.next().unwrap_or("").trim_end().to_string();

    let files = files(dir, &full, &parents);
    Some(CommitDetail {
        sha: full,
        short,
        parents,
        author,
        email,
        time,
        refs,
        subject,
        body,
        files,
    })
}

/// Per-file churn. A merge is diffed against its **first parent** — the "what did this
/// merge bring in" reading, and what other graph tools show; the default combined diff
/// prints next to nothing for a clean merge. `--no-renames` keeps both outputs to one
/// plain path per line: a rename shows as its D and A halves rather than as the
/// `old => new` spellings, which numstat and name-status format differently from each
/// other.
fn files(dir: &Path, sha: &str, parents: &[String]) -> Vec<CommitFile> {
    let base = format!("{sha}^1");
    let (numstat, names) = if parents.len() > 1 {
        (
            git::command::run(dir, &["diff", "--numstat", "--no-renames", &base, sha]),
            git::command::run(dir, &["diff", "--name-status", "--no-renames", &base, sha]),
        )
    } else {
        // git show diffs a root commit against the empty tree, so this arm covers both an
        // ordinary commit and the very first one
        (
            git::command::run(
                dir,
                &["show", sha, "--numstat", "--format=", "--no-renames"],
            ),
            git::command::run(
                dir,
                &["show", sha, "--name-status", "--format=", "--no-renames"],
            ),
        )
    };

    // name-status: "M\tpath" — the letter that names each change
    let mut status: HashMap<String, String> = HashMap::new();
    for line in names.lines() {
        if let Some((s, path)) = line.split_once('\t') {
            status.insert(path.to_string(), s.trim().to_string());
        }
    }

    // numstat: "12\t3\tpath", with "-\t-\tpath" for a binary file
    numstat
        .lines()
        .filter_map(|line| {
            let mut it = line.splitn(3, '\t');
            let ins = it.next()?;
            let del = it.next()?;
            let file = it.next()?.to_string();
            let binary = ins == "-";
            Some(CommitFile {
                status: status.get(&file).cloned().unwrap_or_else(|| "M".into()),
                insertions: if binary { 0 } else { ins.parse().unwrap_or(0) },
                deletions: if binary { 0 } else { del.parse().unwrap_or(0) },
                binary,
                file,
            })
        })
        .collect()
}

pub fn to_json(repo: &Repo, sha: &str) -> Option<String> {
    collect(repo, sha).map(|d| d.to_json())
}
