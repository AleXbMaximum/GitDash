//! What a conversation leaves behind, block by block, and how it reaches an interface while the
//! answer is still being written.

use super::vocabulary::{AgentEvent, ToolVerb};
use serde::{Deserialize, Serialize};
use specta::Type;
use specta_typescript::Number;

/// The most blocks one conversation keeps. The oldest go first.
pub const BLOCK_LIMIT: usize = 400;

pub const EXPIRED: &str = "The earlier conversation had expired, so this started a new one.";
pub const STOPPED: &str = "Stopped.";
const NO_REASON: &str = "The agent stopped without saying why.";

/// One thing in a transcript, as it is kept between runs. Actions, reasoning, answers and
/// outcomes stay apart so that each can be drawn as what it is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Block {
    You {
        text: String,
    },
    Agent {
        text: String,
    },
    Thinking {
        text: String,
    },
    Tool {
        id: String,
        name: String,
        verb: ToolVerb,
        target: String,
        state: ToolState,
    },
    Note {
        text: String,
    },
    Error {
        text: String,
    },
    Foot {
        cost_usd: Option<f64>,
        tokens: Option<u64>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum ToolState {
    Running,
    Done,
    Failed,
}

/// The kinds of block a streamed piece of text is added to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stream {
    Answer,
    Reasoning,
}

/// A conversation's blocks, and which of them changed since an interface was last told.
#[derive(Clone, Debug, Default)]
pub struct Transcript {
    blocks: Vec<Block>,
    /// How many have ever been dropped from the front. A block's place counts from the first
    /// one there ever was, so a place an interface was told about keeps meaning the same block.
    dropped: u64,
    /// The first place changed since an interface was last told.
    changed_from: Option<u64>,
}

impl Transcript {
    pub fn of(blocks: Vec<Block>) -> Self {
        let mut transcript = Self {
            blocks,
            ..Self::default()
        };
        transcript.trim();
        transcript
    }

    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    pub fn clear(&mut self) {
        self.dropped += self.blocks.len() as u64;
        self.blocks.clear();
        self.touch(self.dropped);
    }

    pub fn push(&mut self, block: Block) {
        self.touch(self.end());
        self.blocks.push(block);
        self.trim();
    }

    fn end(&self) -> u64 {
        self.dropped + self.blocks.len() as u64
    }

    fn touch(&mut self, place: u64) {
        self.changed_from = Some(self.changed_from.map_or(place, |from| from.min(place)));
    }

    fn trim(&mut self) {
        let over = self.blocks.len().saturating_sub(BLOCK_LIMIT);
        if over > 0 {
            self.blocks.drain(..over);
            self.dropped += over as u64;
        }
    }

    fn append(&mut self, stream: Stream, delta: String) {
        let last = self.blocks.len().checked_sub(1);
        let text = match (stream, self.blocks.last_mut()) {
            (Stream::Answer, Some(Block::Agent { text })) => Some(text),
            (Stream::Reasoning, Some(Block::Thinking { text })) => Some(text),
            _ => None,
        };
        match (text, last) {
            (Some(text), Some(last)) => {
                text.push_str(&delta);
                self.touch(self.dropped + last as u64);
            }
            _ => self.push(match stream {
                Stream::Answer => Block::Agent { text: delta },
                Stream::Reasoning => Block::Thinking { text: delta },
            }),
        }
    }

    fn finish_tool(&mut self, done: &str, failed: bool) {
        let found = self.blocks.iter_mut().enumerate().rev().find_map(|(at, block)| {
            matches!(block, Block::Tool { id, .. } if id == done).then_some((at, block))
        });
        if let Some((at, Block::Tool { state, .. })) = found {
            *state = if failed {
                ToolState::Failed
            } else {
                ToolState::Done
            };
            self.touch(self.dropped + at as u64);
        }
    }

    /// The newest blocks, to keep between runs.
    pub fn newest(&self, count: usize) -> &[Block] {
        &self.blocks[self.blocks.len().saturating_sub(count)..]
    }
}

/// What a turn has said so far that changes how its later events are read.
#[derive(Clone, Copy, Debug, Default)]
pub struct TurnSoFar {
    /// Any event at all. A resumed conversation that says nothing has expired.
    pub heard: bool,
    /// An answer arrived in pieces, so the whole one at the end is the same words again.
    pub wrote_text: bool,
}

/// Add one event to the transcript. Returns the conversation's handle when this event names one.
pub fn fold(transcript: &mut Transcript, event: AgentEvent, turn: &mut TurnSoFar) -> Option<String> {
    turn.heard = true;
    match event {
        AgentEvent::Started { session, .. } => return Some(session),
        AgentEvent::Text { delta } => {
            turn.wrote_text = true;
            transcript.append(Stream::Answer, delta);
        }
        AgentEvent::Thinking { delta } => transcript.append(Stream::Reasoning, delta),
        AgentEvent::Tool {
            id,
            name,
            verb,
            target,
        } => transcript.push(Block::Tool {
            id,
            name,
            verb,
            target,
            state: ToolState::Running,
        }),
        AgentEvent::ToolDone { id, failed } => transcript.finish_tool(&id, failed),
        AgentEvent::Note { text } => transcript.push(Block::Note { text }),
        AgentEvent::Done {
            failed,
            text,
            cost_usd,
            input_tokens,
            output_tokens,
        } => {
            if failed {
                let text = text.unwrap_or_else(|| NO_REASON.to_string());
                transcript.push(Block::Error { text });
            } else if let Some(text) = text.filter(|text| !text.is_empty() && !turn.wrote_text) {
                transcript.push(Block::Agent { text });
            }
            let tokens = match (input_tokens, output_tokens) {
                (None, None) => None,
                (input, output) => {
                    Some(u64::from(input.unwrap_or(0)) + u64::from(output.unwrap_or(0)))
                }
            };
            transcript.push(Block::Foot { cost_usd, tokens });
        }
    }
    None
}

/// Who said one message of a conversation GitDash keeps itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speaker {
    User,
    Assistant,
}

/// What was said so far, for a provider that remembers nothing. The prompt being sent goes with
/// the turn, so its own copy at the end is left out.
pub fn history(blocks: &[Block]) -> Vec<(Speaker, String)> {
    let mut said: Vec<(Speaker, String)> = blocks
        .iter()
        .filter_map(|block| match block {
            Block::You { text } => Some((Speaker::User, text.clone())),
            Block::Agent { text } => Some((Speaker::Assistant, text.clone())),
            _ => None,
        })
        .collect();
    if said.last().is_some_and(|(speaker, _)| *speaker == Speaker::User) {
        said.pop();
    }
    said
}

/// What an agent is doing in a repository, as the list shows it. An idle conversation shows
/// nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum Activity {
    Running,
    Failed,
}

impl Activity {
    /// Running outranks everything. Otherwise it is whether the last turn ended in an error, read
    /// past the cost lines, which only accompany it; a turn the user stopped is not a failure.
    pub fn of(streaming: bool, blocks: &[Block]) -> Option<Self> {
        if streaming {
            return Some(Self::Running);
        }
        let last = blocks
            .iter()
            .rev()
            .find(|block| !matches!(block, Block::Foot { .. }))?;
        matches!(last, Block::Error { .. }).then_some(Self::Failed)
    }
}

/// One block as an interface draws it, worded.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Shown {
    You {
        text: String,
    },
    Agent {
        text: String,
    },
    Thinking {
        text: String,
    },
    Tool {
        /// What kind of thing happened, in a word. The verb comes from the event, so a tool this
        /// build has never heard the name of still reads as something that happened.
        verb: String,
        name: String,
        target: String,
        state: ToolState,
        state_word: String,
    },
    Note {
        text: String,
    },
    Error {
        text: String,
    },
    Foot {
        text: String,
    },
}

impl Shown {
    pub fn of(block: &Block) -> Self {
        match block {
            Block::You { text } => Self::You { text: text.clone() },
            Block::Agent { text } => Self::Agent { text: text.clone() },
            Block::Thinking { text } => Self::Thinking { text: text.clone() },
            Block::Tool {
                name,
                verb,
                target,
                state,
                ..
            } => Self::Tool {
                verb: verb_word(*verb).to_string(),
                name: name.clone(),
                target: target.clone(),
                state: *state,
                state_word: match state {
                    ToolState::Running => "Running",
                    ToolState::Done => "Done",
                    ToolState::Failed => "Failed",
                }
                .to_string(),
            },
            Block::Note { text } => Self::Note { text: text.clone() },
            Block::Error { text } => Self::Error { text: text.clone() },
            Block::Foot { cost_usd, tokens } => Self::Foot {
                text: foot(*cost_usd, *tokens),
            },
        }
    }

    fn text_mut(&mut self) -> Option<&mut String> {
        match self {
            Self::Agent { text } | Self::Thinking { text } => Some(text),
            _ => None,
        }
    }
}

fn verb_word(verb: ToolVerb) -> &'static str {
    match verb {
        ToolVerb::Read => "Read",
        ToolVerb::Edit => "Edited",
        ToolVerb::Delete => "Deleted",
        ToolVerb::Search => "Searched",
        ToolVerb::Execute => "Ran",
        ToolVerb::Fetch => "Fetched",
        ToolVerb::Think => "Thought",
        ToolVerb::Other => "Used",
    }
}

/// What a turn cost, in whichever unit the provider reports. Both, when both are known: they
/// answer different questions.
fn foot(cost_usd: Option<f64>, tokens: Option<u64>) -> String {
    let mut parts = Vec::new();
    if let Some(cost) = cost_usd {
        parts.push(format!("${cost:.3}"));
    }
    if let Some(tokens) = tokens {
        parts.push(format!("{} tokens", grouped(tokens)));
    }
    if parts.is_empty() {
        "Done".to_string()
    } else {
        format!("Done · {}", parts.join(" · "))
    }
}

fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// How an interface's copy of one transcript changes.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum TranscriptChange {
    /// Everything, in place of what there was.
    Whole { path: String, blocks: Vec<Shown> },
    /// Drop `skip` from the front, keep the next `keep`, add `extend` to the text of the last one
    /// kept, then add `added`. Only what is new crosses, however long the answer grows.
    Grew {
        path: String,
        #[specta(type = Number)]
        skip: u64,
        #[specta(type = Number)]
        keep: u64,
        extend: String,
        added: Vec<Shown>,
    },
}

/// What an interface has of one transcript.
#[derive(Clone, Debug, Default)]
pub struct Told {
    path: String,
    dropped: u64,
    len: u64,
    last: Option<Shown>,
}

/// What to send so that an interface that has `told` has the transcript, and what it then has.
/// Nothing when it has it already. Forgets what changed, so call it once per telling.
pub fn tell(
    told: Option<&Told>,
    path: &str,
    transcript: &mut Transcript,
) -> (Option<TranscriptChange>, Told) {
    let changed_from = transcript.changed_from.take();
    let now = Told {
        path: path.to_string(),
        dropped: transcript.dropped,
        len: transcript.blocks.len() as u64,
        last: transcript.blocks.last().map(Shown::of),
    };
    let Some(told) = told.filter(|told| told.path == path && told.dropped <= transcript.dropped)
    else {
        let blocks = transcript.blocks.iter().map(Shown::of).collect();
        let path = path.to_string();
        return (Some(TranscriptChange::Whole { path, blocks }), now);
    };
    let told_end = told.dropped + told.len;
    let skip = (transcript.dropped - told.dropped).min(told.len);
    let from = changed_from
        .map_or(told_end, |from| from.min(told_end))
        .max(transcript.dropped);
    let mut keep = from - transcript.dropped;
    let mut extend = String::new();
    if from + 1 == told_end && keep < now.len {
        let fresh = Shown::of(&transcript.blocks[keep as usize]);
        if let Some(grown) = grown_by(told.last.as_ref(), &fresh) {
            extend = grown;
            keep += 1;
        }
    }
    let added: Vec<Shown> = transcript.blocks[keep as usize..]
        .iter()
        .map(Shown::of)
        .collect();
    let unchanged = skip == 0 && keep == told.len && extend.is_empty() && added.is_empty();
    let change = (!unchanged).then(|| TranscriptChange::Grew {
        path: path.to_string(),
        skip,
        keep,
        extend,
        added,
    });
    (change, now)
}

/// The text added to a streamed block, when that is all that happened to it.
fn grown_by(before: Option<&Shown>, after: &Shown) -> Option<String> {
    let mut before = before?.clone();
    let mut after = after.clone();
    let (old, new) = (before.text_mut()?, after.text_mut()?);
    let added = new.strip_prefix(old.as_str())?.to_string();
    *old = new.clone();
    (before == after && !added.is_empty()).then_some(added)
}
