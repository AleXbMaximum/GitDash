//! Push permission remembered with a repository.

/// Whether a remote would accept a push from you.
///
/// ahead/behind answer whether there is anything **to** push; this answers whether it would
/// be **taken**. Nothing local distinguishes the two cases: a clone of somebody else's
/// repository has a branch, an upstream and `ahead: 1` exactly like your own, and the only
/// authority on the difference is the remote. So this is not derived, it is remembered —
/// and this is the one place that reason is written out in full.
///
/// **Where it is kept, and why there.** In the clone's own `.git/config`, rather than in the
/// app's settings.json. The engine is also a CLI: `gitdash --push` with no window open has to
/// leave the same repositories alone, and a fact about a repository belongs with the
/// repository. It is kept per remote (`config_key`), because that is what the remote
/// answered about: a fork workflow pulls from a read-only `upstream` and pushes to a writable
/// `origin` from the same clone, and one verdict for the whole clone let a refusal from one
/// silently drop branches tracking the other out of every batch push. Stored under the
/// remote's own section, the record follows `git remote rename` and dies with
/// `git remote remove` without any code here. A repository row reports the verdict of the
/// remote its current branch's upstream names — the one a batch push targets.
/// `features::remotes::command::access` is the only writer; fleet probing reads it back.
///
/// The variant is spelled `Readonly` rather than `ReadOnly` on purpose. ts-rs lower-cases
/// the identifier to build the exported union while `as_str()` is written out by hand, and
/// a multi-word variant is exactly where two independent lowercasings part company — see
/// the same warning on `Status::as_str`. One word cannot drift.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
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
pub enum PushAccess {
    /// Never established. The ordinary state of every repository, and the one a batch push
    /// goes ahead and tries.
    #[default]
    Unknown,
    /// A push, or the dry-run probe, came back accepted.
    Writable,
    /// The remote refused for want of permission, or you said so by hand. Left out of every
    /// batch push and of the push half of sync.
    Readonly,
}

impl PushAccess {
    /// The variable under `remote.<name>` that holds one remote's verdict.
    ///
    /// All lower case because that is how `git config` reports every variable name back,
    /// whatever case it was written in — `--get-regexp` matching `gitdash-pushAccess` would
    /// find nothing. A `gitdash-` prefix rather than a `gitdash.` section because the section
    /// must be the remote's for rename and removal to carry it (precedent: `gh` writes
    /// `remote.<name>.gh-resolved`).
    pub const REMOTE_VARIABLE: &'static str = "gitdash-pushaccess";

    /// The one record per clone that earlier versions wrote, whichever remote it was learned
    /// from. Never written again; `recorded` trusts it only where it cannot be ambiguous, and
    /// every per-remote write removes it.
    pub const LEGACY_CONFIG_KEY: &'static str = "gitdash.pushaccess";

    /// Whether `remote`, as a branch's upstream remote, can hold a verdict. A local upstream
    /// (`.`) is this repository itself and an empty name is no upstream at all; neither has
    /// a `remote.<name>` section.
    pub fn recordable(remote: &str) -> bool {
        !remote.is_empty() && remote != "."
    }

    /// The config key holding `remote`'s verdict. The subsection is case-sensitive and may
    /// contain `/` and `.`, which git accepts as written (`remote.team/origin.…`).
    pub fn config_key(remote: &str) -> String {
        format!("remote.{remote}.{}", Self::REMOTE_VARIABLE)
    }

    /// The verdict for one remote, from what config holds.
    ///
    /// `own` is that remote's record. The legacy record says nothing about which remote it
    /// was learned from, so it counts only when the repository has exactly one remote: then
    /// it can only have been that one. With two or more it is ignored, leaving the next fetch
    /// to ask again. Anything unrecognised stays Unknown — these keys are written by
    /// `access`, so a value that does not parse was edited by hand, and "we have no answer"
    /// is the honest reading of that rather than picking a side.
    pub fn recorded(own: Option<&str>, legacy: Option<&str>, remotes: usize) -> Self {
        let value = match (own, legacy) {
            (Some(own), _) => own,
            (None, Some(legacy)) if remotes == 1 => legacy,
            _ => return PushAccess::Unknown,
        };
        Self::parse(value).unwrap_or_default()
    }

    /// Every variant, for the contract test that compares these spellings with the union
    /// ts-rs exports. Nothing in the engine proper walks the list, hence the contract-test gate.
    #[cfg(all(test, any(feature = "ts", feature = "wire")))]
    pub const ALL: &'static [PushAccess] = &[
        PushAccess::Unknown,
        PushAccess::Writable,
        PushAccess::Readonly,
    ];

    /// The string this travels as — on the wire, and as the value stored in config.
    pub const fn as_str(self) -> &'static str {
        match self {
            PushAccess::Unknown => "unknown",
            PushAccess::Writable => "writable",
            PushAccess::Readonly => "readonly",
        }
    }

    /// Read one back. `auto` and `read-only` are accepted as aliases because this also
    /// parses what a human types after `--push-access`, where those read far better than
    /// the wire spellings; `as_str` remains the only thing that ever writes one.
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "unknown" | "auto" => Some(PushAccess::Unknown),
            "writable" => Some(PushAccess::Writable),
            "readonly" | "read-only" => Some(PushAccess::Readonly),
            _ => None,
        }
    }
}
