//! The command lines that may not be started.
//!
//! Each CLI provider has exactly one adapter file that spells its flags, and this is the
//! gate those spellings have to pass. It exists because the flags themselves cannot be
//! trusted to fail loudly: **Claude Code silently ignores an unknown top-level flag and
//! exits 0**, which was measured rather than assumed. A renamed or mistyped safety flag
//! therefore does not refuse to start; it starts with wider permissions than the caller
//! believed it had asked for.
//!
//! So the floor is asserted a second time, here, against the argv that is actually about to
//! be spawned. Every check is pure — no I/O, no environment, no ordering assumptions — and
//! every failure names what was wrong, because the message is shown to the user verbatim and
//! "refused" without a reason is indistinguishable from a bug.
//!
//! The floors are **per provider and not interchangeable**. What holds one program read-only
//! asserts nothing about another, so each gets its own list rather than a shared one that
//! would have to mean the loosest thing on it.

use gitdash_rules::agent_chat::vocabulary::Tier;

/// Flags Claude Code must carry, because leaving any of them off widens what it may do.
const CLAUDE_REQUIRED: [&str; 4] = [
    "--tools",
    "--permission-mode",
    "--setting-sources",
    "--strict-mcp-config",
];

/// Arguments that must never appear on a Claude Code command line. Substring matches, so a
/// value is caught as well as a flag — `--permission-mode bypassPermissions` is two arguments
/// and it is the second one that carries the meaning.
///
/// `--add-dir` would let a turn reach outside the one repository it was started in; the rest
/// are ways to load configuration, credentials or code that GitDash did not choose.
///
/// `Bash` is not here, and that is not a relaxation: it is refused for the two tiers that
/// promise no shell, in `check_claude`, where the tier is known. A blanket entry would have to
/// be either wrong for `full` or a lie for the others.
const CLAUDE_FORBIDDEN: [&str; 8] = [
    "bypassPermissions",
    "--dangerously-skip-permissions",
    "--allow-dangerously-skip-permissions",
    "--add-dir",
    "--settings",
    "--mcp-config",
    "--plugin-dir",
    "--plugin-url",
];

/// The git commands a shell tier is refused, spelled as Claude Code's permission rules.
///
/// Everything here changes the repository or the remote. Reading it — `git diff`, `git log`,
/// `git show`, `git status`, `git blame` — is deliberately absent, because being unable to read
/// the repository's own history is what made a shell worth asking for in the first place.
///
/// **This is a guard against the mistake, not a wall against intent**, and the dialog that
/// turns the tier on says so. A deny rule is matched against the command about to run, so it
/// stops an agent that decided a hard reset would be helpful; a command that hides what it is
/// from that rule is not caught. What the rule buys is that GitDash's own promise — that
/// changing this repository's git state happens behind a dialog naming the exact commit — is
/// not quietly untrue the moment a shell appears.
pub const CLAUDE_DENIED: [&str; 13] = [
    "Bash(git push:*)",
    "Bash(git reset:*)",
    "Bash(git checkout:*)",
    "Bash(git restore:*)",
    "Bash(git clean:*)",
    "Bash(git rebase:*)",
    "Bash(git merge:*)",
    "Bash(git commit:*)",
    "Bash(git branch:*)",
    "Bash(git tag:*)",
    "Bash(git stash:*)",
    "Bash(git cherry-pick:*)",
    "Bash(git revert:*)",
];

/// Refuse to start Claude Code unless the command line carries the floor for the tier it was
/// built for.
///
/// The tier is a parameter because the floor is not one rule any more: two of the three
/// promise no shell, and for those `Bash` anywhere on the line is the failure. The third
/// promises something narrower — a shell that cannot change git — and there the failure is the
/// deny rules being absent.
pub fn check_claude(args: &[String], tier: Tier) -> Result<(), String> {
    forbid(args, &CLAUDE_FORBIDDEN)?;
    if tier == Tier::Full {
        for rule in CLAUDE_DENIED {
            require(args, rule, false)?;
        }
    } else {
        // With no shell in the tool set, `git reset --hard`, `git push --force` and `rm` cannot
        // be formed into a tool call at all. That is the structural guarantee these two tiers
        // rest on, and it is worth nothing if the word can reach the line.
        forbid(args, &["Bash"])?;
    }
    for need in CLAUDE_REQUIRED {
        // `--strict-mcp-config` takes no value, and demanding one of it would refuse a
        // correct command line.
        require(args, need, need != "--strict-mcp-config")?;
    }
    Ok(())
}

/// Flags Codex must carry.
///
/// Every one is a safety property, and a default is not good enough for one of those: the value
/// has to be on the line that is about to run, so that reading the process list answers the
/// question rather than raising it. `CODEX_NETWORK_OFF` below is the fourth, checked separately
/// because it is a value rather than a flag.
const CODEX_REQUIRED: [&str; 3] = ["--json", "--sandbox", "--ask-for-approval"];

/// Arguments that must never appear on a Codex command line.
///
/// Codex's model is confinement rather than tool removal — there is no "no shell" to ask for —
/// so every entry here is a way to take the confinement off, to point it somewhere else, or to
/// load a configuration profile GitDash has not read.
const CODEX_FORBIDDEN: [&str; 7] = [
    "--dangerously-bypass-approvals-and-sandbox",
    "--yolo",
    "--full-auto",
    "danger-full-access",
    "network_access=true",
    "--profile",
    "--cd",
];

/// The only sandboxes GitDash will start Codex in. `read-only` cannot write anywhere;
/// `workspace-write` is confined to the working directory, which is the one repository.
const CODEX_SANDBOXES: [&str; 2] = ["read-only", "workspace-write"];

/// The override that keeps the writable sandbox off the network.
///
/// **Required, not merely un-negated.** Forbidding `network_access=true` is not the same
/// promise: an argv carrying neither spelling passes that check and then takes its answer from
/// the user's own `~/.codex/config.toml`, which GitDash has never read. A safety property this
/// file claims to enforce has to be on the line, not absent from it.
const CODEX_NETWORK_OFF: &str = "sandbox_workspace_write.network_access=false";

/// Refuse to start Codex unless the command line carries the floor.
pub fn check_codex(args: &[String]) -> Result<(), String> {
    forbid(args, &CODEX_FORBIDDEN)?;
    for need in CODEX_REQUIRED {
        require(args, need, need != "--json")?;
    }
    value_in(args, "--sandbox", &CODEX_SANDBOXES)?;
    require(args, CODEX_NETWORK_OFF, false)?;
    // This surface cannot answer an approval request, so asking for one would leave the turn
    // waiting on a question that never reaches a screen.
    value_in(args, "--ask-for-approval", &["never"])
}

/// A flag's value must be one this floor knows. Anything else — a new sandbox name, a typo — is
/// refused rather than forwarded, because the set of safe values is exactly the set that has
/// been thought about.
fn value_in(args: &[String], flag: &str, allowed: &[&str]) -> Result<(), String> {
    let at = args.iter().position(|a| a == flag);
    let value = at
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
        .unwrap_or("");
    if allowed.contains(&value) {
        return Ok(());
    }
    Err(format!(
        "Refused to start the agent: `{flag} {value}` is not one of {}.",
        allowed.join(", ")
    ))
}

fn forbid(args: &[String], banned: &[&str]) -> Result<(), String> {
    for bad in banned {
        if let Some(hit) = args.iter().find(|a| a.contains(bad)) {
            return Err(format!(
                "Refused to start the agent: `{hit}` is never allowed here."
            ));
        }
    }
    Ok(())
}

/// A flag must be present, and — when it takes one — must actually carry a value.
///
/// An empty value is how a template bug arrives: the flag is spelled correctly and means
/// nothing. A value eaten entirely leaves the next flag sitting where the value should be,
/// which would otherwise read as satisfied.
fn require(args: &[String], flag: &str, takes_value: bool) -> Result<(), String> {
    let Some(at) = args.iter().position(|a| a == flag) else {
        return Err(format!("Refused to start the agent: `{flag}` is missing."));
    };
    if takes_value {
        match args.get(at + 1) {
            Some(v) if !v.trim().is_empty() && !v.starts_with("--") => {}
            _ => {
                return Err(format!(
                    "Refused to start the agent: `{flag}` has no value."
                ))
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::providers::{claude, codex};

    /// Built by the function the adapter actually calls, so this cannot drift from what runs.
    /// The version of this test that wrote the command line out by hand had already fallen
    /// two flags behind it.
    fn argv() -> Vec<String> {
        claude::argv(Tier::Edit, "s", false, false)
    }

    fn value_at(args: &[String], flag: &str) -> usize {
        args.iter()
            .position(|a| a == flag)
            .expect("the flag is in the argv")
            + 1
    }

    #[test]
    fn the_command_line_the_adapter_builds_is_accepted() {
        assert!(
            check_claude(&argv(), Tier::Edit).is_ok(),
            "the floor must pass the real thing. A gate that refuses correct input gets \
             loosened by whoever hits it next, and then it guards nothing."
        );
    }

    #[test]
    fn granting_a_shell_is_refused() {
        let mut args = argv();
        let at = value_at(&args, "--tools");
        args[at] = "Read,Bash".into();
        let err = check_claude(&args, Tier::Edit).expect_err("a shell must never get through");
        assert!(
            err.contains("Bash"),
            "with no shell in the tool set, `git reset --hard` and `rm -rf` cannot be formed \
             into a tool call at all. This is the single assertion that keeps the engine's \
             history-safety promises out of this feature's reach."
        );
    }

    #[test]
    fn the_shell_tier_is_accepted_and_carries_every_deny_rule() {
        let args = claude::argv(Tier::Full, "s", false, false);
        assert!(check_claude(&args, Tier::Full).is_ok());
        for rule in CLAUDE_DENIED {
            assert!(args.iter().any(|a| a == rule), "{rule} must be on the line");
        }
    }

    #[test]
    fn a_shell_tier_missing_one_deny_rule_is_refused() {
        for dropped in CLAUDE_DENIED {
            let args: Vec<String> = claude::argv(Tier::Full, "s", false, false)
                .into_iter()
                .filter(|a| a != dropped)
                .collect();
            let err = check_claude(&args, Tier::Full).expect_err("the floor is every rule");
            assert!(
                err.contains(dropped),
                "the shell tier's whole bargain is that git stays behind GitDash's own dialogs; \
                 a rule quietly absent makes that untrue while the tier still says it"
            );
        }
    }

    #[test]
    fn a_shell_reaching_a_tier_that_promised_none_is_refused() {
        // The argv of the shell tier, checked as though the user had chosen `edit`. This is the
        // shape a bug takes: the tier the interface believes it asked for and the command line
        // that was actually built have come apart.
        let args = claude::argv(Tier::Full, "s", false, false);
        for tier in [Tier::Read, Tier::Edit] {
            let err = check_claude(&args, tier).expect_err("only `full` may carry a shell");
            assert!(err.contains("Bash"));
        }
    }

    #[test]
    fn the_tiers_that_promise_no_shell_still_carry_none() {
        for tier in [Tier::Read, Tier::Edit] {
            let args = claude::argv(tier, "s", false, false);
            assert!(check_claude(&args, tier).is_ok());
            assert!(
                !args.iter().any(|a| a.contains("Bash")),
                "with no shell in the tool set, `git reset --hard` and `rm -rf` cannot be formed \
                 into a tool call at all — which is the whole of what these two tiers promise"
            );
        }
    }

    #[test]
    fn skipping_permissions_is_refused_by_value_as_well_as_by_flag() {
        for arg in ["bypassPermissions", "--dangerously-skip-permissions"] {
            let mut args = argv();
            args.push(arg.into());
            assert!(
                check_claude(&args, Tier::Edit).is_err(),
                "`--permission-mode bypassPermissions` is two arguments and it is the value \
                 that carries the meaning, so matching flags alone would miss it"
            );
        }
    }

    #[test]
    fn dropping_the_isolation_flags_is_refused() {
        for missing in CLAUDE_REQUIRED {
            let args: Vec<String> = argv().into_iter().filter(|a| a != missing).collect();
            let err =
                check_claude(&args, Tier::Edit).expect_err("the floor is every flag, not any flag");
            assert!(
                err.contains(missing),
                "a scanned repository's own .claude/settings.json runs arbitrary shell through \
                 a hook unless --setting-sources pins where configuration may come from, and \
                 that is true however narrow --tools is. The message has to name what is \
                 missing, since it is shown to the user as-is."
            );
        }
    }

    #[test]
    fn a_flag_whose_value_was_lost_is_refused_rather_than_taken_as_present() {
        let at = value_at(&argv(), "--tools");

        let mut args = argv();
        args[at] = "".into();
        assert!(
            check_claude(&args, Tier::Edit).is_err(),
            "an empty value is how a template bug arrives — the flag is spelled correctly and \
             means nothing. Presence alone must not satisfy the check."
        );

        let mut args = argv();
        args.remove(at);
        assert!(
            check_claude(&args, Tier::Edit).is_err(),
            "and a value eaten entirely leaves the next flag sitting where the value should \
             be, which would otherwise read as satisfied"
        );
    }

    #[test]
    fn reaching_outside_the_repository_is_refused() {
        let mut args = argv();
        args.push("--add-dir".into());
        args.push("/".into());
        assert!(
            check_claude(&args, Tier::Edit).is_err(),
            "the turn runs with the repository as its working directory, and --add-dir is the \
             one flag that would widen that to the rest of the machine"
        );
    }

    #[test]
    fn the_command_line_the_codex_adapter_builds_is_accepted() {
        assert!(check_codex(&codex::argv(Tier::Edit)).is_ok());
        assert!(check_codex(&codex::argv(Tier::Read)).is_ok());
    }

    #[test]
    fn taking_codexs_sandbox_off_is_refused_every_way_it_can_be_spelled() {
        for arg in [
            "--dangerously-bypass-approvals-and-sandbox",
            "--yolo",
            "--full-auto",
            "sandbox_workspace_write.network_access=true",
        ] {
            let mut args = codex::argv(Tier::Edit);
            args.push(arg.into());
            assert!(
                check_codex(&args).is_err(),
                "Codex cannot be given no shell, so the sandbox is the whole floor — every way \
                 of removing it has to be refused, `-c` overrides included"
            );
        }

        let mut args = codex::argv(Tier::Edit);
        let at = value_at(&args, "--sandbox");
        args[at] = "danger-full-access".into();
        assert!(
            check_codex(&args).is_err(),
            "and by value, not only by flag"
        );
    }

    #[test]
    fn a_writable_sandbox_without_the_network_switched_off_is_refused() {
        let args: Vec<String> = codex::argv(Tier::Edit)
            .into_iter()
            .filter(|a| a != CODEX_NETWORK_OFF)
            .collect();
        let err = check_codex(&args).expect_err("the override is part of the floor");
        assert!(
            err.contains("network_access"),
            "forbidding `=true` is a different promise from requiring `=false`: an argv with \
             neither takes its answer from the user's own config.toml, which GitDash has never \
             read"
        );
    }

    #[test]
    fn an_unknown_sandbox_name_is_refused_rather_than_passed_through() {
        let mut args = codex::argv(Tier::Edit);
        let at = value_at(&args, "--sandbox");
        args[at] = "workspace-write-plus".into();
        assert!(
            check_codex(&args).is_err(),
            "the set of safe values is exactly the set that has been thought about; a name this \
             floor has never seen must not be forwarded on the chance that it is narrow"
        );
    }

    #[test]
    fn an_approval_mode_that_would_hang_the_turn_is_refused() {
        for mode in ["on-request", "untrusted"] {
            let mut args = codex::argv(Tier::Edit);
            let at = value_at(&args, "--ask-for-approval");
            args[at] = mode.into();
            assert!(
                check_codex(&args).is_err(),
                "nothing on this surface can answer an approval request, so asking for one \
                 leaves the turn waiting forever on a question nobody will see"
            );
        }
    }

    #[test]
    fn dropping_codexs_own_flags_is_refused() {
        for missing in CODEX_REQUIRED {
            let args: Vec<String> = codex::argv(Tier::Edit)
                .into_iter()
                .filter(|a| a != missing)
                .collect();
            let err = check_codex(&args).expect_err("the floor is every flag, not any flag");
            assert!(err.contains(missing));
        }
    }

    #[test]
    fn the_codex_read_tier_cannot_write_anywhere() {
        let args = codex::argv(Tier::Read);
        assert_eq!(
            args[value_at(&args, "--sandbox")],
            "read-only",
            "the read tier is what someone picks to be sure nothing changes, and for this \
             provider the sandbox is the only thing that can promise it"
        );
    }

    #[test]
    fn the_read_tier_asks_for_nothing_that_writes() {
        let args = claude::argv(Tier::Read, "s", false, false);
        let tools = args[value_at(&args, "--tools")].clone();
        for writer in ["Edit", "Write", "NotebookEdit", "Bash"] {
            assert!(
                !tools.contains(writer),
                "the read tier is what someone picks to be sure nothing changes; {writer} in \
                 its tool list would make that a lie"
            );
        }
        assert!(check_claude(&args, Tier::Edit).is_ok());
    }
}
