//! OpenAI Codex CLI.
//!
//! The same shape as the Claude Code adapter — find the copy the user has, run it in one
//! repository, turn its stdout into events — over a different wire and, more importantly,
//! a **different kind of safety floor**.
//!
//! Claude Code is held read-only by being handed no tool that writes. Codex has no such knob:
//! running commands is how it works at all, so what confines it is an operating-system
//! sandbox. `read-only` cannot write anywhere; `workspace-write` is confined to the working
//! directory, which is the one repository, with the network off. As enforcement that is
//! stronger than trusting a program's account of its own tool list — but it bounds the
//! *filesystem*, not git semantics: inside `workspace-write`, Codex can run `git` in that
//! repository. GitDash cannot subtract that capability, so it does not pretend to. `caps()`
//! reports `runs_commands`, the edit tier starts switched off, and turning it on is a dialog
//! that says this in as many words.
//!
//! **This is the only file that spells a `codex` flag.**
//!
//! Written against the documented `codex exec --json` surface (openai/codex, July 2026) and
//! verified against the CLI bundled with the ChatGPT desktop application. The decoder remains
//! total in both directions: every item type is optional, and the assistant's message is
//! accepted under both the name it has now and the one it had before it was renamed.

mod decode;

use crate::agents::{cli_runtime as cli, safety::floor};
use gitdash_client::ports::agent_keys::CredentialStore;
use gitdash_client::ports::agent_provider::Provider;
use gitdash_client::ports::agent_provider::Turn;
use gitdash_client::ports::agent_provider::{ProviderConfig, TurnRequest};
use gitdash_rules::agent_chat::vocabulary::{CommandPolicy, EndpointAddress, Probe, Problem, ProviderCaps, Tier};
use std::path::{Path, PathBuf};

#[cfg(windows)]
const EXE: &str = "codex.exe";
#[cfg(not(windows))]
const EXE: &str = "codex";

pub(super) struct Codex;

/// Which sandbox each tier runs in. `read-only` is the whole floor for the read tier: no write
/// can land anywhere on the machine, so nothing the model decides to do can matter.
///
/// `full` is not a tier Codex offers — `caps()` lists two — and `agent_turn` refuses a tier a
/// provider never offered before reaching here. It still gets an answer rather than a wildcard,
/// because rustc asking the question is the point: if Codex ever grows a third tier, the
/// narrowest sandbox is the one that cannot surprise anyone in the release that forgets to
/// revisit this.
fn sandbox(tier: Tier) -> &'static str {
    match tier {
        Tier::Read | Tier::Full => "read-only",
        Tier::Edit => "workspace-write",
    }
}

/// The flags that configure one run.
///
/// `--ask-for-approval never` looks like the loosest choice and is the opposite. This surface
/// cannot show an approval dialog — a request for one arrives as a line nobody can answer, and
/// the turn would wait forever on a question that never reaches a screen — so the honest
/// setting is the one where a blocked operation fails back to the model at once and the
/// sandbox is what actually holds.
pub(crate) fn argv(tier: Tier) -> Vec<String> {
    // Approval policy is a top-level Codex option. Older CLIs also accepted it after `exec`,
    // but the copy bundled with the ChatGPT desktop application does not: keeping it before
    // the subcommand is accepted by both and still leaves the policy visible on the line.
    let mut args: Vec<String> = [
        "--ask-for-approval",
        "never",
        "exec",
        "--json",
        "--sandbox",
        sandbox(tier),
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();

    // Spelled even though it is already the default. A safety property that holds only because
    // nobody changed a setting is not a property this file is willing to assert; written on the
    // line it is visible in the process list, and the floor checks that it is there.
    args.push("-c".into());
    args.push("sandbox_workspace_write.network_access=false".into());
    args
}

/// The command line for one message.
///
/// The prompt is not on it. A lone `-` where the prompt would go is what makes `codex exec`
/// read it from stdin — the CLI's own help states that stdin is used only when no prompt
/// argument is given or when `-` is — and that matters for the reason it does with Claude
/// Code: Windows caps a command line at 32767 characters and a pasted stack trace passes it.
///
/// Flag order is load-bearing. `--ask-for-approval` is global and has to precede `exec`; then
/// `resume` is a subcommand of `exec`, so the flags that configure that run have to come before
/// it or they are parsed as the resume subcommand's own and rejected.
fn turn_argv(tier: Tier, session: Option<&str>) -> Vec<String> {
    let mut args = argv(tier);
    if let Some(id) = session {
        args.push("resume".into());
        args.push(id.to_owned());
    }
    args.push("-".into());
    args
}

/// Every place a `codex` executable is looked for, best first. Same rule as Claude Code's: an
/// explicit choice is the only candidate, and a CLI on the path beats anything guessed at.
fn candidates(over: Option<&str>) -> Vec<PathBuf> {
    if let Some(p) = over.filter(|s| !s.trim().is_empty()) {
        return vec![PathBuf::from(p)];
    }

    let mut out = cli::path_candidates(EXE);
    if let Some(h) = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }) {
        let home = PathBuf::from(h);
        // Where `npm i -g @openai/codex` lands when npm's prefix is the user's own directory,
        // which is what every version manager sets up.
        out.push(home.join(".npm-global").join("bin").join(EXE));
        out.push(home.join(".local").join("bin").join(EXE));
        out.push(home.join(".codex").join("bin").join(EXE));

        // The desktop application was originally named Codex and is now named ChatGPT. Both
        // versions bundle the CLI as a Resources child rather than installing it on PATH.
        // Keep these guesses last: an independently installed CLI is the user's explicit
        // command-line choice and should win over another application's private copy.
        #[cfg(target_os = "macos")]
        for app in ["ChatGPT.app", "Codex.app"] {
            out.push(
                home.join("Applications")
                    .join(app)
                    .join("Contents/Resources")
                    .join(EXE),
            );
        }
    }
    #[cfg(target_os = "macos")]
    for app in ["ChatGPT.app", "Codex.app"] {
        out.push(
            PathBuf::from("/Applications")
                .join(app)
                .join("Contents/Resources")
                .join(EXE),
        );
    }
    out
}

fn locate(over: Option<&str>) -> Result<PathBuf, String> {
    cli::locate("Codex", &candidates(over))
}

pub(super) fn caps() -> ProviderCaps {
    ProviderCaps {
        id: "codex".into(),
        label: "Codex".into(),
        tiers: vec![Tier::Read, Tier::Edit],
        // From `edit` upwards, unlike Claude Code, which only reaches a shell at `full`. This
        // is what stops the interface telling the same story about both.
        runs_commands: vec![Tier::Edit],
        command_policy: CommandPolicy::RepositorySandbox,
        // A repository's own `.codex/config.toml` is a thing, but Codex itself ignores the keys
        // that would matter for trust — the model provider and its base URL — and there is no
        // equivalent of `--setting-sources` to offer. A half-measure would be worse than the
        // control's absence, so there is no control.
        project_settings: false,
        needs_exe: true,
        interactive_cli: true,
        needs_key: false,
        endpoint_address: EndpointAddress::None,
        resumable: true,
    }
}

impl Provider for Codex {
    fn caps(&self) -> ProviderCaps {
        caps()
    }

    fn interactive_executable(&self, cfg: &ProviderConfig) -> Result<PathBuf, String> {
        locate(cfg.exe.as_deref())
    }

    fn probe(&self, cfg: &ProviderConfig, _credentials: &dyn CredentialStore) -> Probe {
        let (mut probe, path) = match cli::begin_probe(caps(), locate(cfg.exe.as_deref()), |p| {
            ask(p, &["--version"]).map(|(_, out)| out)
        }) {
            Ok(started) => started,
            Err(probe) => return *probe,
        };

        // `login status` has no JSON form. Its exit code is the documented signal and its one
        // line of output says which credential is in use, so both are kept: the code decides,
        // the line is shown.
        match ask(&path, &["login", "status"]) {
            Ok((true, out)) => probe.detail = out.trim().to_owned(),
            Ok((false, out)) => {
                probe.detail = out.trim().to_owned();
                probe.problem = Some(cli::signed_out(&path, "codex login"));
            }
            Err(message) => probe.problem = Some(Problem::Broken { message }),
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
        let args = turn_argv(req.tier, req.session.as_deref());
        floor::check_codex(&args)?;
        let path = locate(cfg.exe.as_deref())?;

        let mut seen = decode::Seen::default();
        let outcome = cli::stream_cli(
            &path,
            &args,
            &req.repo,
            &req.prompt,
            turn,
            &mut |line, turn| {
                decode::decode(line, &mut |e| turn.emit(e), &mut seen);
                Ok(())
            },
        )?;
        cli::finish(outcome, "Codex")
    }
}

/// Run the executable for a short answer, keeping whether it succeeded as well as what it
/// said. Unlike Claude Code's `auth status`, Codex reports being signed out through its exit
/// code rather than in the text, so both halves have to survive.
fn ask(exe: &Path, args: &[&str]) -> Result<(bool, String), String> {
    let out = cli::capture(exe, args)?;
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    if text.trim().is_empty() {
        text = String::from_utf8_lossy(&out.stderr).into_owned();
    }
    Ok((out.status.success(), text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_flags_precede_the_subcommands_that_cannot_parse_them() {
        let args = turn_argv(Tier::Edit, Some("t-42"));
        let approval = args
            .iter()
            .position(|a| a == "--ask-for-approval")
            .expect("approval is on the line");
        let exec = args
            .iter()
            .position(|a| a == "exec")
            .expect("exec is on the line");
        let resume = args
            .iter()
            .position(|a| a == "resume")
            .expect("resume is on the line");
        let sandbox = args
            .iter()
            .position(|a| a == "--sandbox")
            .expect("--sandbox is on the line");
        assert!(
            approval < exec,
            "approval is a global option; the ChatGPT-bundled CLI rejects it after `exec`"
        );
        assert!(
            sandbox < resume,
            "`resume` is a subcommand of `exec`, so a flag after it is parsed as the \
             subcommand's own and refused — which would take the sandbox with it"
        );
        assert_eq!(
            args.last().map(String::as_str),
            Some("-"),
            "the prompt still comes from stdin"
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn both_desktop_application_names_are_searched_for_the_bundled_cli() {
        let tried = candidates(None);
        for app in ["ChatGPT.app", "Codex.app"] {
            let path = PathBuf::from("/Applications")
                .join(app)
                .join("Contents/Resources")
                .join(EXE);
            assert!(
                tried.contains(&path),
                "the desktop application bundles Codex outside PATH, under either its current or former name"
            );
        }
    }

    #[test]
    fn an_explicit_executable_is_the_only_candidate() {
        assert_eq!(
            candidates(Some("/somewhere/codex")),
            vec![PathBuf::from("/somewhere/codex")]
        );
    }

    #[test]
    fn not_finding_it_says_where_it_looked() {
        let err = locate(Some("/nonexistent/codex")).expect_err("this path does not exist");
        assert!(err.contains("/nonexistent/codex"));
    }

    #[test]
    fn capabilities_disclose_the_repository_sandbox() {
        let caps = caps();
        assert_eq!(caps.runs_commands, vec![Tier::Edit]);
        assert_eq!(caps.command_policy, CommandPolicy::RepositorySandbox);
        assert_eq!(caps.endpoint_address, EndpointAddress::None);
    }
}
