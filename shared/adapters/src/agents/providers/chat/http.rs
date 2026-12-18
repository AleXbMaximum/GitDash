//! Talking to an HTTP endpoint, and reading a server-sent event stream out of it.
//!
//! **Why this is here and not in the WebView.** Three reasons, each sufficient alone: the app's
//! content security policy allows `connect-src` to the host and nothing else, so a `fetch` to
//! any model endpoint is refused before it leaves; local servers such as Ollama and LM Studio
//! reject the `tauri://localhost` origin by default even where the policy would allow it; and a
//! key that reaches the WebView is a key in a JavaScript context, which is exactly where it
//! must never be. Doing it here means a key goes from a file to a header without ever being a
//! value the interface can hold.
//!
//! The parser is deliberately lenient, because every provider bends the format somewhere:
//! Anthropic names its events, OpenAI does not and terminates with a `[DONE]` sentinel that is
//! not JSON, OpenRouter injects comment lines as keep-alives, Gemini's compatibility endpoint
//! repeats usage in every chunk, and more than one of them will deliver an error inside a
//! stream that opened with 200.

use gitdash_client::ports::agent_provider::Turn;
use std::io::{BufRead, BufReader};
use std::time::Duration;

/// How long to spend reaching the server: name lookup, connection and handshake. Waiting for
/// what it then says is the deadline below.
const CONNECT: Duration = Duration::from_secs(30);

/// How often to prod a connection that has gone quiet.
///
/// A peer that has vanished is discovered by the operating system rather than by waiting a
/// deadline out, which is what lets the deadline below be generous enough to be honest.
const KEEPALIVE: Duration = Duration::from_secs(30);

/// The longest one answer may take.
///
/// Set where it cannot plausibly cut off real work — the thinking that precedes a reply is
/// measured in seconds, not a quarter of an hour — because its job is not to hurry anyone
/// along. It is the backstop under the case keepalive cannot see: a connection that is alive
/// and has simply stopped speaking. Without it that turn holds this repository's claim for as
/// long as the app runs, so the next message in the same repository is refused by a turn nobody
/// can point at.
const STALLED: Duration = Duration::from_secs(15 * 60);

/// One event off the wire: the name the server gave it, if any, and its data.
pub struct Event {
    pub name: String,
    pub data: String,
}

/// Lines in, events out.
///
/// Split from the reading so the folding rules can be pinned by tests — the same reason the
/// engine's brace-balancing scanner is its own type. Every provider bends this format somewhere,
/// and the bends are what the tests are about.
#[derive(Default)]
struct Feed {
    name: String,
    data: String,
}

impl Feed {
    /// Take one line, and return an event if that line closed one.
    fn push(&mut self, line: &str) -> Option<Event> {
        // A blank line closes an event. One with no data is a keep-alive in disguise and is
        // worth nothing to anyone above.
        if line.is_empty() {
            return self.take();
        }
        // A line starting with a colon is a comment. OpenRouter sends them as keep-alives.
        if line.starts_with(':') {
            return None;
        }
        // The first colon separates the field from its value, so a JSON payload full of them
        // survives intact. A line with none at all names a field with an empty value, which
        // carries nothing either way.
        let (field, value) = line.split_once(':')?;
        let value = value.strip_prefix(' ').unwrap_or(value);
        match field {
            "event" => self.name = value.to_owned(),
            "data" => {
                // Several data lines in one event are joined with newlines, which is what the
                // format says and what a provider streaming a multi-line payload relies on.
                if !self.data.is_empty() {
                    self.data.push('\n');
                }
                self.data.push_str(value);
            }
            _ => {}
        }
        None
    }

    /// Whatever is still buffered. Not every server ends its last event with a blank line.
    fn take(&mut self) -> Option<Event> {
        if self.data.is_empty() {
            self.name.clear();
            return None;
        }
        Some(Event {
            name: std::mem::take(&mut self.name),
            data: std::mem::take(&mut self.data),
        })
    }
}

fn client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .connect_timeout(CONNECT)
        .timeout(STALLED)
        .tcp_keepalive(KEEPALIVE)
        .build()
        .map_err(|e| format!("Couldn't build an HTTP client: {e}"))
}

/// POST a JSON body and hand back every server-sent event until the stream ends.
///
/// A non-2xx response is an error carrying the body verbatim — providers put the actionable
/// sentence there ("invalid x-api-key", "model not found"), and paraphrasing it would throw
/// away the only part worth reading.
pub fn post_sse(
    url: &str,
    headers: &[(String, String)],
    body: &str,
    turn: &Turn,
    on_event: &mut dyn FnMut(&Event, &Turn),
) -> Result<(), String> {
    let mut request = client()?
        .post(url)
        .header("content-type", "application/json")
        .header("accept", "text/event-stream")
        .body(body.to_owned());
    for (name, value) in headers {
        request = request.header(name.as_str(), value.as_str());
    }

    let response = request.send().map_err(|e| unreachable(url, &e))?;
    let status = response.status();
    if !status.is_success() {
        return Err(said(url, status, &response.text().unwrap_or_default()));
    }

    // `lines()` strips the newline and a carriage return before it, so a server using CRLF —
    // which this format permits — needs nothing special here.
    let mut feed = Feed::default();
    for line in BufReader::new(response).lines() {
        if turn.stopped() {
            return Ok(());
        }
        let line = line.map_err(|e| format!("The stream ended badly: {e}"))?;
        if let Some(event) = feed.push(&line) {
            on_event(&event, turn);
        }
    }
    if let Some(event) = feed.take() {
        on_event(&event, turn);
    }
    Ok(())
}

/// GET a JSON document. Used to ask an endpoint which models it has, which doubles as the
/// connection test — a list that comes back proves the address, the key and the network at
/// once, which is more than saving a key can claim.
pub fn get_json(url: &str, headers: &[(String, String)]) -> Result<serde_json::Value, String> {
    let mut request = client()?.get(url).header("accept", "application/json");
    for (name, value) in headers {
        request = request.header(name.as_str(), value.as_str());
    }

    let response = request.send().map_err(|e| unreachable(url, &e))?;
    let status = response.status();
    let body = response.text().unwrap_or_default();
    if !status.is_success() {
        return Err(said(url, status, &body));
    }
    serde_json::from_str(&body).map_err(|e| format!("{url} did not answer with JSON: {e}"))
}

/// What a refusal said, kept whole. The provider's own sentence is the actionable part.
fn said(url: &str, status: reqwest::StatusCode, body: &str) -> String {
    let body = body.trim();
    if body.is_empty() {
        format!("{url} answered {status}.")
    } else {
        format!("{status}: {body}")
    }
}

/// Why a request never got an answer, said in terms of the thing the user configured.
///
/// reqwest's own message names its internals; a base URL that was typed wrong deserves to be
/// told apart from a server that is not running.
fn unreachable(url: &str, e: &reqwest::Error) -> String {
    if e.is_timeout() {
        return format!("{url} did not answer in time.");
    }
    if e.is_connect() {
        return format!("Couldn't reach {url}. Check the address, and that the server is running.");
    }
    format!("Couldn't reach {url}: {e}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every line of a stream, in order, folded into the events it produced.
    fn feed(lines: &[&str]) -> Vec<(String, String)> {
        let mut feed = Feed::default();
        let mut out: Vec<(String, String)> = Vec::new();
        for line in lines {
            if let Some(e) = feed.push(line) {
                out.push((e.name, e.data));
            }
        }
        if let Some(e) = feed.take() {
            out.push((e.name, e.data));
        }
        out
    }

    #[test]
    fn a_named_event_keeps_its_name() {
        let out = feed(&["event: message_stop", "data: {}", ""]);
        assert_eq!(out, vec![("message_stop".to_owned(), "{}".to_owned())]);
    }

    #[test]
    fn an_unnamed_event_is_still_an_event() {
        let out = feed(&[r#"data: {"a":1}"#, ""]);
        assert_eq!(out, vec![(String::new(), r#"{"a":1}"#.to_owned())]);
    }

    #[test]
    fn a_payload_full_of_colons_survives_intact() {
        let out = feed(&[r#"data: {"url":"https://x/y","t":"a: b"}"#, ""]);
        assert_eq!(
            out[0].1, r#"{"url":"https://x/y","t":"a: b"}"#,
            "only the first colon separates the field from its value; splitting on every one \
             would cut a JSON body in half"
        );
    }

    #[test]
    fn several_data_lines_in_one_event_are_joined_with_newlines() {
        let out = feed(&["data: one", "data: two", ""]);
        assert_eq!(out, vec![(String::new(), "one\ntwo".to_owned())]);
    }

    #[test]
    fn a_comment_line_is_not_an_event() {
        let out = feed(&[": OPENROUTER PROCESSING", "", "data: real", ""]);
        assert_eq!(
            out,
            vec![(String::new(), "real".to_owned())],
            "OpenRouter sends these as keep-alives, and a keep-alive drawn as a reply is a \
             transcript full of blanks"
        );
    }

    #[test]
    fn a_blank_line_with_nothing_before_it_closes_nothing() {
        assert!(feed(&["", "", ""]).is_empty());
    }

    #[test]
    fn a_last_event_with_no_blank_line_after_it_is_still_delivered() {
        let out = feed(&["data: [DONE]"]);
        assert_eq!(
            out,
            vec![(String::new(), "[DONE]".to_owned())],
            "not every server closes its final event, and dropping it loses the one that says \
             the answer is finished"
        );
    }

    #[test]
    fn a_name_left_over_from_a_keep_alive_does_not_attach_to_the_next_event() {
        let out = feed(&["event: ping", "", "data: after", ""]);
        assert_eq!(
            out,
            vec![(String::new(), "after".to_owned())],
            "a named event with no data is discarded, and its name has to go with it or the \
             next payload is decoded as something it is not"
        );
    }

    #[test]
    fn a_field_this_parser_has_no_use_for_is_ignored() {
        let out = feed(&["id: 42", "retry: 1000", "data: x", ""]);
        assert_eq!(out, vec![(String::new(), "x".to_owned())]);
    }

    #[test]
    fn a_line_with_no_colon_at_all_is_skipped_rather_than_panicking() {
        let out = feed(&["garbage", "data: x", ""]);
        assert_eq!(out, vec![(String::new(), "x".to_owned())]);
    }
}
