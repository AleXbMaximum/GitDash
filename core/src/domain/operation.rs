//! Operation results, statuses and presentation tone.

use super::repository::Repo;
use crate::support::json::Obj;

/// Build the standard result envelope without coupling features to one another.
pub(crate) fn result(repo: &Repo, status: Status, message: impl Into<String>) -> OpResult {
    OpResult::new(&repo.path, &repo.rel, status, message)
}

/// The result for a target that was resolved earlier and is no longer a repository.
///
/// Both executors reach this the same way — a path survived targeting, then the folder moved
/// or went away before its turn came — so the wording is a fact about the outcome rather than
/// about either scheduler. There is no `Repo` to name here, so the path stands in for `rel`.
pub(crate) fn missing(path: &str) -> OpResult {
    OpResult::new(
        path,
        path,
        Status::Failed,
        "No longer a git repository (moved or deleted?)",
    )
}

/// The result of one operation on one repository.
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
pub struct OpResult {
    pub path: String,
    pub rel: String,
    pub status: Status,
    pub message: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub count: i64,
    /// Exact HEAD observed immediately after a successful history integration. The
    /// interface requires it before a later probe may authorise a follow-up push.
    pub head_oid: String,
    /// What git itself said, verbatim, when its words are worth more than the summary.
    ///
    /// `message` above is a synthesized one-line receipt and stays one: it is interface
    /// copy, it is what a fleet listing can show per row, and compressing 40 lines of a
    /// rejected push into it was never the plan. This is the other channel — the notable
    /// command's own output, uncut apart from the size cap, for the reader who asks.
    ///
    /// Only the operation's own command goes here, never the plumbing reads around it: the
    /// transcript is what git answered, not the engine's homework.
    #[cfg_attr(feature = "ts", ts(optional))]
    #[cfg_attr(feature = "wire", serde(skip_serializing_if = "Option::is_none"))]
    pub git_says: Option<String>,
    /// Which recognized situation this is, when the engine is certain.
    ///
    /// `None` is the honest majority and the default: a reason is attached only from
    /// modelled state (counts the engine computed, a flag it set) or from a phrase match
    /// held to the bar `features::remotes::command::access` sets — unambiguous or nothing.
    /// A recognizer that can be wrong is worse than no recognizer, because guidance built
    /// on it is the interface lying with extra confidence.
    #[cfg_attr(feature = "ts", ts(optional))]
    #[cfg_attr(feature = "wire", serde(skip_serializing_if = "Option::is_none"))]
    pub reason: Option<Reason>,
    /// One sentence of guidance, attached only when it says something `message` does not.
    ///
    /// Engine-side rather than app-side so the CLI carries it too, and worded without
    /// naming any GUI control — the app binds its own doors to `reason` separately.
    #[cfg_attr(feature = "ts", ts(optional))]
    #[cfg_attr(feature = "wire", serde(skip_serializing_if = "Option::is_none"))]
    pub advice: Option<String>,
    /// An extra structured payload (already JSON), such as the branch names branch cleanup
    /// lists out.
    ///
    /// Not exported to TypeScript: the key is chosen by the caller, so there is no fixed
    /// shape to declare. Whoever asks for one of those operations knows what it sends.
    ///
    /// Skipped by serde as well: the caller-chosen key has no field to land in, and a
    /// `&'static str` cannot be borrowed out of a document being read, so it deserializes
    /// as `None`.
    #[cfg_attr(feature = "ts", ts(skip))]
    #[cfg_attr(feature = "wire", serde(skip))]
    pub extra: Option<(&'static str, String)>,
}

/// The size a verbatim transcript is cut to, as head + tail with a marker between.
///
/// 8 KiB because real refusals fit whole inside it — a pre-receive hook's output runs 1-3 KB,
/// and an overwrite refusal listing 160 paths fits — while a whole failing batch stays
/// bounded: 300 repositories at this size is ~2.4 MB across the stream, and each streamed
/// object stays small enough for the host's incremental slicing. Head *and* tail because git
/// opens with the specific complaint and closes with its `fatal:` or `hint:` summary, and
/// dropping either end loses the half a reader needs.
const TRANSCRIPT_CAP: usize = 8192;

/// Trim git's output to the cap, keeping both ends, on char boundaries.
pub fn transcript(text: &str) -> Option<String> {
    let text = text.trim_end();
    if text.trim().is_empty() {
        return None;
    }
    if text.len() <= TRANSCRIPT_CAP {
        return Some(text.to_string());
    }
    let half = TRANSCRIPT_CAP / 2;
    // floor_char_boundary is unstable, so walk back to one by hand rather than slicing
    // blindly — a multi-byte character straddling the cut would panic.
    let head_end = (0..=half)
        .rev()
        .find(|i| text.is_char_boundary(*i))
        .unwrap_or(0);
    let tail_start = (text.len() - half..=text.len())
        .find(|i| text.is_char_boundary(*i))
        .unwrap_or(text.len());
    Some(format!(
        "{}\n… trimmed {} bytes …\n{}",
        &text[..head_end],
        tail_start - head_end,
        &text[tail_start..]
    ))
}

impl OpResult {
    pub fn new(path: &str, rel: &str, status: Status, message: impl Into<String>) -> Self {
        OpResult {
            path: path.to_string(),
            rel: rel.to_string(),
            status,
            message: message.into(),
            count: 0,
            head_oid: String::new(),
            git_says: None,
            reason: None,
            advice: None,
            extra: None,
        }
    }

    pub fn count(mut self, n: i64) -> Self {
        self.count = n;
        self
    }

    /// Carry what git said. Empty output attaches nothing rather than an empty string.
    pub fn git_says(mut self, text: &str) -> Self {
        self.git_says = transcript(text);
        self
    }

    /// Name the recognized situation, and take its advice with it when it has one.
    pub fn because(mut self, reason: Reason) -> Self {
        self.reason = Some(reason);
        self.advice = reason.advice().map(str::to_string);
        self
    }

    pub fn head_oid(mut self, oid: impl Into<String>) -> Self {
        self.head_oid = oid.into();
        self
    }

    pub fn extra(mut self, key: &'static str, json: String) -> Self {
        self.extra = Some((key, json));
        self
    }

    pub fn failed(&self) -> bool {
        self.status == Status::Failed
    }

    pub fn to_json(&self) -> String {
        let mut obj = Obj::new()
            .s("path", &self.path)
            .s("rel", &self.rel)
            .s("status", self.status.as_str())
            .s("message", &self.message)
            .n("count", self.count)
            .s("headOid", &self.head_oid);
        // Emitted only when present, like `extra` below: an absent field reads as "nothing
        // to add", where an empty string would read as "git said nothing".
        if let Some(text) = &self.git_says {
            obj = obj.s("gitSays", text);
        }
        if let Some(reason) = self.reason {
            obj = obj.s("reason", reason.as_str());
        }
        if let Some(advice) = &self.advice {
            obj = obj.s("advice", advice);
        }
        match &self.extra {
            Some((k, v)) => obj.raw(k, v).done(),
            None => obj.done(),
        }
    }
}

/// A situation the engine is certain enough about to name.
///
/// Two kinds of certainty, and the difference is the whole design. Three variants are
/// **modelled** — `Diverged` from the engine's own rev-list counts, `Timeout` from the flag
/// it set, `UpstreamGone` from a ref it resolved — so misclassifying one would take broken
/// arithmetic rather than an unlucky string. The other four come from phrase matching, and
/// those are held to the bar `access::permission_refused` sets: recognized only when no
/// other situation can produce the same text.
///
/// Everything below that bar stays `None`. Git's words still travel in `git_says` and its
/// refusal is relayed unchanged; what is withheld is the claim to have understood it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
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
pub enum Reason {
    /// Both sides moved. From the engine's own rev-list counts, never from text.
    Diverged,
    /// Git refused before overwriting a local file. Existing recognizer, already trusted
    /// to turn a failure into a decision.
    Overwrite,
    /// The server refused the update as a permission matter. Existing recognizer.
    RemoteRejected,
    /// The command hit the deadline. From the modelled flag.
    Timeout,
    /// The upstream this branch tracked is gone from the remote. Resolved, not parsed.
    UpstreamGone,
    /// Another process holds the repository's index lock.
    Lock,
    /// Git could not authenticate, and it is never allowed to ask.
    Auth,
}

impl Reason {
    #[cfg(all(test, any(feature = "ts", feature = "wire")))]
    pub const ALL: &'static [Reason] = &[
        Reason::Diverged,
        Reason::Overwrite,
        Reason::RemoteRejected,
        Reason::Timeout,
        Reason::UpstreamGone,
        Reason::Lock,
        Reason::Auth,
    ];

    /// The wire spelling, written out rather than derived, for the same reason `Status`
    /// writes its own: two independent lowercasings can part company on a multi-word name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Reason::Diverged => "diverged",
            Reason::Overwrite => "overwrite",
            Reason::RemoteRejected => "remoteRejected",
            Reason::Timeout => "timeout",
            Reason::UpstreamGone => "upstreamGone",
            Reason::Lock => "lock",
            Reason::Auth => "auth",
        }
    }

    /// Guidance, when there is something to add.
    ///
    /// `None` where the receipt already says it: the diverged and upstream-gone messages
    /// name their own way out word for word, and repeating that in a second wording under
    /// the first is not help, it is noise.
    pub const fn advice(self) -> Option<&'static str> {
        match self {
            Reason::Diverged | Reason::UpstreamGone => None,
            // Two different situations arrive here and they do not share a remedy, so both are
            // named. The second is easy to misread: git calls the files "untracked", but an
            // *ignored* file is untracked too, and one of those is invisible in the listing
            // because `git status` does not report ignored files either. Sending that user to
            // Auto stash would waste their time — it stashes tracked edits only, on purpose,
            // and no stash moves an ignored file without `--all`.
            Reason::Overwrite => Some(
                "Git stopped rather than write over work in your folder. If the files listed are edits you have not committed, stash or commit them and run this again. If they are files git is not tracking — including ones your .gitignore hides, which is why they may not appear as changes — the incoming commits add those same paths, so move or delete your local copies first. A stash will not carry them.",
            ),
            Reason::RemoteRejected => Some(
                "The server refused the update. If this repository is someone else's, push to a fork instead; if it should be yours, check the account the remote is configured for.",
            ),
            Reason::Timeout => Some(
                "The command passed its time limit and was stopped. Your local branches were not changed. A slow network or a hook waiting for input are the usual causes.",
            ),
            Reason::Lock => Some(
                "Another git process holds this repository's index lock — usually an editor, a hook, or another action still finishing. It clears on its own when that process ends; try again then.",
            ),
            // Deliberately does not send anyone to a terminal. GitDash answers Git's credential
            // lookups from its own store and switches the inherited helper chain off, so a
            // credential supplied to Git Credential Manager or `gh` in a terminal would repair
            // that terminal and change nothing here.
            Reason::Auth => Some(
                "Git could not authenticate. GitDash keeps its own credentials rather than using the ones your terminal uses, so sign this account in to GitDash.",
            ),
        }
    }
}

/// How loudly a result should be shown. Colour is the caller's decision, based on what its
/// terminal can do — returning ANSI codes from here would leak escape sequences whenever the
/// output is piped somewhere.
#[derive(Clone, Copy, PartialEq)]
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
pub enum Tone {
    Ok,
    Neutral,
    Warning,
    Failed,
}

impl Tone {
    /// The name this tone travels under, matching the lower-cased union ts-rs exports.
    /// Written into `app/src/client/generated/engine/tones.ts` by `contract/typescript.rs`, where tsc checks it
    /// against that union — which is the whole of its purpose, hence the contract-test gate.
    #[cfg(all(test, any(feature = "ts", feature = "wire")))]
    pub const fn as_str(self) -> &'static str {
        match self {
            Tone::Ok => "ok",
            Tone::Neutral => "neutral",
            Tone::Warning => "warning",
            Tone::Failed => "failed",
        }
    }
}

/// Declares the status list once — the variant, and the string it travels as.
///
/// The enum, the `as_str()` match and the array something has to walk to visit every
/// variant were three separate lists, and a new status had to be added to all three. Two of
/// them could be forgotten silently, so each needed a test standing guard. Here they are one
/// list, and the other two come out of it.
///
/// `Status::tone()` is deliberately **not** generated from this: which tier a status belongs
/// to is a decision, and leaving it as an ordinary match with no wildcard arm is what makes
/// rustc demand that decision for a new variant.
macro_rules! statuses {
    // The attribute capture is what lets a variant carry a doc comment: an outer `///` expands
    // to `#[doc = "…"]`, and without somewhere to match it the whole list stops compiling the
    // first time one is worth writing.
    ($($(#[$meta:meta])* $variant:ident => $wire:literal),+ $(,)?) => {
        /// What happened to one repository. It is exported to TypeScript as a union of
        /// exactly these strings, so the interface cannot invent a fifteenth.
        ///
        /// This used to be a bare `&'static str` with fourteen constants, and the interface
        /// kept its own hand-copied list of them. That list had already fallen behind:
        /// `cloned` and `executed` were missing from it, so every repository a --restore
        /// successfully cloned was drawn as a red cross.
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        #[cfg_attr(
            feature = "ts",
            derive(ts_rs::TS),
            ts(export, export_to = "../../app/src/client/generated/engine/", rename_all = "lowercase")
        )]
        #[cfg_attr(feature = "wire", derive(serde::Serialize, serde::Deserialize))]
        pub enum Status {
            $(
                $(#[$meta])*
                #[cfg_attr(feature = "wire", serde(rename = $wire))]
                $variant
            ),+
        }

        impl Status {
            /// Every variant. A Rust enum cannot be enumerated at run time, and both the
            /// contract test and the exported tone table need to walk one — nothing in the
            /// engine proper does, hence the contract-test gate.
            #[cfg(all(test, any(feature = "ts", feature = "wire")))]
            pub const ALL: &'static [Status] = &[$(Status::$variant),+];

            /// The string this status travels as.
            ///
            /// Spelled out rather than lower-cased at run time, because ts-rs derives the
            /// exported union from the variant identifiers by its own `rename_all` rule, and
            /// two independent lowercasings could part company on a multi-word variant. What
            /// keeps them together is `contract/typescript.rs`, which compares the two lists.
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Status::$variant => $wire),+
                }
            }
        }
    };
}

statuses! {
    Updated => "updated",
    Pushed => "pushed",
    Switched => "switched",
    Committed => "committed",
    Pruned => "pruned",
    Stashed => "stashed",
    Staged => "staged",
    Cloned => "cloned",
    Executed => "executed",
    Branched => "branched",
    /// A work tree was created. Its own word rather than `Branched`, which would be a lie for
    /// `git worktree add <path>` with no `-b`: that creates no branch at all.
    Added => "added",
    Deleted => "deleted",
    Tagged => "tagged",
    /// git archive wrote a file. Its own word rather than `Executed`, which is the raw
    /// escape hatch's status and would read as "some arbitrary command ran".
    Archived => "archived",
    Picked => "picked",
    Reverted => "reverted",
    Merged => "merged",
    Rebased => "rebased",
    Reset => "reset",
    Uptodate => "uptodate",
    Nothing => "nothing",
    Fetched => "fetched",
    Readonly => "readonly",
    Marked => "marked",
    Manual => "manual",
    Failed => "failed",
}

impl Status {
    /// Which of the four tiers this status is shown in.
    ///
    /// **No wildcard arm on purpose.** A new status has to be given a tier here, and the
    /// interface is forced into the same decision by indexing a `Record<Status, Tone>` —
    /// which it now gets from this very function, generated into
    /// `app/src/client/generated/engine/tones.ts`. The old `_ => Failed` was the reason a successful clone
    /// showed up as a red cross.
    pub const fn tone(self) -> Tone {
        use Status::*;
        match self {
            Updated | Pushed | Switched | Committed | Pruned => Tone::Ok,
            Stashed | Staged | Cloned | Executed | Marked => Tone::Ok,
            Branched | Added | Deleted | Tagged | Archived | Picked | Reverted | Merged
            | Rebased | Reset => Tone::Ok,
            // readonly is neutral, not a warning: leaving a read-only clone out of a batch
            // push is the arrangement working, not something asking to be dealt with
            Uptodate | Nothing | Fetched | Readonly => Tone::Neutral,
            Manual => Tone::Warning,
            Failed => Tone::Failed,
        }
    }
}

/// The log lines and the terminal table print a status with `{}`, so this keeps those call
/// sites unchanged.
impl std::fmt::Display for Status {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod carrier_tests {
    use super::{transcript, OpResult, Reason, Status, TRANSCRIPT_CAP};

    /// The longest the head/tail marker can grow: a newline, the two ellipses, the words,
    /// and a byte count that cannot exceed ten digits on any input a process can produce.
    const MARKER_ROOM: usize = 64;

    #[test]
    fn a_short_transcript_survives_whole_and_an_empty_one_attaches_nothing() {
        assert_eq!(
            transcript("fatal: something went wrong\n"),
            Some("fatal: something went wrong".to_string())
        );
        assert_eq!(transcript("   \n  \n"), None);
        assert_eq!(transcript(""), None);
    }

    #[test]
    fn a_long_transcript_keeps_both_ends_and_says_what_it_cut() {
        // Git opens with the specific complaint and closes with its summary, so a cap that
        // kept only the head would drop the half naming the way out.
        let long = format!("HEAD-MARKER\n{}\nTAIL-MARKER", "x".repeat(20_000));
        let cut = transcript(&long).expect("a long transcript is kept");
        assert!(cut.starts_with("HEAD-MARKER"), "the opening must survive");
        assert!(cut.ends_with("TAIL-MARKER"), "the closing must survive");
        assert!(cut.contains("… trimmed"), "the cut must announce itself");
        // Against the cap, not against the input: `cut.len() < long.len()` would hold for a
        // 16 KB result, and the bound is the whole reason the cap exists — 300 repositories
        // of it cross the stream together.
        assert!(
            cut.len() <= TRANSCRIPT_CAP + MARKER_ROOM,
            "kept {} bytes, cap is {TRANSCRIPT_CAP}",
            cut.len()
        );
        let announced: usize = cut
            .split("… trimmed ")
            .nth(1)
            .and_then(|rest| rest.split(' ').next())
            .expect("the marker states a byte count")
            .parse()
            .expect("the byte count is a number");
        let marker = format!("\n… trimmed {announced} bytes …\n");
        assert_eq!(
            cut.len() - marker.len() + announced,
            long.len(),
            "kept bytes plus announced bytes must account for the whole input"
        );
    }

    #[test]
    fn the_cap_falls_on_a_char_boundary() {
        // A multi-byte character straddling the cut would panic on slice, and the paths and
        // branch names most likely to fill a long transcript are exactly the non-ASCII ones.
        let cut = transcript(&"中".repeat(9000)).expect("a long transcript is kept");
        assert!(cut.contains("… trimmed"));
    }

    #[test]
    fn a_reason_carries_its_advice_and_the_self_explaining_ones_carry_none() {
        let overwrite = OpResult::new("", "", Status::Manual, "").because(Reason::Overwrite);
        assert_eq!(overwrite.reason, Some(Reason::Overwrite));
        assert!(overwrite.advice.is_some());

        // The diverged message already ends "Choose Merge or Rebase." — a second sentence
        // saying the same thing under it is noise, not help.
        let diverged = OpResult::new("", "", Status::Manual, "").because(Reason::Diverged);
        assert_eq!(diverged.reason, Some(Reason::Diverged));
        assert_eq!(diverged.advice, None);
    }

    #[test]
    fn absent_fields_stay_absent_from_the_json_rather_than_empty() {
        let plain = OpResult::new("/p", "p", Status::Updated, "fine").to_json();
        for key in ["gitSays", "reason", "advice"] {
            assert!(!plain.contains(key), "{key} must not appear: {plain}");
        }

        let rich = OpResult::new("/p", "p", Status::Failed, "no")
            .git_says("fatal: nope")
            .because(Reason::Lock)
            .to_json();
        assert!(rich.contains("\"gitSays\""), "{rich}");
        assert!(rich.contains("\"reason\":\"lock\""), "{rich}");
        assert!(rich.contains("\"advice\""), "{rich}");
    }
}
