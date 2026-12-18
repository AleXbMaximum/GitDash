//! Claude Code.
//!
//! GitDash does not ship it and does not install it. This finds the copy the user already
//! has, starts it in a single repository with a deliberately narrow command line, and turns
//! its stdout into events. The conversation is continued with `--resume`, so each turn is its
//! own short-lived process — nothing here holds a session open, which is why closing the
//! popup costs nothing and why quitting mid-turn only has to stop a process rather than
//! unwind a protocol.
//!
//! **This is the only file that spells a `claude` flag.** It matters because argv is
//! assembled rather than declared, nothing type-checks it, and the CLI ignores an unknown
//! flag rather than refusing it — so a mistake fails open. `floor::check_claude` is the gate
//! that cannot be walked past, and the decoder's audit of the process's own reported tool
//! list is the third layer.
//!
//! Everything here was verified against Claude Code 2.1.219 by running it.

mod decode;

use crate::agents::{cli_runtime as cli, safety::floor};
use gitdash_client::ports::agent_keys::CredentialStore;
use gitdash_client::ports::agent_provider::Provider;
use gitdash_client::ports::agent_provider::Turn;
use gitdash_client::ports::agent_provider::{ProviderConfig, TurnRequest};
use gitdash_rules::agent_chat::vocabulary::{CommandPolicy, EndpointAddress, Probe, ProviderCaps, Tier};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// The executable's name, by platform.
#[cfg(windows)]
const EXE: &str = "claude.exe";
#[cfg(not(windows))]
const EXE: &str = "claude";

pub(super) struct Claude;

/// The tools each tier grants.
///
/// `read` cannot change anything: with Read, Grep and Glob it can answer questions about the
/// code and nothing else. `edit` adds the file-writing tools, so it can act on what it finds.
/// Neither includes Bash, and for those two that is still the load-bearing decision: with no
/// shell, `git reset --hard`, `git push --force` and `rm` cannot be formed into a tool call at
/// all, so the engine's history-safety promises cannot be routed around by asking the agent to
/// do it instead.
///
/// `full` adds the shell, and exists because an agent that cannot run `git diff` cannot see
/// what changed — it can read the files in front of it but not what they used to be, which is
/// most of what anyone opens this tab to ask about. There is no narrower way to grant that:
/// `--allowedTools` restricts nothing in print mode, measured against 2.1.219, so a shell
/// limited to reading git cannot be built. What bounds it instead is a deny list on the git
/// commands that change things, spelled in `floor::CLAUDE_DENIED` and required by the floor.
///
/// `Task` is granted at every tier. A subagent inherits the tools of the turn that started it,
/// so it widens nothing, and its absence is the first thing an agent asked to look at anything
/// large complains about.
///
/// TodoWrite is deliberately not asked for: 2.1.219 drops it from the granted set without
/// saying so, and a request that is silently ignored makes the init-frame audit harder to read
/// for no gain.
fn tools(tier: Tier) -> &'static [&'static str] {
    match tier {
        Tier::Read => &["Read", "Grep", "Glob", "Task"],
        Tier::Edit => &[
            "Read",
            "Grep",
            "Glob",
            "Task",
            "Edit",
            "Write",
            "NotebookEdit",
        ],
        Tier::Full => &[
            "Read",
            "Grep",
            "Glob",
            "Task",
            "Edit",
            "Write",
            "NotebookEdit",
            "Bash",
        ],
    }
}

/// `plan` is what makes the read tier read-only in spirit as well as in capability; the tools
/// alone would already stop it, but a process told it is planning does not spend a turn
/// trying to act and failing. `acceptEdits` is what lets the edit tier work without a prompt
/// per file — the grant was made once, for this repository, and re-asking per file would
/// train the reflex that grants everything.
fn mode(tier: Tier) -> &'static str {
    match tier {
        Tier::Read => "plan",
        Tier::Edit | Tier::Full => "acceptEdits",
    }
}

/// The complete command line for one message.
///
/// The prompt is not here: it goes down the process's stdin, because Windows caps a command
/// line at 32767 characters and a pasted stack trace passes that easily. `claude -p` with no
/// positional prompt reads stdin as the prompt, so this costs nothing and removes the limit.
///
/// `--setting-sources user` alone means only the machine's own settings, never the
/// repository's. That is not tidiness: a scanned repository's `.claude/settings.json` can
/// carry a `SessionStart` hook, hooks are arbitrary shell living entirely outside the tool
/// system, and `-p` skips the trust prompt that would otherwise ask about it. Verified by
/// putting such a hook in a scratch repository — it ran with `--tools ""`, and did not run
/// once this flag was passed. GitDash's whole job is repositories cloned from somewhere else,
/// so every one of them is untrusted input, which is why adding `project` is per repository,
/// off by default, and confirmed in a dialog that says so.
pub(crate) fn argv(tier: Tier, session: &str, resume: bool, project_settings: bool) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    let mut push = |s: &str| args.push(s.to_owned());

    // No positional prompt, so stdin is read as the prompt.
    push("-p");
    push("--output-format");
    push("stream-json");
    // stream-json output is refused without it, whatever else is on the line.
    push("--verbose");
    // Text arrives in chunks rather than one block per message, which is the difference
    // between a reply that types itself out and a pane that sits blank and then fills.
    push("--include-partial-messages");
    push("--tools");
    push(&tools(tier).join(","));
    push("--permission-mode");
    push(mode(tier));
    push("--setting-sources");
    push(if project_settings {
        "user,project"
    } else {
        "user"
    });
    // --tools governs the built-in set only, and says nothing about MCP. Without this, tools
    // from the user's own account-level connectors join the session unannounced.
    push("--strict-mcp-config");
    // What the shell tier may not do. Deny rules are the one permission mechanism that is
    // honoured in print mode — an allowlist is not, which is why there is no tier between
    // "no shell" and this one.
    if tier == Tier::Full {
        push("--disallowedTools");
        for rule in floor::CLAUDE_DENIED {
            push(rule);
        }
    }
    push(if resume { "--resume" } else { "--session-id" });
    push(session);
    args
}

/// Every place a `claude` executable is looked for, best first.
///
/// The order says "a CLI the user installed always wins". Only when none of those exist does
/// the last candidate — the copy bundled inside the Claude desktop application — get a turn.
/// That path is another program's private, version-pinned cache with no stability contract,
/// which is exactly why it is last and why the resolved path is shown in the interface: when
/// an update moves it, what GitDash chose is visible rather than mysterious.
fn candidates(over: Option<&str>) -> Vec<PathBuf> {
    if let Some(p) = over.filter(|s| !s.trim().is_empty()) {
        // An explicit choice is the only candidate. Falling through to the search would mean
        // silently running a different binary than the one the user pointed at.
        return vec![PathBuf::from(p)];
    }

    let mut out = Vec::new();
    let home =
        std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);

    // Where the native installer puts it, and the one location Anthropic's own instructions
    // add to PATH — which a Finder-launched .app never reads, so it is checked directly.
    if let Some(h) = &home {
        out.push(h.join(".local").join("bin").join(EXE));
    }
    out.extend(cli::path_candidates(EXE));
    if let Some(h) = &home {
        out.push(h.join(".claude").join("local").join(EXE));
    }

    // Last: the desktop application's bundled copy. Versions sort descending so this is not
    // pinned to whichever one happened to be installed when this was written. The sibling
    // `claude-code-vm/` tree is deliberately never globbed — it holds a Linux binary that
    // cannot run here.
    #[cfg(target_os = "macos")]
    if let Some(h) = &home {
        let root = h.join("Library/Application Support/Claude/claude-code");
        if let Ok(entries) = std::fs::read_dir(&root) {
            let mut versions: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
            versions.sort();
            for v in versions.into_iter().rev() {
                out.push(v.join("claude.app/Contents/MacOS/claude"));
            }
        }
    }

    out
}

/// The first candidate that exists, or an error naming every one that did not.
///
/// Modelled on `engine::locate`: "couldn't find it" is only actionable when it says where it
/// looked.
fn locate(over: Option<&str>) -> Result<PathBuf, String> {
    cli::locate("Claude Code", &candidates(over))
}

/// Run the executable for a short, read-only answer and take stdout.
fn ask(exe: &Path, args: &[&str]) -> Result<String, String> {
    let out = cli::capture(exe, args)?;
    if !out.status.success() && out.stdout.is_empty() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return Err(if err.is_empty() {
            format!("{} failed", exe.display())
        } else {
            err
        });
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub(super) fn caps() -> ProviderCaps {
    ProviderCaps {
        id: "claude".into(),
        label: "Claude Code".into(),
        tiers: vec![Tier::Read, Tier::Edit, Tier::Full],
        runs_commands: vec![Tier::Full],
        command_policy: CommandPolicy::DenyMutatingGit,
        project_settings: true,
        needs_exe: true,
        interactive_cli: true,
        needs_key: false,
        endpoint_address: EndpointAddress::None,
        resumable: true,
    }
}

impl Provider for Claude {
    fn caps(&self) -> ProviderCaps {
        caps()
    }

    fn interactive_executable(&self, cfg: &ProviderConfig) -> Result<PathBuf, String> {
        locate(cfg.exe.as_deref())
    }

    /// Whether Claude Code is present and signed in.
    ///
    /// GitDash never handles the credential itself: authentication belongs to Claude Code and
    /// lives wherever it keeps it. This only reads back the answer, so that "not signed in" is
    /// stated plainly instead of surfacing as a failed first message.
    fn probe(&self, cfg: &ProviderConfig, _credentials: &dyn CredentialStore) -> Probe {
        let (mut probe, path) = match cli::begin_probe(caps(), locate(cfg.exe.as_deref()), |p| {
            ask(p, &["--version"])
        }) {
            Ok(started) => started,
            Err(probe) => return *probe,
        };

        // `auth status` prints JSON. A shape we cannot read is reported as "not signed in"
        // with the reason kept, rather than being taken for a yes.
        let (logged_in, detail) = match ask(&path, &["auth", "status"]) {
            Ok(text) => match serde_json::from_str::<Value>(text.trim()) {
                Ok(v) => (
                    v.get("loggedIn").and_then(Value::as_bool).unwrap_or(false),
                    v.get("authMethod")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                ),
                Err(e) => (false, format!("unreadable auth status: {e}")),
            },
            Err(e) => (false, e),
        };
        probe.detail = detail;
        if !logged_in {
            probe.problem = Some(cli::signed_out(&path, "claude auth login"));
        }
        probe
    }

    fn run(
        &self,
        cfg: &ProviderConfig,
        req: &TurnRequest,
        _credentials: &dyn CredentialStore,
        turn: &Turn,
    ) -> Result<(), String> {
        let resume = req.session.is_some();
        let session = req.session.clone().unwrap_or_else(session_id);
        let args = argv(req.tier, &session, resume, req.project_settings);
        floor::check_claude(&args, req.tier)?;
        let path = locate(cfg.exe.as_deref())?;

        let granted = tools(req.tier);
        let outcome = cli::stream_cli(
            &path,
            &args,
            &req.repo,
            &req.prompt,
            turn,
            &mut |line, turn| decode::decode(line, &mut |event| turn.emit(event), granted),
        )?;
        cli::finish(outcome, "Claude Code")
    }
}

/// A UUID-shaped name for one Claude conversation.
///
/// Claude Code insists on the shape, while uniqueness keeps simultaneous conversations from
/// becoming one conversation. It names local state and need not be unguessable, so the clock,
/// process id, and a counter provide it without another dependency.
fn session_id() -> String {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);

    let mut b = [0u8; 16];
    b[0..8].copy_from_slice(&nanos.to_be_bytes());
    b[8..12].copy_from_slice(&std::process::id().to_be_bytes());
    b[12..16].copy_from_slice(&NEXT.fetch_add(1, Ordering::Relaxed).to_be_bytes());
    // The version and variant nibbles a version-4 UUID is recognised by. Parsers reject the
    // shape without them, and the bits they overwrite are the ones the clock changes fastest.
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;

    let hex = |s: &[u8]| s.iter().map(|x| format!("{x:02x}")).collect::<String>();
    format!(
        "{}-{}-{}-{}-{}",
        hex(&b[0..4]),
        hex(&b[4..6]),
        hex(&b[6..8]),
        hex(&b[8..10]),
        hex(&b[10..16])
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_name_is_shaped_like_the_uuid_the_cli_demands() {
        let id = session_id();
        let parts: Vec<&str> = id.split('-').collect();
        assert_eq!(
            parts.iter().map(|p| p.len()).collect::<Vec<_>>(),
            vec![8, 4, 4, 4, 12]
        );
        assert!(id.chars().all(|c| c == '-' || c.is_ascii_hexdigit()));
        assert_eq!(
            &parts[2][..1],
            "4",
            "`--session-id` rejects anything not shaped like a v4"
        );
    }

    #[test]
    fn two_conversations_never_share_a_name() {
        let ids: Vec<String> = (0..1000).map(|_| session_id()).collect();
        let mut unique = ids.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(
            unique.len(),
            ids.len(),
            "two threads asking at the same instant get consecutive counter values, which is \
             the half of this that the clock cannot provide"
        );
    }

    #[test]
    fn an_explicit_executable_is_the_only_candidate() {
        assert_eq!(
            candidates(Some("/somewhere/claude")),
            vec![PathBuf::from("/somewhere/claude")],
            "when the user has pointed at a binary, searching on past it would run something \
             other than what they chose — and the pane reports the resolved path, which would \
             then be a lie"
        );
    }

    #[test]
    fn a_blank_override_falls_back_to_the_search() {
        assert!(
            candidates(Some("  ")).len() > 1,
            "the setting is a string and starts empty. Treating that as a choice would make the \
             tab unusable until it is filled in."
        );
    }

    #[test]
    fn not_finding_it_says_where_it_looked() {
        let err = locate(Some("/nonexistent/claude")).expect_err("this path does not exist");
        assert!(
            err.contains("/nonexistent/claude"),
            "'couldn't find Claude Code' is only actionable when it names the paths tried — the \
             same reason engine::locate lists its own"
        );
    }

    #[test]
    fn resuming_and_starting_differ_by_one_flag_and_nothing_else() {
        let fresh = argv(Tier::Edit, "abc", false, false);
        let again = argv(Tier::Edit, "abc", true, false);
        assert!(
            fresh.contains(&"--session-id".to_string()) && !fresh.contains(&"--resume".to_string())
        );
        assert!(
            again.contains(&"--resume".to_string()) && !again.contains(&"--session-id".to_string())
        );
        assert_eq!(fresh.len(), again.len());
    }

    #[test]
    fn the_repositorys_own_configuration_is_off_unless_it_was_asked_for() {
        let value = |args: &[String]| {
            args[args
                .iter()
                .position(|a| a == "--setting-sources")
                .expect("present")
                + 1]
            .clone()
        };
        assert_eq!(value(&argv(Tier::Edit, "abc", false, false)), "user");
        assert_eq!(
            value(&argv(Tier::Edit, "abc", false, true)),
            "user,project",
            "a scanned repository's .claude/ can carry a SessionStart hook, which is arbitrary \
             shell outside the tool system — so this is per repository and confirmed"
        );
    }

    #[test]
    fn capabilities_disclose_the_shells_git_write_guard() {
        let caps = caps();
        assert_eq!(caps.runs_commands, vec![Tier::Full]);
        assert_eq!(caps.command_policy, CommandPolicy::DenyMutatingGit);
        assert_eq!(caps.endpoint_address, EndpointAddress::None);
    }
}
