//! What the agent may do in a repository, and when that may change without asking.
//!
//! A tier that runs commands is a shell, and a shell is the one capability GitDash cannot take
//! back from a provider once granted. So it is entered only through a confirmation, never by
//! default, never by switching provider, and never by restoring what an earlier run was granted.

use super::vocabulary::{CommandPolicy, ProviderCaps, Tier};

/// Editing is useful only when it does not grant a shell. [`starting_tier`] leaves out the tiers
/// that run commands first, so an unfamiliar provider can never inherit them from this.
const DEFAULT_TIER: Tier = Tier::Edit;

pub fn runs_commands(caps: &ProviderCaps, tier: Tier) -> bool {
    caps.runs_commands.contains(&tier)
}

/// Where a conversation starts: never with a shell.
pub fn starting_tier(caps: &ProviderCaps) -> Tier {
    let safe: Vec<Tier> = caps
        .tiers
        .iter()
        .copied()
        .filter(|tier| !runs_commands(caps, *tier))
        .collect();
    if safe.contains(&DEFAULT_TIER) {
        DEFAULT_TIER
    } else {
        safe.first().copied().unwrap_or(Tier::Read)
    }
}

/// A tier saved by an earlier run was granted behind a confirmation this run has not shown, so
/// one that brings a shell falls back to where a conversation starts. `None` for a provider that
/// is not known (yet): such a turn is refused anyway, and is held to reading until it is known.
pub fn restored_tier(caps: Option<&ProviderCaps>, tier: Tier) -> Tier {
    match caps {
        Some(caps) if !runs_commands(caps, tier) => tier,
        Some(caps) => starting_tier(caps),
        None => Tier::Read,
    }
}

/// Switching provider: a tier granted for one confers nothing on another.
pub fn switched_tier(caps: &ProviderCaps, tier: Tier) -> Tier {
    if !caps.tiers.contains(&tier) || runs_commands(caps, tier) {
        starting_tier(caps)
    } else {
        tier
    }
}

/// What the tier is called. The names say what the agent may do rather than how it is held to
/// it: a reader should not have to know that one provider is held by an empty tool set and
/// another by a sandbox.
pub fn tier_name(tier: Tier) -> &'static str {
    match tier {
        Tier::Read => "Read only",
        Tier::Edit => "Can edit",
        Tier::Full => "Can run",
    }
}

fn command_context(policy: CommandPolicy) -> &'static str {
    match policy {
        CommandPolicy::None => "with no declared command boundary",
        CommandPolicy::RepositorySandbox => "inside a repository-only sandbox",
        CommandPolicy::DenyMutatingGit => "with mutating git commands refused",
    }
}

/// What choosing the tier means for this provider.
pub fn tier_help(caps: &ProviderCaps, tier: Tier) -> String {
    if !runs_commands(caps, tier) {
        return match tier {
            Tier::Read => "Read files and answer questions; change nothing",
            Tier::Edit => "Read and edit files here. No shell, so it cannot reach git",
            Tier::Full => "Read and edit files here. No shell is available",
        }
        .to_string();
    }
    let context = command_context(caps.command_policy);
    match tier {
        Tier::Read => {
            format!("Read files and answer questions using commands {context}; change nothing")
        }
        Tier::Edit => format!("Read, edit, and run commands {context}"),
        Tier::Full => format!("Run tests, builds, and read git history {context}"),
    }
}

/// What the confirmation for a tier that runs commands says.
pub fn command_grant_message(caps: &ProviderCaps) -> String {
    let label = &caps.label;
    match caps.command_policy {
        CommandPolicy::RepositorySandbox => format!(
            "{label} works by running commands, so there is no setting that gives it \
             files without a shell. What confines it is a sandbox: it can read and write \
             inside this repository, and it can reach neither anything outside it nor the \
             network.\n\n\
             Inside that boundary it can run git, which means it can commit, reset or \
             rewrite this repository's history. GitDash's own git operations are \
             unaffected, and this grant applies to this repository only."
        ),
        CommandPolicy::DenyMutatingGit => format!(
            "{label} would get a shell in this repository — enough to run your tests, \
             your build, and the git commands that read history, which is what it needs to \
             see what actually changed.\n\n\
             The git commands that change things — push, reset, checkout, rebase, commit, \
             branch, stash — are refused. That refusal is a rule checked against each \
             command before it runs, so it stops a mistake; it is not a sandbox, and a \
             command written to disguise what it is would not be caught. Everything else a \
             shell can do in this directory, it can do.\n\n\
             This grant applies to this repository only."
        ),
        CommandPolicy::None => format!(
            "{label} reports command access for this tier without declaring how those commands \
             are constrained. Treat this as unrestricted access inside the repository.\n\n\
             This grant applies to this repository only."
        ),
    }
}

/// A turn asked for a tier the provider does not have.
pub fn not_offered(label: &str) -> String {
    format!("{label} does not offer that tier.")
}

/// A provider whose id the catalog does not know: settings can outlive one. Nothing can be run
/// with it, and the pane says so instead of failing to draw.
pub fn unknown_provider(id: &str) -> ProviderCaps {
    ProviderCaps {
        id: id.to_string(),
        label: id.to_string(),
        tiers: Vec::new(),
        runs_commands: Vec::new(),
        command_policy: CommandPolicy::None,
        project_settings: false,
        needs_exe: false,
        interactive_cli: false,
        needs_key: false,
        endpoint_address: super::vocabulary::EndpointAddress::None,
        resumable: false,
    }
}
