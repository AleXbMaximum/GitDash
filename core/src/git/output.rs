//! Git output and the failure line shown to a person.

pub struct Out {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
}

/// A local Git result whose stdout must remain byte-exact.
///
/// Machine formats terminated by NUL can contain arbitrary pathname bytes on Unix. Turning
/// them into a `String` before parsing would merge distinct invalid-UTF-8 names and make a
/// supposedly exact status count lossy.
pub struct RawOut {
    pub code: i32,
    pub stdout: Vec<u8>,
    pub stderr: String,
}

impl RawOut {
    pub(super) fn spawn_failed(e: std::io::Error) -> Self {
        Self {
            code: -1,
            stdout: Vec::new(),
            stderr: format!("couldn't run git: {e}"),
        }
    }

    pub fn ok(&self) -> bool {
        self.code == 0
    }

    pub fn err_reason(&self) -> String {
        if self.stderr.trim().is_empty() {
            extract_error(&String::from_utf8_lossy(&self.stdout))
        } else {
            extract_error(&self.stderr)
        }
    }
}

impl Out {
    pub(super) fn spawn_failed(e: std::io::Error) -> Self {
        Out {
            code: -1,
            stdout: String::new(),
            stderr: format!("couldn't run git: {e}"),
            timed_out: false,
        }
    }

    pub fn ok(&self) -> bool {
        self.code == 0
    }

    pub fn text(&self) -> &str {
        self.stdout.trim()
    }

    pub fn lines(&self) -> impl Iterator<Item = &str> {
        self.stdout.lines().filter(|l| !l.is_empty())
    }

    pub fn num(&self) -> i64 {
        self.text().parse().unwrap_or(0)
    }

    /// Some hooks put their useful failure text on stdout rather than stderr.
    pub fn err_reason(&self) -> String {
        if self.timed_out {
            return "timed out".into();
        }
        let combined = if self.stderr.trim().is_empty() {
            &self.stdout
        } else {
            &self.stderr
        };
        extract_error(combined)
    }

    /// The same reason, for a command that was given a time limit.
    ///
    /// A timeout is named with its limit rather than folded into the generic wording: "could
    /// not connect" and "not permitted" send you to entirely different places, and so does "the
    /// network is wedged" — one is worth retrying in a minute, the other needs an SSH key set
    /// up. Git can also fail with nothing to say, so an empty reason is never shown as one.
    pub fn err_reason_within(&self, timeout: u64) -> String {
        let reason = if self.timed_out {
            format!("timed out (>{timeout}s)")
        } else {
            self.err_reason()
        };
        if reason.trim().is_empty() {
            "unknown error".to_string()
        } else {
            reason
        }
    }
}

/// Prefer Git's first diagnostic line, otherwise its last nonblank summary.
pub fn extract_error(text: &str) -> String {
    const HINTS: [&str; 7] = [
        "permission denied",
        "could not resolve",
        "connection",
        "fatal:",
        "error:",
        "denied",
        "timed out",
    ];

    let pick = text
        .lines()
        .find(|l| {
            let lower = l.to_lowercase();
            HINTS.iter().any(|h| lower.contains(h))
        })
        .or_else(|| text.lines().rfind(|l| !l.trim().is_empty()))
        .unwrap_or("");

    let trimmed = pick.trim();
    let lower = trimmed.to_lowercase();
    let body = if lower.starts_with("fatal: ") || lower.starts_with("error: ") {
        &trimmed[7..]
    } else {
        trimmed
    };

    body.chars().take(120).collect()
}

/// Whether git stopped because another process holds the index lock.
///
/// One sentence, under either of git's own severities: `git restore` reports it as `fatal:`
/// and `git merge --ff-only` as `error:`, and the second is the one that matters here —
/// pushing never writes the index, so a recognizer that knew only `fatal:` could not see
/// the command a lock actually stops. Both are verified against real git.
///
/// The looser spellings all break, and are pinned as negatives:
///
/// * `"index.lock" && "unable to create"` matches a working tree that merely *contains* a
///   file named `index.lock` — `error: unable to create file index.lock: Permission denied`
///   is a checkout collision, not a lock.
/// * `"cannot lock ref"` covers permanent causes too — a `refs/heads/a` vs `refs/heads/a/b`
///   conflict, or a case-insensitive collision on APFS, which is this app's own platform.
///   Advising "try again" for those loops forever.
///
/// Anchored at line start so a hook or a server cannot sideband the sentence in: git writes
/// it itself, at the start of its own line.
pub fn lock_conflict(text: &str) -> bool {
    text.lines().any(|line| {
        let line = line.trim_start();
        let named = line
            .strip_prefix("fatal: Unable to create '")
            .or_else(|| line.strip_prefix("error: Unable to create '"));
        named.is_some_and(|rest| rest.contains("index.lock': File exists"))
    })
}

/// The repository path Git named when it refused a directory for belonging to somebody else.
///
/// Git checks the owner of a repository before touching it and refuses outright when the owner
/// is not the current user — the state a folder copied from another machine, restored from a
/// backup, or reached across a mount arrives in. The refusal is exit 128, indistinguishable by
/// code from "this is not a repository", so the sentence is the only thing that tells them
/// apart.
///
/// It returns the path rather than a bool because the path is the remedy: the exception is a
/// `safe.directory` entry, and Git matches that entry against the path **it** computed, not
/// against the one the caller happened to spell. On Windows those differ by every separator —
/// Git says `D:/Code/x` where a folder picker says `D:\Code\x` — so writing our own spelling
/// records an entry that never matches and clears nothing. Git names its own path here; that
/// is the one to write down.
///
/// Anchored like the recognizers above, and `remote: ` disqualifies a line for the same reason:
/// a server prints arbitrary sideband text, and this answer decides what gets written into the
/// user's global Git configuration.
pub fn dubious_ownership(text: &str) -> Option<&str> {
    const OPENING: &str = "fatal: detected dubious ownership in repository at '";
    text.lines().find_map(|line| {
        let line = line.trim_start();
        if line.starts_with("remote:") {
            return None;
        }
        // rsplit rather than split: a directory name may itself contain a quote, and the
        // closing one is the last character of the sentence.
        line.strip_prefix(OPENING)?.strip_suffix('\'')
    })
}

/// Whether git could not authenticate.
///
/// Every pattern is anchored, because unanchored substrings are forgeable from three
/// directions: a server prints arbitrary `remote: ` lines, a local hook writes arbitrary
/// unprefixed stderr, and a branch or path name can contain nearly anything.
///
/// * The `fatal:` forms must start their line, and a `remote: ` prefix disqualifies the
///   line — that is the server talking, not git's own transport.
/// * ssh's refusal never starts a line (`git@github.com: Permission denied (publickey).`),
///   so it is matched as a suffix, with the same `remote: ` exclusion — and by its shape
///   rather than by GitHub's spelling of it. OpenSSH lists the methods the server offered,
///   so a self-hosted GitLab or Gerrit ends the line `(publickey,gssapi-keyex,gssapi-with-mic).`
///   and an exact match on GitHub's `(publickey).` would decline every one of them.
///
/// Kept separate from `access::permission_refused` on purpose: an auth failure is
/// unambiguous *as auth* while being ambiguous as permission, which is exactly why that
/// function's tests insist these never mark a clone read-only.
pub fn auth_failure(text: &str) -> bool {
    const STARTS: [&str; 3] = [
        "fatal: Authentication failed for",
        "fatal: could not read Username for",
        "fatal: could not read Password for",
    ];
    text.lines().any(|line| {
        let line = line.trim_start();
        if line.starts_with("remote:") {
            return false;
        }
        STARTS.iter().any(|p| line.starts_with(p))
            || ssh_public_key_refusal(line)
            || line == "Host key verification failed."
    })
}

/// `… Permission denied (<methods>).` where the offered methods include a key-based one.
///
/// The method list is what varies between servers; requiring `publickey` inside it keeps
/// the match to the refusal ssh gives when a key was the thing that failed.
fn ssh_public_key_refusal(line: &str) -> bool {
    line.strip_suffix(").")
        .and_then(|rest| rest.rsplit_once("Permission denied ("))
        .is_some_and(|(_, methods)| methods.split(',').any(|m| m.trim() == "publickey"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn out(code: i32, stdout: &str, stderr: &str) -> Out {
        Out {
            code,
            stdout: stdout.to_string(),
            stderr: stderr.to_string(),
            timed_out: false,
        }
    }

    #[test]
    fn extracts_the_useful_error_line() {
        let cases = [
            (
                "Cloning into 'x'...\nfatal: repository not found\n",
                "repository not found",
            ),
            (
                "Permission denied (publickey).\nfatal: Could not read from remote repository.",
                "Permission denied (publickey).",
            ),
            (
                "doing a thing\nstill doing it\nit did not work\n\n",
                "it did not work",
            ),
            ("fatal: boom", "boom"),
            ("error: boom", "boom"),
            ("FATAL: boom", "boom"),
            ("fatal:boom", "fatal:boom"),
            ("", ""),
            ("\n\n", ""),
        ];
        for (input, expected) in cases {
            assert_eq!(extract_error(input), expected, "{input:?}");
        }
    }

    #[test]
    fn truncates_without_splitting_utf8() {
        for input in [format!("fatal: {}", "x".repeat(500)), "。".repeat(200)] {
            assert_eq!(extract_error(&input).chars().count(), 120);
        }
    }

    #[test]
    fn chooses_timeout_stderr_then_stdout() {
        let mut timed_out = out(124, "", "partial output");
        timed_out.timed_out = true;
        assert_eq!(timed_out.err_reason(), "timed out");
        assert_eq!(
            out(1, "error: hook rejected the commit\n", " \n").err_reason(),
            "hook rejected the commit"
        );
        assert_eq!(
            out(1, "progress", "fatal: the real problem").err_reason(),
            "the real problem"
        );
    }

    #[test]
    fn the_lock_recognizer_takes_gits_own_sentence_and_nothing_that_resembles_it() {
        // Both severities, because git picks by command: restore says fatal, the
        // fast-forward merge says error, and the merge is the one a lock actually stops.
        for real in [
            "fatal: Unable to create '/code/x/.git/index.lock': File exists.",
            "error: Unable to create '/code/x/.git/index.lock': File exists.\n\nAnother git process seems to be running in this repository",
        ] {
            assert!(lock_conflict(real), "{real}");
        }
        for forged in [
            // A working-tree file that happens to be called index.lock
            "error: unable to create file index.lock: Permission denied",
            // Permanent, and retry advice would loop forever on both
            "error: cannot lock ref 'refs/heads/a/b': 'refs/heads/a' exists",
            "error: cannot lock ref 'refs/heads/Main': 'refs/heads/main' already exists",
            // A server repeating the sentence back at us
            "remote: fatal: Unable to create '/srv/repo/.git/index.lock': File exists.",
            "",
        ] {
            assert!(!lock_conflict(forged), "{forged}");
        }
    }

    #[test]
    fn the_auth_recognizer_is_anchored_against_hooks_and_servers() {
        for real in [
            "fatal: Authentication failed for 'https://github.com/o/r.git/'",
            "git@github.com: Permission denied (publickey).\nfatal: Could not read from remote repository.",
            // OpenSSH lists what the server offered; only GitHub's list is one item long.
            "git@gitlab.example.com: Permission denied (publickey,gssapi-keyex,gssapi-with-mic).",
            "git@host: Permission denied (publickey,keyboard-interactive).",
            "fatal: could not read Username for 'https://github.com': terminal prompts disabled",
            "Host key verification failed.",
        ] {
            assert!(auth_failure(real), "{real}");
        }
        for forged in [
            // The server's own sideband, which is a hook talking, not our transport
            "remote: fatal: Authentication failed for 'https://internal/ci'",
            "remote: git@github.com: Permission denied (publickey).",
            // A password-only refusal is not a key problem, and its advice would misdirect.
            "git@host: Permission denied (password,keyboard-interactive).",
            // A hook quoting the phrase mid-line
            "error: pre-push hook: run `ssh -T git@host` if Authentication failed for you",
            "",
        ] {
            assert!(!auth_failure(forged), "{forged}");
        }
    }

    #[test]
    fn the_ownership_recognizer_returns_gits_own_spelling_of_the_path() {
        assert_eq!(
            dubious_ownership(
                "fatal: detected dubious ownership in repository at 'D:/Code/Research/PPL'\n\
                 'D:/Code/Research/PPL' is owned by:\n\t'S-1-5-32-544'\n\
                 but the current user is:\n\t'S-1-5-21-1'\n"
            ),
            Some("D:/Code/Research/PPL"),
            "the first line, not the second: the second names the same path but is part of a \
             sentence about ownership, and the first is the one Git compares safe.directory to"
        );
        assert_eq!(
            dubious_ownership("fatal: detected dubious ownership in repository at '/srv/it's'"),
            Some("/srv/it's"),
            "a directory name may contain a quote; the closing one ends the sentence"
        );
        for other in [
            // A server repeating the sentence back at us decides nothing about our config
            "remote: fatal: detected dubious ownership in repository at '/etc'",
            // The other exit-128 answer, which no safe.directory entry would fix
            "fatal: not a git repository: /gitdash-no-such-git-dir",
            "fatal: detected dubious ownership in repository at 'unterminated",
            "",
        ] {
            assert_eq!(dubious_ownership(other), None, "{other}");
        }
    }

    #[test]
    fn small_readers_handle_empty_and_malformed_output() {
        assert_eq!(out(0, "7\n", "").num(), 7);
        assert_eq!(out(0, "", "").num(), 0);
        assert_eq!(out(0, "not a number", "").num(), 0);
        assert_eq!(
            out(0, "a\n\nb\n\n", "").lines().collect::<Vec<_>>(),
            vec!["a", "b"]
        );
    }
}
