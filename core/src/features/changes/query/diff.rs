//! Diff.
//!
//! The detail popup used to hold nothing but the filename list from `status --porcelain` —
//! you knew *which* files changed but not *what* changed. This fills in the body.
//!
//! Exactly **one** `git diff --raw --patch` is issued, then split into per-file sections by
//! hand on the `diff --git` headers. Raw modes authoritatively identify gitlinks; ordinary
//! insertion/deletion counts come from the patch rather than a second --numstat process.

use crate::domain::repository::Repo;
use crate::git;
use crate::support::json::{self, Obj};
use std::collections::HashSet;
use std::path::Path;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(export, export_to = "../../app/src/client/generated/engine/")
)]
#[cfg_attr(feature = "wire", derive(serde::Serialize, serde::Deserialize))]
pub enum FileDiffStatus {
    #[cfg_attr(feature = "ts", ts(rename = "N"))]
    #[cfg_attr(feature = "wire", serde(rename = "N"))]
    New,
    #[cfg_attr(feature = "ts", ts(rename = "A"))]
    #[cfg_attr(feature = "wire", serde(rename = "A"))]
    Added,
    #[default]
    #[cfg_attr(feature = "ts", ts(rename = "M"))]
    #[cfg_attr(feature = "wire", serde(rename = "M"))]
    Modified,
    #[cfg_attr(feature = "ts", ts(rename = "R"))]
    #[cfg_attr(feature = "wire", serde(rename = "R"))]
    Renamed,
    #[cfg_attr(feature = "ts", ts(rename = "D"))]
    #[cfg_attr(feature = "wire", serde(rename = "D"))]
    Deleted,
    #[cfg_attr(feature = "ts", ts(rename = "U"))]
    #[cfg_attr(feature = "wire", serde(rename = "U"))]
    Unmerged,
}

impl FileDiffStatus {
    #[cfg(all(test, any(feature = "ts", feature = "wire")))]
    pub const ALL: &'static [Self] = &[
        Self::New,
        Self::Added,
        Self::Modified,
        Self::Renamed,
        Self::Deleted,
        Self::Unmerged,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::New => "N",
            Self::Added => "A",
            Self::Modified => "M",
            Self::Renamed => "R",
            Self::Deleted => "D",
            Self::Unmerged => "U",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opts {
    /// true = the staged half (--cached), false = the unstaged working tree
    pub staged: bool,
    /// Look at these files only (empty = all of them)
    pub files: Vec<String>,
    pub context: usize,
    /// Cap on one file's diff body, truncated beyond it — a diff of several MB stuffed into
    /// JSON only chokes the caller, and nobody is going to read line 20000
    pub max_bytes: usize,
    /// Diff a commit against its first parent instead of the working tree.
    ///
    /// Written for stash entries, which are ordinary commits: `<sha>^1 <sha>` is exactly
    /// "what this stash would put back". It is deliberately a revision rather than a
    /// stash-shaped parameter — the same two arguments answer "what did this commit change",
    /// and a `stash@{n}` index would go stale the moment anything is dropped. A stash's New files
    /// sit in a commit of their own, and are added to the answer.
    pub rev: Option<String>,
}

impl Default for Opts {
    fn default() -> Self {
        Opts {
            staged: false,
            files: Vec::new(),
            context: 3,
            max_bytes: 200_000,
            rev: None,
        }
    }
}

/// One file's worth of diff. Also the wire shape: the JSON is written from these fields
/// and ts-rs exports `app/src/client/generated/engine/FileDiff.ts` from the same declaration.
#[derive(Clone, Default, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(export, export_to = "../../app/src/client/generated/engine/")
)]
#[cfg_attr(feature = "wire", derive(serde::Serialize, serde::Deserialize))]
pub struct FileDiff {
    pub file: String,
    pub status: FileDiffStatus,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub insertions: usize,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub deletions: usize,
    pub binary: bool,
    pub truncated: bool,
    /// The patch text. Goes out as `diff` — `body` is only what it is called in here, where
    /// the surrounding code is all about splitting one patch into these. New text uses
    /// a synthetic empty-baseline hunk bounded by the same per-file byte ceiling.
    #[cfg_attr(feature = "ts", ts(rename = "diff"))]
    #[cfg_attr(feature = "wire", serde(rename = "diff"))]
    pub body: String,
}

impl FileDiff {
    pub fn to_json(&self) -> String {
        Obj::new()
            .s("file", &self.file)
            .s("status", self.status.as_str())
            .n("insertions", self.insertions as i64)
            .n("deletions", self.deletions as i64)
            .b("binary", self.binary)
            .b("truncated", self.truncated)
            .s("diff", &self.body)
            .done()
    }
}

/// Everything `--diff` returns for one repository.
#[derive(Clone, Default, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(export, export_to = "../../app/src/client/generated/engine/")
)]
#[cfg_attr(feature = "wire", derive(serde::Serialize, serde::Deserialize))]
pub struct RepoDiff {
    pub path: String,
    pub rel: String,
    pub branch: String,
    /// true = the staged half (--cached), false = the unstaged working tree
    pub staged: bool,
    pub files: Vec<FileDiff>,
}

impl RepoDiff {
    pub fn to_json(&self) -> String {
        let entries: Vec<String> = self.files.iter().map(FileDiff::to_json).collect();
        Obj::new()
            .s("path", &self.path)
            .s("rel", &self.rel)
            .s("branch", &self.branch)
            .b("staged", self.staged)
            .raw("files", &json::raw_array(&entries))
            .done()
    }
}

pub fn collect(dir: &Path, opts: &Opts) -> Result<Vec<FileDiff>, String> {
    let mut files = read(dir, opts)?;
    let kept_apart = opts
        .rev
        .as_deref()
        .and_then(|rev| git::rev::stashed_new_files(dir, rev));
    if let Some(new_files) = kept_apart {
        let opts = Opts {
            rev: Some(new_files),
            ..opts.clone()
        };
        files.extend(read(dir, &opts)?.into_iter().map(|file| FileDiff {
            status: FileDiffStatus::New,
            ..file
        }));
    }
    Ok(files)
}

fn read(dir: &Path, opts: &Opts) -> Result<Vec<FileDiff>, String> {
    let ctx = format!("-U{}", opts.context);
    // `git show <sha>` diffs a root commit against the empty tree, where `<sha>^1 <sha>`
    // cannot: the first commit of a repository has no first parent, and asking for one
    // fails outright with "ambiguous argument". `show.rs` split on exactly this and says
    // so; the bottom commit of every graph is the case, so the two must agree.
    let root = opts
        .rev
        .as_deref()
        .is_some_and(|rev| !git::rev::has_parent(dir, rev));
    let mut args: Vec<&str> = vec![
        "--literal-pathspecs",
        if root { "show" } else { "diff" },
        &ctx,
        "--no-color",
        "--no-textconv",
        "--no-ext-diff",
        "--raw",
        "--patch",
        "--find-renames",
        "--ignore-submodules=none",
        "--submodule=short",
    ];
    // A revision replaces the working-tree comparison rather than adding to it, so --cached
    // is not merely redundant here but wrong: it would ask for the index against a commit.
    let range;
    if let Some(rev) = &opts.rev {
        if root {
            // show prints the commit header before the patch unless told not to, and the
            // parser below reads a patch.
            args.push("--format=");
            args.push("--end-of-options");
            args.push(rev);
        } else {
            range = (format!("{rev}^1"), rev.clone());
            args.push(&range.0);
            args.push(&range.1);
        }
    } else if opts.staged {
        args.push("--cached");
    }
    if !opts.files.is_empty() {
        args.push("--");
        args.extend(opts.files.iter().map(|s| s.as_str()));
    }

    let mut patch = StreamingPatch::new(opts.max_bytes);
    let out = git::command::run_stdout_chunks_with_config(
        dir,
        git::rename_detection::CONFIG,
        &args,
        |chunk| patch.push(chunk),
    );
    if !out.ok() {
        let reason = out.err_reason();
        return Err(if reason.is_empty() {
            "git diff failed without an error message".into()
        } else {
            format!("couldn't read git diff: {reason}")
        });
    }
    if git::rename_detection::exhaustive_detection_was_skipped(&out.stderr) {
        let side = if opts.rev.is_some() {
            "Revision"
        } else if opts.staged {
            "Staged"
        } else {
            "Working-tree"
        };
        return Err(git::rename_detection::incomplete_message(side));
    }
    Ok(patch.finish())
}

#[cfg(test)]
fn split_patch(patch: &str, max_bytes: usize) -> Vec<FileDiff> {
    let mut collector = PatchCollector::new(max_bytes);
    for line in patch.lines() {
        collector.line(line, false);
    }
    collector.finish()
}

struct PatchCollector {
    max_bytes: usize,
    raw_gitlinks: HashSet<String>,
    files: Vec<FileDiff>,
    current: Option<FileDiff>,
    in_body: bool,
    gitlink: bool,
}

impl PatchCollector {
    fn new(max_bytes: usize) -> Self {
        Self {
            max_bytes,
            raw_gitlinks: HashSet::new(),
            files: Vec::new(),
            current: None,
            in_body: false,
            gitlink: false,
        }
    }

    fn line(&mut self, line: &str, incomplete: bool) {
        if let Some(path) = raw_gitlink_path(line) {
            if let Some(file) = self.current.as_mut().filter(|file| file.file == path) {
                self.gitlink = true;
                file.insertions = 0;
                file.deletions = 0;
            }
            for file in &mut self.files {
                if file.file == path {
                    file.insertions = 0;
                    file.deletions = 0;
                }
            }
            self.raw_gitlinks.insert(path);
            return;
        }

        // Files in a merge conflict come through as a combined diff, whose header looks like
        // diff --cc path (a single path, no a/ b/ prefix). Without recognising it, conflicted
        // files vanish silently, section and all — and those are precisely the files a user
        // most wants to see.
        let header = line
            .strip_prefix("diff --git ")
            .map(|r| (header_path(r), FileDiffStatus::Modified))
            .or_else(|| {
                line.strip_prefix("diff --cc ")
                    .or_else(|| line.strip_prefix("diff --combined "))
                    .map(|r| (unquote(r), FileDiffStatus::Unmerged))
            });
        if let Some((file, status)) = header {
            if let Some(file) = self.current.take() {
                self.files.push(file);
            }
            self.gitlink = self.raw_gitlinks.contains(&file);
            self.current = Some(FileDiff {
                file,
                status,
                ..FileDiff::default()
            });
            self.in_body = false;
            return;
        }

        let Some(file) = self.current.as_mut() else {
            return;
        };

        // Metadata lines in the header: used only to settle the status, never entering the body
        if !self.in_body {
            if line.starts_with("new file mode") {
                file.status = FileDiffStatus::Added;
                self.gitlink |= mentions_gitlink_mode(line);
                return;
            }
            if line.starts_with("deleted file mode") {
                file.status = FileDiffStatus::Deleted;
                self.gitlink |= mentions_gitlink_mode(line);
                return;
            }
            if let Some(path) = line.strip_prefix("rename to ") {
                file.status = FileDiffStatus::Renamed;
                file.file = unquote(path);
                self.gitlink |= self.raw_gitlinks.contains(&file.file);
                if self.gitlink {
                    file.insertions = 0;
                    file.deletions = 0;
                }
                return;
            }
            if line.starts_with("Binary files ") || line.starts_with("GIT binary patch") {
                file.binary = true;
                return;
            }
            if line.starts_with("index ") {
                self.gitlink |= mentions_gitlink_mode(line);
                return;
            }
            if line.starts_with("old mode") || line.starts_with("new mode") {
                self.gitlink |= mentions_gitlink_mode(line);
                return;
            }
            if line.starts_with("--- ")
                || line.starts_with("+++ ")
                || line.starts_with("similarity index")
                || line.starts_with("rename from ")
            {
                return;
            }
        }
        if line.starts_with("@@") {
            self.in_body = true;
        }
        if !self.in_body {
            return;
        }

        if self.gitlink {
            // Git renders a changed submodule pointer as synthetic `Subproject commit`
            // text and reports it as +1/-1 in numstat. A gitlink is an object-id change,
            // not source-code churn, so keep the file entry while suppressing those lines.
        } else if file.status == FileDiffStatus::Unmerged {
            // Each line of a combined diff carries a two-column prefix (one per parent), and
            // a +/- in either column counts as one insertion or deletion
            let two = &line.as_bytes()[..line.len().min(2)];
            if two.contains(&b'+') {
                file.insertions += 1;
            } else if two.contains(&b'-') {
                file.deletions += 1;
            }
        } else if line.starts_with('+') {
            file.insertions += 1;
        } else if line.starts_with('-') {
            file.deletions += 1;
        }

        if !file.truncated {
            let complete = append_capped_line(&mut file.body, line, self.max_bytes);
            file.truncated = incomplete || !complete;
        }
    }

    fn finish(mut self) -> Vec<FileDiff> {
        if let Some(file) = self.current.take() {
            self.files.push(file);
        }
        self.files
    }
}

/// Incrementally split Git's stdout without retaining a whole patch or an enormous line.
struct StreamingPatch {
    collector: PatchCollector,
    line: Vec<u8>,
    discarded: bool,
    line_limit: usize,
}

impl StreamingPatch {
    fn new(max_bytes: usize) -> Self {
        Self {
            collector: PatchCollector::new(max_bytes),
            line: Vec::new(),
            discarded: false,
            line_limit: max_bytes.saturating_add(4).max(64 * 1024),
        }
    }

    fn push(&mut self, mut chunk: &[u8]) {
        while let Some(end) = chunk.iter().position(|byte| *byte == b'\n') {
            self.append(&chunk[..end]);
            self.finish_line(true);
            chunk = &chunk[end + 1..];
        }
        self.append(chunk);
    }

    fn append(&mut self, bytes: &[u8]) {
        let remaining = self.line_limit.saturating_sub(self.line.len());
        let kept = remaining.min(bytes.len());
        self.line.extend_from_slice(&bytes[..kept]);
        self.discarded |= kept < bytes.len();
    }

    fn finish_line(&mut self, terminated_by_lf: bool) {
        if terminated_by_lf && self.line.last() == Some(&b'\r') {
            self.line.pop();
        }
        let line = String::from_utf8_lossy(&self.line);
        self.collector.line(&line, self.discarded);
        self.line.clear();
        self.discarded = false;
    }

    fn finish(mut self) -> Vec<FileDiff> {
        if !self.line.is_empty() || self.discarded {
            self.finish_line(false);
        }
        self.collector.finish()
    }
}

/// Append one patch line without ever crossing the per-file UTF-8 byte ceiling.
///
/// A generated file can contain one enormous line, so checking the existing body length
/// before appending the whole line is not a bound. Partial text stops at a character boundary;
/// churn counting continues over the remaining patch even after the visible body is full.
fn append_capped_line(body: &mut String, line: &str, max_bytes: usize) -> bool {
    let remaining = max_bytes.saturating_sub(body.len());
    let complete = line.len().saturating_add(1) <= remaining;
    if complete {
        body.push_str(line);
        body.push('\n');
        return true;
    }

    let mut end = remaining.min(line.len());
    while end > 0 && !line.is_char_boundary(end) {
        end -= 1;
    }
    body.push_str(&line[..end]);
    false
}

fn mentions_gitlink_mode(line: &str) -> bool {
    line.split_ascii_whitespace().any(|token| token == "160000")
}

/// Paths whose raw diff metadata identifies either side as a gitlink.
///
/// A dirty-only submodule patch has no `index ... 160000` header, so the patch cannot
/// identify its type by itself. `--raw` supplies the authoritative old/new modes before
/// the patch block. Rename/copy records carry two tab-separated paths; the current
/// destination is always the final field.
fn raw_gitlink_path(line: &str) -> Option<String> {
    let (metadata, paths) = line.strip_prefix(':')?.split_once('\t')?;
    let mut fields = metadata.split_ascii_whitespace();
    let old_mode = fields.next()?;
    let new_mode = fields.next()?;
    let old_oid = fields.next()?;
    let new_oid = fields.next()?;
    let status = fields.next()?;

    if fields.next().is_some()
        || !valid_raw_mode(old_mode)
        || !valid_raw_mode(new_mode)
        || old_oid.is_empty()
        || new_oid.is_empty()
        || status.is_empty()
        || (old_mode != "160000" && new_mode != "160000")
    {
        return None;
    }

    Some(unquote(paths.rsplit('\t').next()?))
}

fn valid_raw_mode(mode: &str) -> bool {
    mode.len() == 6 && mode.bytes().all(|byte| (b'0'..=b'7').contains(&byte))
}

/// "a/src/main.rs b/src/main.rs" → src/main.rs
///
/// When a path contains `"`, `\` or control characters, git quotes both halves and applies
/// C-style escaping:
///     diff --git "a/quote\".txt" "b/quote\".txt"
/// Note that core.quotePath=false **does not govern this layer** — it only disables octal
/// escaping of non-ASCII, and anything that needs quoting still gets quoted. So the quoted
/// form has to be handled separately; searching for " b/" alone is not enough.
fn header_path(rest: &str) -> String {
    if rest.starts_with('"') {
        // The first half is quoted, so skip it (an escaped quote does not close it); the b
        // half comes after
        let second = match closing_quote(rest) {
            Some(end) => rest[end + 1..].trim_start(),
            None => rest,
        };
        return strip_ab(&unquote(second));
    }
    // Unquoted but possibly containing spaces: outside of renames the two halves are the
    // symmetric "a/P b/P", so try equal-length symmetry first — rfind splits wrong when the
    // path itself contains " b/", whereas the symmetry check does not
    if rest.starts_with("a/") && rest.len() >= 5 && rest.len() % 2 == 1 {
        let half = rest.len() / 2;
        if rest.as_bytes()[half] == b' '
            && rest[half + 1..].starts_with("b/")
            && rest[2..half] == rest[half + 3..]
        {
            return rest[half + 3..].to_string();
        }
    }
    if let Some(b) = rest.rfind(" b/") {
        return rest[b + 3..].to_string();
    }
    rest.split_whitespace()
        .next_back()
        .unwrap_or(rest)
        .trim_start_matches("b/")
        .to_string()
}

fn strip_ab(p: &str) -> String {
    p.strip_prefix("b/")
        .or_else(|| p.strip_prefix("a/"))
        .unwrap_or(p)
        .to_string()
}

/// For a segment starting with a quote, where its closing quote is. `\"` does not close it.
fn closing_quote(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let mut i = 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'"' => return Some(i),
            _ => i += 1,
        }
    }
    None
}

/// git's C-style quoted path → the original filename. Unquoted input is returned as-is.
///
/// `\NNN` octal is decoded too: it is unused when core.quotePath=false, but --diff output is
/// meant for agents, and someone calling in with a different git configuration should not
/// get back a name that cannot be decoded.
fn unquote(s: &str) -> String {
    let s = s.trim();
    if s.len() < 2 || !s.starts_with('"') || !s.ends_with('"') {
        return s.to_string();
    }
    let body = &s.as_bytes()[1..s.len() - 1];
    let mut out: Vec<u8> = Vec::with_capacity(body.len());
    let mut i = 0;
    while i < body.len() {
        if body[i] != b'\\' {
            out.push(body[i]);
            i += 1;
            continue;
        }
        i += 1;
        let Some(&c) = body.get(i) else { break };
        i += 1;
        match c {
            b'n' => out.push(b'\n'),
            b't' => out.push(b'\t'),
            b'r' => out.push(b'\r'),
            b'f' => out.push(0x0c),
            b'b' => out.push(0x08),
            b'v' => out.push(0x0b),
            b'a' => out.push(0x07),
            b'0'..=b'7' => {
                let mut v = u32::from(c - b'0');
                let mut n = 1;
                while n < 3 && body.get(i).is_some_and(|d| (b'0'..=b'7').contains(d)) {
                    v = v * 8 + u32::from(body[i] - b'0');
                    i += 1;
                    n += 1;
                }
                out.push(v as u8);
            }
            // \" and \\ land here, and emitting them as-is is the right answer
            other => out.push(other),
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn build(repo: &Repo, opts: &Opts) -> Result<RepoDiff, String> {
    let dir = Path::new(&repo.path);
    let mut files = collect(dir, opts)?;

    // A revision is a closed historical comparison: current untracked files belong only to
    // the live unstaged view. The same streaming read supplies exact empty-baseline churn and
    // a bounded patch prefix, so new text is visible without letting it flood JSON.
    if opts.rev.is_none() && !opts.staged {
        let paths = git::working_tree::untracked_paths(dir, &opts.files)?;
        for file in git::working_tree::untracked_text_previews(dir, &paths, opts.max_bytes)? {
            files.push(untracked_diff(file, opts.max_bytes)?);
        }
    }

    Ok(RepoDiff {
        path: repo.path.clone(),
        rel: repo.rel.clone(),
        branch: repo.branch.clone(),
        staged: opts.staged,
        files,
    })
}

fn untracked_diff(
    file: git::working_tree::UntrackedTextPreview,
    max_bytes: usize,
) -> Result<FileDiff, String> {
    let insertions = usize::try_from(file.stats.lines)
        .map_err(|_| "New-file text line count is too large to report".to_string())?;
    let (body, truncated) = untracked_body(&file, insertions, max_bytes);
    Ok(FileDiff {
        file: git::working_tree::display_path(&file.path),
        status: FileDiffStatus::New,
        insertions,
        deletions: 0,
        binary: file.stats.binary,
        truncated,
        body,
    })
}

fn untracked_body(
    file: &git::working_tree::UntrackedTextPreview,
    insertions: usize,
    max_bytes: usize,
) -> (String, bool) {
    if file.stats.binary || insertions == 0 {
        return (String::new(), false);
    }

    let mut body = String::new();
    let mut truncated = file.prefix_truncated;
    let range = if insertions == 1 {
        "+1".to_string()
    } else {
        format!("+1,{insertions}")
    };
    let mut accepting = append_capped_line(&mut body, &format!("@@ -0,0 {range} @@"), max_bytes);
    truncated |= !accepting;

    let prefix = String::from_utf8_lossy(&file.prefix);
    for segment in prefix.split_inclusive('\n') {
        if !accepting {
            break;
        }
        let line = if let Some(line) = segment.strip_suffix('\n') {
            line.strip_suffix('\r').unwrap_or(line)
        } else {
            segment
        };
        accepting = append_capped_line(&mut body, &format!("+{line}"), max_bytes);
        truncated |= !accepting;
    }

    if accepting && !file.prefix_truncated && !file.ends_with_lf {
        accepting = append_capped_line(&mut body, r"\ No newline at end of file", max_bytes);
        truncated |= !accepting;
    }

    (body, truncated)
}

pub fn to_json(repo: &Repo, opts: &Opts) -> Result<String, String> {
    Ok(build(repo, opts)?.to_json())
}

#[cfg(test)]
mod tests {
    use super::{build, split_patch, FileDiffStatus, Opts, StreamingPatch};
    use crate::domain::repository::Repo;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(1);

    struct Fixture {
        root: PathBuf,
    }

    impl Fixture {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!(
                "gitdash-diff-{name}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&root).unwrap();
            let fixture = Self { root };
            fixture.git(&["init", "-b", "main"]);
            fixture.git(&["config", "user.email", "gitdash@example.invalid"]);
            fixture.git(&["config", "user.name", "GitDash Tests"]);
            fixture.commit("README.md", b"seed\n", "seed");
            fixture
        }

        fn git(&self, args: &[&str]) {
            let output = Command::new("git")
                .arg("-C")
                .arg(&self.root)
                .args(args)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "git {args:?}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }

        fn git_in(&self, relative: &str, args: &[&str]) {
            let output = Command::new("git")
                .arg("-C")
                .arg(self.root.join(relative))
                .args(args)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "git -C {relative} {args:?}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }

        fn write(&self, path: &str, contents: &[u8]) {
            let path = self.root.join(path);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(path, contents).unwrap();
        }

        fn commit(&self, path: &str, contents: &[u8], message: &str) {
            self.write(path, contents);
            self.git(&["add", "--", path]);
            self.git(&["commit", "-m", message]);
        }

        fn text(&self, args: &[&str]) -> String {
            let output = Command::new("git")
                .arg("-C")
                .arg(&self.root)
                .args(args)
                .output()
                .unwrap();
            assert!(output.status.success(), "git {args:?}");
            String::from_utf8_lossy(&output.stdout).trim().to_string()
        }

        fn repo(&self) -> Repo {
            Repo {
                path: self.root.display().to_string(),
                rel: "work".into(),
                branch: "main".into(),
                ..Repo::default()
            }
        }

        fn path(&self) -> &Path {
            &self.root
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn the_first_commit_of_a_repository_diffs_against_the_empty_tree() {
        // `<sha>^1 <sha>` cannot express this: a root commit has no first parent, and git
        // answers "ambiguous argument" rather than producing an empty base. The bottom row
        // of every graph is this commit, so a revision diff that cannot read it dead-ends
        // exactly where a reader is most likely to look first.
        let fixture = Fixture::new("root-commit");
        let root = fixture.text(&["rev-list", "--max-parents=0", "HEAD"]);

        let diff = build(
            &fixture.repo(),
            &Opts {
                rev: Some(root.clone()),
                ..Opts::default()
            },
        )
        .expect("a root commit is readable");

        assert!(
            diff.files.iter().any(|f| f.file == "README.md"),
            "the root commit's own file must be in its diff: {:?}",
            diff.files.iter().map(|f| &f.file).collect::<Vec<_>>()
        );
    }

    #[test]
    fn an_ordinary_commit_still_diffs_against_its_first_parent() {
        let fixture = Fixture::new("ordinary-commit");
        fixture.commit("second.txt", b"two\n", "second");
        let head = fixture.text(&["rev-parse", "HEAD"]);

        let diff = build(
            &fixture.repo(),
            &Opts {
                rev: Some(head),
                ..Opts::default()
            },
        )
        .expect("an ordinary commit is readable");

        let paths: Vec<&String> = diff.files.iter().map(|f| &f.file).collect();
        assert_eq!(paths, vec!["second.txt"], "only what that commit changed");
    }

    #[test]
    fn a_stash_diffs_its_new_files_and_an_octopus_merge_gains_nothing() {
        let fixture = Fixture::new("stash-new-files");
        fixture.write("README.md", b"changed\n");
        fixture.write("new/a.txt", b"one\ntwo\n");
        fixture.git(&["stash", "push", "--include-untracked"]);
        for side in ["one", "two"] {
            fixture.git(&["checkout", "-q", "-b", side, "main"]);
            fixture.commit(&format!("{side}.txt"), b"side\n", side);
        }
        fixture.git(&["checkout", "-q", "main"]);
        fixture.git(&["merge", "-q", "--no-ff", "-m", "both", "one", "two"]);

        let read = |rev: &str, files: &[&str]| -> Vec<(String, FileDiffStatus, usize)> {
            build(
                &fixture.repo(),
                &Opts {
                    rev: Some(fixture.text(&["rev-parse", rev])),
                    files: files.iter().map(|file| file.to_string()).collect(),
                    ..Opts::default()
                },
            )
            .expect("the revision is readable")
            .files
            .into_iter()
            .map(|file| (file.file, file.status, file.insertions))
            .collect()
        };
        let new_file = ("new/a.txt".to_string(), FileDiffStatus::New, 2);
        let stash = read("refs/stash", &[]);
        assert_eq!(stash.len(), 2, "{stash:?}");
        assert_eq!(stash[0].0, "README.md");
        assert_eq!(stash[1], new_file);
        assert_eq!(read("refs/stash", &["new/a.txt"]), vec![new_file]);
        let merged: Vec<String> = read("HEAD", &[]).into_iter().map(|file| file.0).collect();
        assert_eq!(merged, ["one.txt", "two.txt"]);
    }

    #[test]
    fn live_details_render_untracked_text_from_an_empty_baseline_despite_status_config() {
        let fixture = Fixture::new("untracked");
        fixture.write("new/a.txt", b"one\n");
        fixture.write("new/deep/b.txt", b"two\nthree");
        fixture.write("new/empty.txt", b"");
        fixture.write("new/image.bin", b"zero\0tail\n");
        fixture.git(&["config", "status.showUntrackedFiles", "no"]);

        let diff = build(&fixture.repo(), &Opts::default()).unwrap();
        let untracked: Vec<_> = diff
            .files
            .iter()
            .filter(|file| file.status == FileDiffStatus::New)
            .collect();
        assert_eq!(untracked.len(), 4, "{:#?}", diff.files.len());
        assert_eq!(
            untracked
                .iter()
                .map(|file| (file.file.as_str(), file.insertions, file.binary))
                .collect::<Vec<_>>(),
            [
                ("new/a.txt", 1, false),
                ("new/deep/b.txt", 2, false),
                ("new/empty.txt", 0, false),
                ("new/image.bin", 0, true),
            ]
        );
        let a = untracked
            .iter()
            .find(|file| file.file == "new/a.txt")
            .unwrap();
        assert!(a.to_json().contains("\"status\":\"N\""));
        assert_eq!(a.body, "@@ -0,0 +1 @@\n+one\n");
        assert!(!a.truncated);
        let b = untracked
            .iter()
            .find(|file| file.file == "new/deep/b.txt")
            .unwrap();
        assert_eq!(
            b.body,
            "@@ -0,0 +1,2 @@\n+two\n+three\n\\ No newline at end of file\n"
        );
        assert!(!b.truncated);
        let empty = untracked
            .iter()
            .find(|file| file.file == "new/empty.txt")
            .unwrap();
        assert!(empty.body.is_empty());
        assert!(!empty.truncated);
        let binary = untracked
            .iter()
            .find(|file| file.file == "new/image.bin")
            .unwrap();
        assert!(binary.body.is_empty());
        assert!(!binary.truncated);

        let scoped = build(
            &fixture.repo(),
            &Opts {
                files: vec!["new/deep".into()],
                ..Opts::default()
            },
        )
        .unwrap();
        assert_eq!(
            scoped
                .files
                .iter()
                .map(|file| file.file.as_str())
                .collect::<Vec<_>>(),
            ["new/deep/b.txt"]
        );
        assert_eq!(scoped.files[0].body, b.body);
        assert!(fixture.path().join("new/deep/b.txt").exists());
    }

    #[test]
    fn untracked_crlf_is_normalized_to_the_same_patch_lines_as_tracked_text() {
        let fixture = Fixture::new("untracked-crlf");
        fixture.write("new.txt", b"one\r\ntwo\r\n");

        let diff = build(&fixture.repo(), &Opts::default()).unwrap();
        let file = diff
            .files
            .iter()
            .find(|file| file.file == "new.txt")
            .unwrap();

        assert_eq!(file.insertions, 2);
        assert_eq!(file.body, "@@ -0,0 +1,2 @@\n+one\n+two\n");
        assert!(!file.body.contains('\r'));
        assert!(!file.truncated);
    }

    #[test]
    fn untracked_text_body_is_bounded_without_losing_full_churn() {
        let fixture = Fixture::new("bounded-untracked");
        fixture.write("generated.txt", "界".repeat(400_000).as_bytes());

        let diff = build(
            &fixture.repo(),
            &Opts {
                files: vec!["generated.txt".into()],
                max_bytes: 23,
                ..Opts::default()
            },
        )
        .unwrap();
        let file = &diff.files[0];

        assert_eq!(file.insertions, 1, "the scanner must still reach EOF");
        assert!(file.truncated);
        assert!(file.body.len() <= 23, "{} bytes", file.body.len());
        assert!(file.body.starts_with("@@ -0,0 +1 @@\n+"));
        assert!(file.body.is_char_boundary(file.body.len()));
    }

    #[test]
    fn staged_and_revision_diffs_never_inject_current_untracked_files() {
        let fixture = Fixture::new("closed-comparison");
        fixture.commit("committed.txt", b"committed\n", "second");
        fixture.write("current-untracked.txt", b"local\n");

        let staged = build(
            &fixture.repo(),
            &Opts {
                staged: true,
                ..Opts::default()
            },
        )
        .unwrap();
        assert!(!staged
            .files
            .iter()
            .any(|file| file.status == FileDiffStatus::New));

        let revision = build(
            &fixture.repo(),
            &Opts {
                rev: Some("HEAD".into()),
                ..Opts::default()
            },
        )
        .unwrap();
        assert!(
            revision
                .files
                .iter()
                .any(|file| file.file == "committed.txt"),
            "the selected revision itself still has to render"
        );
        assert!(!revision
            .files
            .iter()
            .any(|file| file.status == FileDiffStatus::New));
    }

    #[test]
    fn a_targeted_staged_rename_keeps_rename_identity_with_both_paths() {
        let fixture = Fixture::new("targeted-staged-rename");
        fixture.git(&["mv", "README.md", "RENAMED.md"]);

        let diff = build(
            &fixture.repo(),
            &Opts {
                staged: true,
                files: vec!["README.md".into(), "RENAMED.md".into()],
                ..Opts::default()
            },
        )
        .unwrap();

        assert_eq!(diff.files.len(), 1);
        assert_eq!(diff.files[0].status, FileDiffStatus::Renamed);
        assert_eq!(diff.files[0].file, "RENAMED.md");
        assert_eq!((diff.files[0].insertions, diff.files[0].deletions), (0, 0));
    }

    #[test]
    fn content_diff_overrides_too_small_repository_rename_limits() {
        let fixture = Fixture::new("rename-limit");
        let alpha = (0..20)
            .map(|line| format!("alpha line {line}\n"))
            .collect::<String>();
        let beta = (0..20)
            .map(|line| format!("beta line {line}\n"))
            .collect::<String>();
        fixture.commit("old-alpha.txt", alpha.as_bytes(), "alpha seed");
        fixture.commit("old-beta.txt", beta.as_bytes(), "beta seed");
        fixture.git(&["config", "status.renameLimit", "1"]);
        fixture.git(&["config", "diff.renameLimit", "1"]);
        fixture.git(&["mv", "old-alpha.txt", "new-alpha.txt"]);
        fixture.git(&["mv", "old-beta.txt", "new-beta.txt"]);
        fixture.write("new-alpha.txt", format!("{alpha}added alpha\n").as_bytes());
        fixture.write("new-beta.txt", format!("{beta}added beta\n").as_bytes());
        fixture.git(&["add", "--all"]);

        let diff = build(
            &fixture.repo(),
            &Opts {
                staged: true,
                ..Opts::default()
            },
        )
        .unwrap();

        assert_eq!(diff.files.len(), 2);
        assert!(diff
            .files
            .iter()
            .all(|file| file.status == FileDiffStatus::Renamed));
        assert_eq!(
            diff.files
                .iter()
                .map(|file| (file.insertions, file.deletions))
                .collect::<Vec<_>>(),
            [(1, 0), (1, 0)]
        );
    }

    #[test]
    fn targeted_paths_are_literal_even_when_rename_names_contain_pathspec_magic() {
        let fixture = Fixture::new("literal-rename-paths");
        fixture.commit("old[1].txt", b"literal\n", "literal seed");
        fixture.git(&["mv", "old[1].txt", "new[1].txt"]);

        let diff = build(
            &fixture.repo(),
            &Opts {
                staged: true,
                files: vec!["old[1].txt".into(), "new[1].txt".into()],
                ..Opts::default()
            },
        )
        .unwrap();

        assert_eq!(diff.files.len(), 1);
        assert_eq!(diff.files[0].status, FileDiffStatus::Renamed);
        assert_eq!(diff.files[0].file, "new[1].txt");
    }

    #[test]
    fn a_rename_deleted_again_has_one_staged_rename_and_one_unstaged_delete() {
        let fixture = Fixture::new("targeted-rename-delete");
        fixture.git(&["mv", "README.md", "renamed.txt"]);
        std::fs::remove_file(fixture.root.join("renamed.txt")).unwrap();
        let files = vec!["README.md".into(), "renamed.txt".into()];

        let staged = build(
            &fixture.repo(),
            &Opts {
                staged: true,
                files: files.clone(),
                ..Opts::default()
            },
        )
        .unwrap();
        let unstaged = build(
            &fixture.repo(),
            &Opts {
                files,
                ..Opts::default()
            },
        )
        .unwrap();

        assert_eq!(staged.files.len(), 1);
        assert_eq!(
            (
                staged.files[0].status.as_str(),
                staged.files[0].file.as_str()
            ),
            ("R", "renamed.txt")
        );
        assert_eq!(unstaged.files.len(), 1);
        assert_eq!(
            (
                unstaged.files[0].status.as_str(),
                unstaged.files[0].file.as_str()
            ),
            ("D", "renamed.txt")
        );
    }

    #[test]
    fn one_long_utf8_line_cannot_cross_the_diff_body_cap() {
        let patch = format!(
            "diff --git a/generated.js b/generated.js\n--- a/generated.js\n+++ b/generated.js\n@@ -0,0 +1 @@\n+{}\n",
            "界".repeat(100)
        );
        let file = split_patch(&patch, 23).pop().unwrap();

        assert!(file.truncated);
        assert!(file.body.len() <= 23, "{} bytes", file.body.len());
        assert_eq!(
            file.insertions, 1,
            "truncation must not truncate churn counting"
        );
    }

    #[test]
    fn streaming_diff_discards_a_huge_line_while_it_drains_chunks() {
        let patch = format!(
            "diff --git a/generated.js b/generated.js\n--- a/generated.js\n+++ b/generated.js\n@@ -0,0 +1 @@\n+{}\n",
            "x".repeat(1_000_000)
        );
        let whole = split_patch(&patch, 23).pop().unwrap();
        let mut stream = StreamingPatch::new(23);
        for chunk in patch.as_bytes().chunks(997) {
            stream.push(chunk);
            assert!(stream.line.len() <= stream.line_limit);
        }
        let file = stream.finish().pop().unwrap();

        assert!(file.truncated);
        assert!(file.body.len() <= 23, "{} bytes", file.body.len());
        assert_eq!(file.insertions, 1);
        assert_eq!(file.body, whole.body, "the retained prefix must be exact");
        assert_eq!(file.to_json(), whole.to_json());
    }

    #[test]
    fn streaming_and_whole_patch_splitters_match_across_chunk_boundaries() {
        let patch = "\
:100644 100644 1111111 2222222 M\tregular.txt\r
diff --git a/regular.txt b/regular.txt\r
index 1111111..2222222 100644\r
--- a/regular.txt\r
+++ b/regular.txt\r
@@ -1 +1 @@\r
-old alpha\r
+new 界\r
diff --git a/old name.txt b/new name.txt\r
similarity index 100%\r
rename from old name.txt\r
rename to new name.txt\r
diff --git a/trailing.txt b/trailing.txt\r
--- a/trailing.txt\r
+++ b/trailing.txt\r
@@ -0,0 +1 @@\r
+tail\r";
        let expected: Vec<String> = split_patch(patch, 200)
            .iter()
            .map(super::FileDiff::to_json)
            .collect();

        for size in [1, 2, 3, 7, 16, 997, patch.len()] {
            let mut stream = StreamingPatch::new(200);
            for chunk in patch.as_bytes().chunks(size) {
                stream.push(chunk);
            }
            let actual: Vec<String> = stream
                .finish()
                .iter()
                .map(super::FileDiff::to_json)
                .collect();
            assert_eq!(actual, expected, "chunk size {size}");
        }
    }

    #[test]
    fn late_raw_gitlink_metadata_clears_already_counted_churn() {
        let patch = "\
diff --git a/submodule b/submodule
--- a/submodule
+++ b/submodule
@@ -1 +1 @@
-Subproject commit 1111111111111111111111111111111111111111
+Subproject commit 2222222222222222222222222222222222222222
diff --git a/regular.txt b/regular.txt
--- a/regular.txt
+++ b/regular.txt
@@ -1 +1 @@
-old
+new
:160000 160000 1111111 2222222 M\tsubmodule
";
        let files = split_patch(patch, 200_000);
        let submodule = files.iter().find(|file| file.file == "submodule").unwrap();
        let regular = files
            .iter()
            .find(|file| file.file == "regular.txt")
            .unwrap();

        assert_eq!((submodule.insertions, submodule.deletions), (0, 0));
        assert_eq!((regular.insertions, regular.deletions), (1, 1));
        assert!(!regular.body.contains(":160000 160000"));
    }

    #[test]
    fn real_diff_query_streams_a_large_generated_file_into_a_small_body() {
        let fixture = Fixture::new("streaming-generated-file");
        fixture.commit("generated.js", b"old\n", "generated seed");
        let contents = format!("{}\n", "x".repeat(1_000_000));
        fixture.write("generated.js", contents.as_bytes());

        let diff = build(
            &fixture.repo(),
            &Opts {
                files: vec!["generated.js".into()],
                max_bytes: 23,
                ..Opts::default()
            },
        )
        .unwrap();
        let file = &diff.files[0];

        assert!(file.truncated);
        assert!(file.body.len() <= 23, "{} bytes", file.body.len());
        assert_eq!((file.insertions, file.deletions), (1, 1));
    }

    #[test]
    fn gitlink_object_ids_are_not_source_code_churn() {
        let patch = "\
:160000 160000 1111111 2222222 M\tsubmodule

diff --git a/submodule b/submodule
index 1111111..2222222 160000
--- a/submodule
+++ b/submodule
@@ -1 +1 @@
-Subproject commit 1111111111111111111111111111111111111111
+Subproject commit 2222222222222222222222222222222222222222
";
        let files = split_patch(patch, 200_000);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].file, "submodule");
        assert_eq!((files[0].insertions, files[0].deletions), (0, 0));
        assert!(!files[0].binary);
        assert!(files[0].body.contains("Subproject commit"));
    }

    #[test]
    fn gitlinks_stay_zero_churn_for_unstaged_staged_revision_and_dirty_only_diffs() {
        let dependency = Fixture::new("gitlink-dependency");
        let parent = Fixture::new("gitlink-parent");
        let dependency_path = dependency.path().to_str().unwrap();
        parent.git(&[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "--",
            dependency_path,
            "module",
        ]);
        parent.git(&["commit", "-am", "add submodule"]);
        parent.git(&["config", "diff.submodule", "log"]);

        dependency.commit("README.md", b"seed\nnext\n", "advance dependency");
        parent.git_in(
            "module",
            &[
                "-c",
                "protocol.file.allow=always",
                "fetch",
                "origin",
                "main",
            ],
        );
        parent.git_in("module", &["checkout", "--detach", "FETCH_HEAD"]);

        let unstaged = build(&parent.repo(), &Opts::default()).unwrap();
        assert_zero_churn_gitlink(&unstaged.files);

        parent.git(&["add", "module"]);
        let staged = build(
            &parent.repo(),
            &Opts {
                staged: true,
                ..Opts::default()
            },
        )
        .unwrap();
        assert_zero_churn_gitlink(&staged.files);

        parent.git(&["commit", "-m", "advance submodule"]);
        let revision = build(
            &parent.repo(),
            &Opts {
                rev: Some("HEAD".into()),
                ..Opts::default()
            },
        )
        .unwrap();
        assert_zero_churn_gitlink(&revision.files);

        parent.git(&["config", "submodule.module.ignore", "all"]);
        parent.write("module/dirty.txt", b"dirty\n");
        let dirty_only = build(&parent.repo(), &Opts::default()).unwrap();
        assert_zero_churn_gitlink(&dirty_only.files);
    }

    #[test]
    fn details_ignore_configured_textconv_and_external_diff_helpers() {
        let fixture = Fixture::new("raw-content-only");
        fixture.commit(".gitattributes", b"*.dat diff=broken\n", "attributes");
        fixture.git(&[
            "config",
            "diff.broken.textconv",
            "git --definitely-not-an-option",
        ]);
        fixture.git(&["config", "diff.external", "git --definitely-not-an-option"]);
        fixture.write("data.dat", b"one\ntwo\nthree");
        fixture.git(&["add", "-N", "data.dat"]);
        fixture.write("README.md", b"seed\nnext\n");

        let diff = build(&fixture.repo(), &Opts::default()).unwrap();
        let data = diff
            .files
            .iter()
            .find(|file| file.file == "data.dat")
            .unwrap();
        assert_eq!((data.insertions, data.deletions), (3, 0));
        let readme = diff
            .files
            .iter()
            .find(|file| file.file == "README.md")
            .unwrap();
        assert_eq!((readme.insertions, readme.deletions), (1, 0));
    }

    fn assert_zero_churn_gitlink(files: &[super::FileDiff]) {
        let module = files.iter().find(|file| file.file == "module").unwrap();
        assert_eq!(module.status, FileDiffStatus::Modified);
        assert_eq!((module.insertions, module.deletions), (0, 0));
        assert!(module.body.contains("Subproject commit"));
    }

    #[test]
    fn required_git_queries_fail_instead_of_becoming_an_empty_known_diff() {
        let missing = std::env::temp_dir().join(format!(
            "gitdash-missing-diff-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let repo = Repo {
            path: missing.display().to_string(),
            ..Repo::default()
        };

        assert!(build(&repo, &Opts::default()).is_err());
    }
}
