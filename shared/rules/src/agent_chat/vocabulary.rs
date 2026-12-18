//! The words every agent provider is described and heard in, whichever program it is.
//!
//! Everywhere else a shape crossing into TypeScript has one declaration and a generator
//! writes the other side. Agent *wire* formats could never join that rule — Claude Code's
//! stream-json belongs to Claude Code, and neither side owns it. But what comes out of an
//! adapter is **ours**, so it does join it, and the pane draws this vocabulary and no other.
//!
//! That is the whole point of the layer. A pane written against `AgentEvent` cannot acquire
//! an `if (provider === …)`, and a provider cannot be added by editing the pane.
//!
//! Adding a variant stays safe in the direction the contract already allows: folding events
//! into a transcript is total, so an event it has no case for is ignored rather than blanking
//! one.

use serde::{Deserialize, Serialize};
use specta::Type;

/// One thing that happened during a turn.
///
/// Deliberately flat. Tool calls carry their own id rather than nesting, because a transcript
/// is a list of things to read in order and a running tool has to be able to become a
/// finished one in place.
#[derive(Serialize, Type, Clone, Debug, PartialEq)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum AgentEvent {
    /// The conversation exists from here on. `session` is the handle that resumes it, and
    /// `tools` is what the provider says it can actually do — shown to the user, because a
    /// capability granted invisibly is a capability nobody audits.
    Started {
        session: String,
        model: Option<String>,
        tools: Vec<String>,
    },
    /// A piece of the answer as it is written.
    Text {
        delta: String,
    },
    /// A piece of the reasoning. Drawn quieter than the answer, and never mixed into it.
    Thinking {
        delta: String,
    },
    /// A tool call began. `verb` is what *kind* of thing it is, so the transcript can say it
    /// in a word without the interface having to know one provider's tool names.
    Tool {
        id: String,
        name: String,
        verb: ToolVerb,
        target: String,
    },
    ToolDone {
        id: String,
        failed: bool,
    },
    /// Worth saying, but not part of the answer: a rate limit, a retry, a provider notice.
    Note {
        text: String,
    },
    /// The turn is over.
    ///
    /// `text` is the whole answer for providers that do not stream it in pieces. The store
    /// uses it only when no `Text` arrived, which is a fact about the turn that happened
    /// rather than a property each provider has to declare.
    Done {
        failed: bool,
        text: Option<String>,
        cost_usd: Option<f64>,
        input_tokens: Option<u32>,
        output_tokens: Option<u32>,
    },
}

/// The Agent Client Protocol's tool vocabulary, which the recent agent surfaces have
/// converged on. Borrowed rather than invented, so that a provider speaking ACP later needs
/// no translation table and the words in this transcript match the words in the other tools
/// the user has open.
#[derive(Serialize, Deserialize, Type, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ToolVerb {
    Read,
    Edit,
    Delete,
    Search,
    Execute,
    Fetch,
    Think,
    Other,
}

/// What the agent may do in one repository.
///
/// The names mean the same thing to a reader for every provider, even though what enforces
/// them does not: Claude Code is held to `read` and `edit` by being given no tool that runs
/// anything, Codex by an operating-system sandbox. `ProviderCaps::runs_commands` names the
/// tiers where a shell is in play, so the difference is disclosed rather than averaged away.
///
/// `full` exists because there is no middle. Measured against Claude Code 2.1.219: in print
/// mode `--allowedTools` restricts nothing — a command outside the allowlist runs anyway under
/// both `default` and `acceptEdits` — so a "shell that may only read git" cannot be built out
/// of an allowlist. What a tool may do is decided by whether it is in `--tools` at all. Either
/// the agent has a shell or it does not, and pretending otherwise would be a promise made of
/// nothing.
#[derive(Serialize, Deserialize, Type, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum Tier {
    Read,
    Edit,
    Full,
}

/// What constrains command execution when a tier listed in `runs_commands` is chosen.
///
/// These are deliberately enforcement models rather than provider names. The interface has
/// to explain a shell grant accurately, while the provider adapter remains the one place that
/// knows which program implements that model.
#[derive(Serialize, Type, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum CommandPolicy {
    /// No tier for this provider runs commands.
    None,
    /// Commands run in an operating-system sandbox limited to this repository, with the
    /// network disabled. Git operations inside the repository remain possible.
    RepositorySandbox,
    /// The shell is not sandboxed, but commands that mutate git state are denied before they
    /// run. This guards against mistakes rather than disguised intent.
    DenyMutatingGit,
}

/// Whether a provider has an endpoint address, and who chooses it.
#[derive(Serialize, Type, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum EndpointAddress {
    /// A CLI provider rather than a model endpoint.
    None,
    /// The adapter owns the address; the interface shows it but does not offer to change it.
    Fixed,
    /// The user supplies the address for this endpoint.
    Editable,
}

/// Everything the interface needs in order to draw a provider without knowing which one it
/// is.
///
/// The alternative — branching on the provider's name inside the pane — is the thing this
/// struct exists to prevent. A capability nothing has an affordance for yet becomes a field
/// here and a control added once, rather than a condition threaded through the pane.
#[derive(Serialize, Type, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProviderCaps {
    pub id: String,
    /// What the picker calls it: the name of a program the user installed, spelled the way
    /// its own documentation spells it.
    pub label: String,
    /// Empty when there is nothing to choose. A provider with no tools has no tier, and the
    /// control disappears rather than offering two positions that mean the same thing.
    pub tiers: Vec<Tier>,
    /// The tiers at which a shell is in play. The interface must disclose these and must not
    /// enter one without asking, because a shell is the one capability GitDash cannot subtract
    /// from a provider once it is granted.
    ///
    /// A list rather than a flag because it is a property of the tier, not of the provider:
    /// Claude Code runs commands only at `full`, Codex from `edit` upwards.
    pub runs_commands: Vec<Tier>,
    /// The enforcement model the command-grant dialog must disclose. `None` accompanies an
    /// empty `runs_commands`; keeping both facts explicit makes tier checks and user-facing
    /// explanation independent of provider identity.
    pub command_policy: CommandPolicy,
    /// Whether the repository's own agent configuration can be loaded. A `.claude/` concept;
    /// false elsewhere, so the control disappears rather than lying.
    pub project_settings: bool,
    pub needs_exe: bool,
    /// Whether the repository menu can open this provider's own interactive CLI in the
    /// embedded terminal. This is separate from `needs_exe`: an executable can be a
    /// non-interactive transport, and a model endpoint has no local program to hand to a user.
    pub interactive_cli: bool,
    pub needs_key: bool,
    pub endpoint_address: EndpointAddress,
    /// Whether the provider holds the transcript and can be asked to continue it.
    pub resumable: bool,
}

/// Why a provider cannot be used, in the terms the user has to act in.
///
/// "Not installed" and "installed but signed out" need different answers, and used to be
/// found out by sending a message and reading the failure. Each variant carries the text
/// shown verbatim: a refusal without a reason is indistinguishable from a bug.
#[derive(Serialize, Type, Clone, Debug, PartialEq, Eq)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Problem {
    /// Nothing to run. `message` names every path that was tried.
    Missing { message: String },
    /// Present but not authenticated. `command` is what to run to fix it, ready to copy.
    SignedOut { message: String, command: String },
    /// An address, a model or a key is still missing.
    Unconfigured { message: String },
    /// Present, authenticated, and still would not answer.
    Broken { message: String },
}

/// The answer to "can this be used right now, and what is it".
#[derive(Serialize, Type, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Probe {
    pub caps: ProviderCaps,
    /// Where it is: an executable path, or a base URL.
    pub origin: String,
    /// What it calls itself: a version, or a model name.
    pub version: String,
    /// One more line worth showing — how a CLI is signed in, or whether a key is stored.
    pub detail: String,
    pub problem: Option<Problem>,
}
