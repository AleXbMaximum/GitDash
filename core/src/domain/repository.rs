//! Repository scan state and its JSON contract.

use super::push_access::PushAccess;
use crate::support::json::{self, Obj};

/// Stable machine-readable reason a repository is excluded from ordinary update operations.
/// `Repo::skip` remains the human-facing explanation and may include branch names or Git's
/// diagnostic text; callers must use this enum for decisions.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(
        export,
        export_to = "../../app/src/client/generated/engine/",
        rename_all = "camelCase"
    )
)]
#[cfg_attr(
    feature = "wire",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase")
)]
pub enum RepoSkipKind {
    #[default]
    None,
    Submodule,
    EmptyRepository,
    Unreadable,
    DetachedHead,
    NoRemote,
    NoUpstream,
}

impl RepoSkipKind {
    #[cfg(all(test, any(feature = "ts", feature = "wire")))]
    pub const ALL: &'static [Self] = &[
        Self::None,
        Self::Submodule,
        Self::EmptyRepository,
        Self::Unreadable,
        Self::DetachedHead,
        Self::NoRemote,
        Self::NoUpstream,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Submodule => "submodule",
            Self::EmptyRepository => "emptyRepository",
            Self::Unreadable => "unreadable",
            Self::DetachedHead => "detachedHead",
            Self::NoRemote => "noRemote",
            Self::NoUpstream => "noUpstream",
        }
    }
}

/// Which guarded publication workflow the current repository snapshot can enter.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(
        export,
        export_to = "../../app/src/client/generated/engine/",
        rename_all = "camelCase"
    )
)]
#[cfg_attr(
    feature = "wire",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase")
)]
pub enum PublishEligibility {
    #[default]
    None,
    /// Publish the current local branch through an already configured remote.
    Branch,
    /// Publish a committed local repository by creating its first remote.
    Project,
}

impl PublishEligibility {
    #[cfg(all(test, any(feature = "ts", feature = "wire")))]
    pub const ALL: &'static [Self] = &[Self::None, Self::Branch, Self::Project];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Branch => "branch",
            Self::Project => "project",
        }
    }
}

/// The one mutually exclusive category assigned to a changed working-tree target path.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(
        export,
        export_to = "../../app/src/client/generated/engine/",
        rename_all = "lowercase"
    )
)]
#[cfg_attr(
    feature = "wire",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "lowercase")
)]
pub enum WorkingTreeChangeCategory {
    New,
    Added,
    #[default]
    Modified,
    Renamed,
    Deleted,
}

impl WorkingTreeChangeCategory {
    /// Every variant, for the TypeScript contract spelling check.
    #[cfg(all(test, any(feature = "ts", feature = "wire")))]
    pub const ALL: &'static [WorkingTreeChangeCategory] = &[
        WorkingTreeChangeCategory::New,
        WorkingTreeChangeCategory::Added,
        WorkingTreeChangeCategory::Modified,
        WorkingTreeChangeCategory::Renamed,
        WorkingTreeChangeCategory::Deleted,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            WorkingTreeChangeCategory::New => "new",
            WorkingTreeChangeCategory::Added => "added",
            WorkingTreeChangeCategory::Modified => "modified",
            WorkingTreeChangeCategory::Renamed => "renamed",
            WorkingTreeChangeCategory::Deleted => "deleted",
        }
    }
}

/// One unique target path from the same porcelain-v2 snapshot as `Repo`'s change counts.
#[derive(Clone, Default, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(
        export,
        export_to = "../../app/src/client/generated/engine/",
        rename_all = "camelCase"
    )
)]
#[cfg_attr(
    feature = "wire",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase")
)]
pub struct WorkingTreeChange {
    pub category: WorkingTreeChangeCategory,
    /// Current target path. A recognized rename is keyed and sorted by this path.
    pub file: String,
    /// Original path for a recognized rename; empty for every other category, including copy.
    pub from: String,
    pub staged: bool,
    pub unstaged: bool,
    pub untracked: bool,
    pub conflicted: bool,
}

impl WorkingTreeChange {
    pub fn to_json(&self) -> String {
        Obj::new()
            .s("category", self.category.as_str())
            .s("file", &self.file)
            .s("from", &self.from)
            .b("staged", self.staged)
            .b("unstaged", self.unstaged)
            .b("untracked", self.untracked)
            .b("conflicted", self.conflicted)
            .done()
    }
}

/// One local remote-tracking ref and the commit it named in the probe's ref snapshot.
/// The write path still verifies the authoritative remote immediately before applying its
/// server-side lease.
#[derive(Clone, Default, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(
        export,
        export_to = "../../app/src/client/generated/engine/",
        rename_all = "camelCase"
    )
)]
#[cfg_attr(
    feature = "wire",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase")
)]
pub struct RemoteBranchTip {
    /// Short local tracking name, for example `origin/main`.
    pub name: String,
    /// Full commit OID recorded by the local tracking ref.
    pub oid: String,
}

impl RemoteBranchTip {
    pub fn to_json(&self) -> String {
        Obj::new().s("name", &self.name).s("oid", &self.oid).done()
    }
}

/// A local branch, other than the one this work tree has checked out, holding commits its
/// remote does not have as far as the local refs can tell.
///
/// `upstream` and `ahead` are null together, and exactly when the branch was never published:
/// it has no remote-tracking upstream, so there is nothing to count ahead of. Null is "unknown",
/// not zero; a branch with a live upstream is listed only with `ahead` above zero.
#[derive(Clone, Default, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(
        export,
        export_to = "../../app/src/client/generated/engine/",
        rename_all = "camelCase"
    )
)]
#[cfg_attr(
    feature = "wire",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase")
)]
pub struct UnpushedBranch {
    /// Short local branch name, for example `feature/login`.
    pub name: String,
    /// Display form of the live upstream, for example `origin/feature/login`. Ambiguous for
    /// a remote whose name contains `/`, exactly like `Repo::upstream`; display only.
    pub upstream: Option<String>,
    /// Commits on the branch that its upstream lacks, from the last fetch's tracking ref.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub ahead: Option<i64>,
}

impl UnpushedBranch {
    pub fn to_json(&self) -> String {
        let upstream = self
            .upstream
            .as_deref()
            .map(json::string)
            .unwrap_or_else(|| "null".to_string());
        let ahead = self
            .ahead
            .map(|n| n.to_string())
            .unwrap_or_else(|| "null".to_string());
        Obj::new()
            .s("name", &self.name)
            .raw("upstream", &upstream)
            .raw("ahead", &ahead)
            .done()
    }
}

/// One side of a structured working-tree status entry. `New` is a working-tree-only state.
/// Conflict sides use `Unmerged`; `WorkingTreeConflictKind` retains their exact combination.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(
        export,
        export_to = "../../app/src/client/generated/engine/",
        rename_all = "camelCase"
    )
)]
#[cfg_attr(
    feature = "wire",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase")
)]
pub enum WorkingTreeSideStatus {
    #[default]
    None,
    New,
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
    TypeChanged,
    Unmerged,
}

impl WorkingTreeSideStatus {
    #[cfg(all(test, any(feature = "ts", feature = "wire")))]
    pub const ALL: &'static [Self] = &[
        Self::None,
        Self::New,
        Self::Added,
        Self::Modified,
        Self::Deleted,
        Self::Renamed,
        Self::Copied,
        Self::TypeChanged,
        Self::Unmerged,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::New => "new",
            Self::Added => "added",
            Self::Modified => "modified",
            Self::Deleted => "deleted",
            Self::Renamed => "renamed",
            Self::Copied => "copied",
            Self::TypeChanged => "typeChanged",
            Self::Unmerged => "unmerged",
        }
    }
}

/// The seven unmerged XY spellings Git exposes for a conflicted path. This remains separate
/// from the two side statuses because those columns describe conflict stages, not ordinary
/// index and working-tree deltas.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(
        export,
        export_to = "../../app/src/client/generated/engine/",
        rename_all = "camelCase"
    )
)]
#[cfg_attr(
    feature = "wire",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase")
)]
pub enum WorkingTreeConflictKind {
    #[default]
    None,
    BothDeleted,
    AddedByUs,
    DeletedByThem,
    AddedByThem,
    DeletedByUs,
    BothAdded,
    BothModified,
}

impl WorkingTreeConflictKind {
    #[cfg(all(test, any(feature = "ts", feature = "wire")))]
    pub const ALL: &'static [Self] = &[
        Self::None,
        Self::BothDeleted,
        Self::AddedByUs,
        Self::DeletedByThem,
        Self::AddedByThem,
        Self::DeletedByUs,
        Self::BothAdded,
        Self::BothModified,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::BothDeleted => "bothDeleted",
            Self::AddedByUs => "addedByUs",
            Self::DeletedByThem => "deletedByThem",
            Self::AddedByThem => "addedByThem",
            Self::DeletedByUs => "deletedByUs",
            Self::BothAdded => "bothAdded",
            Self::BothModified => "bothModified",
        }
    }
}

/// One path with independent index and working-tree states for the complete Details view.
/// Keeping both sides preserves cases such as a staged deletion recreated as a New file;
/// `conflict_kind` retains the exact unmerged combination when both sides are `Unmerged`.
#[derive(Clone, Default, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(
        export,
        export_to = "../../app/src/client/generated/engine/",
        rename_all = "camelCase"
    )
)]
#[cfg_attr(
    feature = "wire",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase")
)]
pub struct WorkingTreeStatusEntry {
    pub file: String,
    pub from: String,
    pub index_status: WorkingTreeSideStatus,
    pub worktree_status: WorkingTreeSideStatus,
    pub conflict_kind: WorkingTreeConflictKind,
}

impl WorkingTreeStatusEntry {
    pub fn to_json(&self) -> String {
        Obj::new()
            .s("file", &self.file)
            .s("from", &self.from)
            .s("indexStatus", self.index_status.as_str())
            .s("worktreeStatus", self.worktree_status.as_str())
            .s("conflictKind", self.conflict_kind.as_str())
            .done()
    }
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(
        export,
        export_to = "../../app/src/client/generated/engine/",
        rename_all = "camelCase"
    )
)]
// `to_json` also writes the derived `dirty`. Serde writes no such key, and reading one back
// ignores it as an unknown field.
#[cfg_attr(
    feature = "wire",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase")
)]
pub struct Repo {
    pub path: String,
    pub rel: String,
    pub branch: String,
    pub upstream: String,
    /// Full local ref that `upstream` abbreviates, such as `refs/remotes/origin/main`.
    /// Commands and identity guards use this spelling; tags or local branches are allowed
    /// to have the same short name as a remote-tracking branch.
    pub upstream_local_ref: String,
    /// Exact configured remote name for `upstream`. The display form above is ambiguous:
    /// both a remote called `team` with branch `origin/main` and a remote called
    /// `team/origin` with branch `main` render as `team/origin/main`.
    pub upstream_remote: String,
    /// Exact configured ref on that remote, normally `refs/heads/main`.
    pub upstream_remote_ref: String,
    /// Commit checked out when this row was probed. Multi-step remote and history workflows
    /// pass it back as a compare-and-stop guard so a new local commit cannot silently widen
    /// what a confirmation authorises.
    pub head_oid: String,
    /// Commit the configured upstream named when this row was probed. Kept beside its name
    /// because it can move between a read-first plan, its confirmation and the delayed
    /// Pull, Push, merge or rebase.
    pub upstream_oid: String,
    /// host/owner/repo, e.g. github.com/ExampleOrg/AtlasMaps
    pub remote: String,
    /// Every remote this repository has configured, by name, sorted.
    ///
    /// `remote` and `remote_url` above describe the *one* remote a row acts on. This is the
    /// list, and it exists because a first push has to name its destination: with several
    /// remotes the engine refuses rather than guess, and a confirmation that cannot see the
    /// names has nothing to offer but that refusal.
    pub remotes: Vec<String>,
    /// The remote address exactly as it is, e.g. git@github.com:ExampleOrg/AtlasMaps.git.
    /// `remote` is the normalised, human-facing form; this is the one you can **actually
    /// clone from** — ssh versus https has to be preserved, and it is what lets a manifest
    /// from --export restore on a new machine.
    pub remote_url: String,
    /// SSH host alias `remote_url` reaches its server through — `github-secondary` when
    /// the URL says `git@github-secondary:o/r.git` and `~/.ssh/config` maps that alias
    /// onto a real host. Empty when the URL names its host directly. `remote` above
    /// already shows the resolved host, so one account's aliases group as one account;
    /// this preserves the fact resolution hides — which client-side identity, and
    /// therefore which key, the repository actually uses.
    pub ssh_alias: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub ahead: i64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub behind: i64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub staged: i64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub unstaged: i64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub untracked: i64,
    /// Unique files changed anywhere in the index or working tree. A file changed on both
    /// sides counts once; New files count too.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub changed_files: i64,
    /// Mutually exclusive parts of `changed_files`. New working-tree paths are separate from
    /// tracked additions and copied destinations; recognized moves are renamed; tracked
    /// deletions are deleted; edits, type changes and conflicts are modified. A path changed
    /// on both sides of the index still occupies exactly one category.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub new_files: i64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub added_files: i64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub modified_files: i64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub renamed_files: i64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub deleted_files: i64,
    /// A bounded preview of the unique-file partition above, with paths and per-side state
    /// retained. At most 50 entries per category are carried in each scan; the five counters
    /// remain untruncated. Entries are sorted by byte-exact target path before display strings
    /// cross the JSON boundary; rename sources do not become separate entries.
    pub working_tree_changes: Vec<WorkingTreeChange>,
    /// Whether every changed side stayed within GitDash's bounded inexact-rename policy.
    /// Exact and same-basename moves are resolved before this limit is relevant.
    pub rename_detection_complete: bool,
    /// Present only when rename detection exceeded that bound. File totals remain Git's
    /// literal status result, but its added/deleted partition may include unresolved moves.
    pub rename_detection_error: String,
    /// Added text lines across the staged and unstaged diffs plus New text read from
    /// an empty baseline. Binary files contribute zero text lines.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub insertions: i64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub deletions: i64,
    /// Whether every diff-stat query and New-file read needed for `insertions` /
    /// `deletions` succeeded.
    pub diff_stats_known: bool,
    /// Empty whenever `diff_stats_known` is true.
    pub diff_stats_error: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub stash: i64,
    /// The lightweight identity of each stash entry, newest first: `stash@{n}: subject`.
    /// The overview uses these for its hover list; dates and file contents stay in
    /// `features::stash::query`, where their extra work is paid only when Details asks for it.
    pub stash_summaries: Vec<String>,
    /// unix timestamp of the last commit; 0 means unknown
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub last_commit: i64,
    /// Unix seconds when a fetch last reached a remote for this repository, or 0 when no
    /// surviving record says one did. `ahead`, `behind` and `unpushed_branches` are only as
    /// current as this.
    ///
    /// Read from `FETCH_HEAD`, newest across every work tree of the family, because they share
    /// the refs a fetch updates. Git empties that file at the start of every fetch and refills
    /// it only after the remote answered, so an empty one is ignored: a fetch that failed to
    /// connect never counts. The price is that such a failure also erases the earlier success
    /// recorded in that work tree, so 0 can mean "not since the last failed attempt" as well as
    /// "never".
    ///
    /// Per repository, not per remote or per branch: a fetch of any remote, or of only some
    /// branches, refreshes this for all of them. A hand-run `git fetch .` counts too.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub last_fetch: i64,
    /// Non-empty means it cannot be updated, and the contents are the reason
    pub skip: String,
    /// Stable category for `skip`. Business logic uses this field instead of parsing the
    /// human-facing explanation.
    pub skip_kind: RepoSkipKind,
    /// Publication action allowed by this exact scan snapshot.
    pub publish_eligibility: PublishEligibility,
    /// When Git refused this repository for belonging to another user, the path Git named in
    /// that refusal — and therefore the exact `safe.directory` value that clears it.
    ///
    /// Empty for every other repository, including one Git refused for a different reason, so
    /// non-empty is also the answer to "can this row be trusted": a broken gitdir pointer and
    /// a permission wall are refusals no exception would lift, and offering the same button
    /// for them would be offering a fix that cannot work.
    ///
    /// Git's spelling rather than the row's `path`. The two differ on Windows by every
    /// separator, and Git matches the configured entry against the path it computed itself —
    /// so an entry written from `path` would be recorded, would look right, and would go on
    /// refusing the repository.
    pub safe_directory_path: String,
    pub branches: Vec<String>,
    pub remote_branches: Vec<String>,
    /// Identity-bearing form of `remote_branches`, from the same bounded ref snapshot and in
    /// the same order. Names alone cannot distinguish an absent branch from a known exact tip.
    pub remote_branch_tips: Vec<RemoteBranchTip>,
    /// Number of local branches whose upstream has been deleted on the remote (git's "gone")
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub gone_branches: i64,
    /// Number of local branches already merged into the default branch and safe to delete
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub merged_branches: i64,
    /// Local branches with work that is not on their remote, newest commit first: those ahead
    /// of a live upstream, and those never published. A repository-level fact, so every work
    /// tree of one family lists the same branches, less each tree's own checkout.
    ///
    /// Deliberately left out: the branch checked out here (`ahead` covers it), branches another
    /// work tree has checked out (`busy_branches`; that tree's row reports them), and branches
    /// whose upstream is gone (`gone_branches`; squash-merged work would never leave this list).
    ///
    /// A branch without a remote upstream counts as never published only in a repository with
    /// a remote, and only when its tip is neither some remote-tracking ref's tip nor contained
    /// in `HEAD`. Containment in `HEAD` defers to this row's own `ahead` and `skip`, which
    /// already account for those commits. Containment in any other remote-tracking ref is not
    /// tested, so a branch created from a remote ref that has since moved on is still listed.
    /// Uncapped, unlike `branches`.
    pub unpushed_branches: Vec<UnpushedBranch>,
    /// This is a linked worktree (created by `git worktree add`), not the main work tree.
    /// It shares one .git with the main repository, so scan results show two rows with the
    /// same remote and different branches — without flagging it, that looks like a bug. It
    /// pulls and pushes perfectly normally, so it does not count as a skip.
    pub worktree: bool,
    /// Inside a `.claude/worktrees` folder, where Claude keeps its agents' checkouts. A scan
    /// never lists one, and a path remembered from an earlier scan is dropped when it is re-read.
    pub agent_checkout: bool,
    /// For a linked worktree, the main work tree it belongs to — spelled exactly as that
    /// repository's own `path`, because the interface pairs the two by comparing the strings.
    /// Empty for a main work tree, and for the rare layout whose shared `.git` sits outside any
    /// work tree at all.
    pub main_path: String,
    /// Identity of the git directory shared by every work tree of this repository. The probe
    /// canonicalizes it when the filesystem state permits and otherwise keeps Git's anchored
    /// spelling.
    ///
    /// Unlike `main_path`, this is not a display relationship and is populated for bare and
    /// `--separate-git-dir` layouts too. Network batches use it only as an opaque grouping key:
    /// two work trees that share it must not fetch into the same ref database concurrently.
    pub family_id: String,
    /// How many linked worktrees of this repository still exist on disk.
    ///
    /// A property of the repository rather than of one work tree, so every tree of the same
    /// repository reports the same number. A registration whose directory is gone is left out
    /// unless it is locked; `features::worktrees::query` lists those as prunable.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub worktrees: i64,
    /// Local branches another work tree of this repository already has checked out.
    ///
    /// git refuses to check one out twice (`fatal: 'x' is already used by worktree at …`), and
    /// nothing in a plain `status` says so. Without this the branch menu offers the switch, git
    /// rejects it, and the row reports a failure nobody can act on.
    pub busy_branches: Vec<String>,
    /// Whether the remote would accept a push from you — see `PushAccess`.
    pub push_access: PushAccess,
    /// The remote `push_access` is a verdict about: the one the checked-out branch tracks.
    /// Empty when that branch tracks no remote branch (no upstream, or a local one); then
    /// there is no push destination to record access for, and `--push-access` refuses.
    pub push_access_remote: String,
    /// A merge, rebase, cherry-pick or revert stopped part-way through: the operation's
    /// own name, or empty when nothing is in progress. Read by `git::sequencer`, which owns
    /// both the detection and the vocabulary — the same spellings `--resume` acts on.
    ///
    /// It rides along with the scan because the alternative is worse: a half-finished
    /// rebase is otherwise indistinguishable from an ordinary dirty tree until you press
    /// something, and the whole point of the row is to say what state a repository is in.
    pub sequencer: String,
    /// Paths git reports as conflicted. Non-empty only while `sequencer` is, and empty
    /// there means every conflict is resolved and the operation is waiting to continue.
    pub conflicts: Vec<String>,
}

impl Repo {
    pub fn dirty(&self) -> bool {
        self.staged + self.unstaged + self.untracked > 0
    }

    /// The identity shared by every work tree of this repository.
    ///
    /// Real probes populate `family_id` from `--git-common-dir`, including layouts with no
    /// main work tree to name. The fallback keeps manually assembled `Repo` values and older
    /// callers coherent: an ordinary main checkout answers with its own `path`, while a linked
    /// worktree answers with `main_path`. Callers group by this **plus the remote's name** when
    /// deduplicating transfers; one repository can still talk to two remotes.
    pub fn family_root(&self) -> &str {
        if !self.family_id.is_empty() {
            &self.family_id
        } else if self.main_path.is_empty() {
            &self.path
        } else {
            &self.main_path
        }
    }

    pub fn can_update(&self) -> bool {
        self.skip_kind == RepoSkipKind::None
    }

    /// A submodule, which its parent repository drives.
    pub const SKIP_SUBMODULE: &'static str = "submodule";
    /// A repository whose first commit has not been made yet.
    pub const SKIP_EMPTY_REPOSITORY: &'static str = "empty repository";
    /// A repository that is there and that Git would not open. Unlike the other two this one
    /// carries Git's own reason, so it is a prefix rather than the whole string.
    pub const SKIP_UNREADABLE: &'static str = "unreadable";

    /// The skip for a repository Git refused, with its reason in parentheses.
    ///
    /// One spelling for every stage that can meet the refusal — identity resolution before a
    /// row exists, and the status read after one does — because the interface draws the chip
    /// from this string. Operational policy reads `skip_kind` instead.
    pub fn skip_unreadable(reason: &str) -> String {
        format!("{} ({reason})", Self::SKIP_UNREADABLE)
    }

    /// Whether the reason this repository is skipped is that Git would not read it.
    pub fn is_unreadable(&self) -> bool {
        self.skip_kind == RepoSkipKind::Unreadable
    }

    /// Whether counting merged branches means anything here.
    ///
    /// A submodule is moved by its parent, an empty repository has no branches to merge, and a
    /// repository Git will not open has no branches anyone can read — none of the three can
    /// answer the question. Two surfaces ask it — the fleet listing enriches its counts and
    /// prune decides what to skip — and they must agree, so the rule lives on the repository
    /// rather than being inferred from presentation text at each call site.
    pub fn supports_branch_cleanup(&self) -> bool {
        !matches!(
            self.skip_kind,
            RepoSkipKind::Submodule | RepoSkipKind::EmptyRepository | RepoSkipKind::Unreadable
        )
    }

    pub(crate) fn classify_publish_eligibility(&self) -> PublishEligibility {
        if self.upstream.is_empty()
            && !self.branch.is_empty()
            && self.branch != "HEAD"
            && !self.head_oid.is_empty()
        {
            match self.skip_kind {
                RepoSkipKind::NoUpstream if !self.remotes.is_empty() => PublishEligibility::Branch,
                RepoSkipKind::NoRemote if self.remotes.is_empty() => PublishEligibility::Project,
                _ => PublishEligibility::None,
            }
        } else {
            PublishEligibility::None
        }
    }

    /// There are commits waiting and the remote has nothing new — the plain git condition,
    /// which says whether there is anything **to** push, not whether it would be accepted.
    pub fn has_commits_to_push(&self) -> bool {
        self.can_update() && self.ahead > 0 && self.behind == 0
    }

    /// …and this clone is not known to be read-only.
    ///
    /// This is what a **batch** acts on. A push aimed at one named repository goes through
    /// `has_commits_to_push` instead: pressing Push on one row is itself the decision to
    /// try, and the engine honours it (see `--push-read-only`).
    pub fn can_push(&self) -> bool {
        self.has_commits_to_push() && self.push_access != PushAccess::Readonly
    }

    pub fn to_json(&self) -> String {
        let working_tree_changes: Vec<String> = self
            .working_tree_changes
            .iter()
            .map(WorkingTreeChange::to_json)
            .collect();
        let remote_branch_tips: Vec<String> = self
            .remote_branch_tips
            .iter()
            .map(RemoteBranchTip::to_json)
            .collect();
        let unpushed_branches: Vec<String> = self
            .unpushed_branches
            .iter()
            .map(UnpushedBranch::to_json)
            .collect();
        Obj::new()
            .s("path", &self.path)
            .s("rel", &self.rel)
            .s("branch", &self.branch)
            .s("upstream", &self.upstream)
            .s("upstreamLocalRef", &self.upstream_local_ref)
            .s("upstreamRemote", &self.upstream_remote)
            .s("upstreamRemoteRef", &self.upstream_remote_ref)
            .s("headOid", &self.head_oid)
            .s("upstreamOid", &self.upstream_oid)
            .s("remote", &self.remote)
            .s("remoteUrl", &self.remote_url)
            .s("sshAlias", &self.ssh_alias)
            .arr("remotes", &self.remotes)
            .b("dirty", self.dirty())
            .n("ahead", self.ahead)
            .n("behind", self.behind)
            .n("staged", self.staged)
            .n("unstaged", self.unstaged)
            .n("untracked", self.untracked)
            .n("changedFiles", self.changed_files)
            .n("newFiles", self.new_files)
            .n("addedFiles", self.added_files)
            .n("modifiedFiles", self.modified_files)
            .n("renamedFiles", self.renamed_files)
            .n("deletedFiles", self.deleted_files)
            .raw(
                "workingTreeChanges",
                &json::raw_array(&working_tree_changes),
            )
            .b("renameDetectionComplete", self.rename_detection_complete)
            .s("renameDetectionError", &self.rename_detection_error)
            .n("insertions", self.insertions)
            .n("deletions", self.deletions)
            .b("diffStatsKnown", self.diff_stats_known)
            .s("diffStatsError", &self.diff_stats_error)
            .n("stash", self.stash)
            .arr("stashSummaries", &self.stash_summaries)
            .n("lastCommit", self.last_commit)
            .n("lastFetch", self.last_fetch)
            .s("skip", &self.skip)
            .s("skipKind", self.skip_kind.as_str())
            .s("publishEligibility", self.publish_eligibility.as_str())
            .s("safeDirectoryPath", &self.safe_directory_path)
            .arr("branches", &self.branches)
            .arr("remoteBranches", &self.remote_branches)
            .raw("remoteBranchTips", &json::raw_array(&remote_branch_tips))
            .n("goneBranches", self.gone_branches)
            .n("mergedBranches", self.merged_branches)
            .raw("unpushedBranches", &json::raw_array(&unpushed_branches))
            .b("worktree", self.worktree)
            .b("agentCheckout", self.agent_checkout)
            .s("mainPath", &self.main_path)
            .s("familyId", &self.family_id)
            .n("worktrees", self.worktrees)
            .arr("busyBranches", &self.busy_branches)
            .s("pushAccess", self.push_access.as_str())
            .s("pushAccessRemote", &self.push_access_remote)
            .s("sequencer", &self.sequencer)
            .arr("conflicts", &self.conflicts)
            .done()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        PublishEligibility, Repo, RepoSkipKind, WorkingTreeChange,
        WorkingTreeChangeCategory as Category,
    };

    #[test]
    fn working_tree_changes_are_nested_json_objects() {
        let change = WorkingTreeChange {
            category: Category::Renamed,
            file: "new/name.txt".into(),
            from: "old/name.txt".into(),
            staged: true,
            unstaged: false,
            untracked: false,
            conflicted: false,
        };
        let encoded = change.to_json();
        assert_eq!(
            encoded,
            r#"{"category":"renamed","file":"new/name.txt","from":"old/name.txt","staged":true,"unstaged":false,"untracked":false,"conflicted":false}"#
        );

        let repo = Repo {
            working_tree_changes: vec![change],
            ..Repo::default()
        };
        assert!(repo
            .to_json()
            .contains(&format!("\"workingTreeChanges\":[{encoded}]")));
        assert!(Repo::default()
            .to_json()
            .contains("\"workingTreeChanges\":[]"));
    }

    #[test]
    fn new_files_have_an_independent_counter_and_category() {
        let repo = Repo {
            changed_files: 1,
            new_files: 1,
            working_tree_changes: vec![WorkingTreeChange {
                category: Category::New,
                file: "new.txt".into(),
                untracked: true,
                ..WorkingTreeChange::default()
            }],
            ..Repo::default()
        };
        let json = repo.to_json();

        assert!(json.contains("\"newFiles\":1"));
        assert!(json.contains("\"addedFiles\":0"));
        assert!(json.contains("\"category\":\"new\""));
    }

    #[test]
    fn skip_and_publication_decisions_have_stable_wire_fields() {
        let repo = Repo {
            branch: "main".into(),
            head_oid: "1111111111111111111111111111111111111111".into(),
            skip: "no remote".into(),
            skip_kind: RepoSkipKind::NoRemote,
            publish_eligibility: PublishEligibility::Project,
            ..Repo::default()
        };
        let json = repo.to_json();
        assert!(json.contains(r#""skip":"no remote""#));
        assert!(json.contains(r#""skipKind":"noRemote""#));
        assert!(json.contains(r#""publishEligibility":"project""#));
    }
}
