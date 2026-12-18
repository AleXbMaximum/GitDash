//! Taking secrets out of what the engine says before anything can keep or show it.
//!
//! Two kinds of secret pass through: one-time values given to the engine as arguments (clone and
//! remote addresses, discard confirmations, recovery ids) and credentials inside any address that
//! turns up in its output. The engine itself always receives the real values.

use serde_json::Value;
use url::Url;

/// Arguments whose value is secret, and what the log shows in its place.
const SECRET_ARGUMENTS: [(&str, &str); 5] = [
    ("--clone", "<redacted-clone-url>"),
    ("--remote-url", "<redacted-remote-url>"),
    ("--confirm-discard", "<redacted-confirmation-token>"),
    ("--undo-discard", "<redacted-recovery-id>"),
    ("--drop-discard-recovery", "<redacted-recovery-id>"),
];
const SECRET_KEYS: [&str; 5] = [
    "token",
    "confirmationToken",
    "confirmation_token",
    "recoveryId",
    "recovery_id",
];
const ADDRESS_KEYS: [&str; 10] = [
    "cloneUrl",
    "clone_url",
    "httpsUrl",
    "https_url",
    "remoteUrl",
    "remote_url",
    "sshUrl",
    "ssh_url",
    "webUrl",
    "web_url",
];

/// The secrets of one engine call, found once from its arguments.
#[derive(Clone, Default)]
pub(crate) struct Redactor {
    /// Longest first, so a value inside another does not leave the rest of the longer one behind.
    secrets: Vec<String>,
}

impl Redactor {
    pub(crate) fn for_arguments(arguments: &[String]) -> Self {
        let mut secrets = Vec::new();
        for pair in arguments.windows(2) {
            if replacement(&pair[0]).is_none() || pair[1].is_empty() {
                continue;
            }
            secrets.push(pair[1].clone());
            secrets.extend(paths_of_file_url(&pair[1]));
        }
        secrets.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
        secrets.dedup();
        Self { secrets }
    }

    /// Text that may be prose, JSON, or JSON lines.
    pub(crate) fn text(&self, text: &str) -> String {
        let mut clean = structured(text);
        for secret in &self.secrets {
            clean = clean.replace(secret.as_str(), "<redacted>");
        }
        replace_addresses(&clean)
    }
}

/// The argument list as the log may show it.
pub(crate) fn arguments(arguments: &[String]) -> Vec<String> {
    let mut clean = Vec::with_capacity(arguments.len());
    let mut rest = arguments.iter();
    while let Some(argument) = rest.next() {
        clean.push(argument.clone());
        if let Some(shown) = replacement(argument) {
            if rest.next().is_some() {
                clean.push(shown.to_string());
            }
        }
    }
    clean
}

fn replacement(argument: &str) -> Option<&'static str> {
    SECRET_ARGUMENTS
        .iter()
        .find(|(name, _)| *name == argument)
        .map(|(_, shown)| *shown)
}

/// Git reports a `file:` remote by its plain path, so that spelling is as secret as the address.
pub(crate) fn paths_of_file_url(value: &str) -> Vec<String> {
    let Ok(url) = Url::parse(value) else {
        return Vec::new();
    };
    if url.scheme() != "file" {
        return Vec::new();
    }
    let mut paths = Vec::new();
    for path in [url.path().to_string(), percent_decoded(url.path())] {
        if path.len() > 1 {
            // Git on Windows says C:/code where the address has /C:/code.
            let bytes = path.as_bytes();
            if bytes.len() > 3 && bytes[1].is_ascii_alphabetic() && &bytes[2..4] == b":/" {
                paths.push(path[1..].to_string());
            }
            paths.push(path);
        }
    }
    paths
}

fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let escape = (bytes[at] == b'%')
            .then(|| text.get(at + 1..at + 3))
            .flatten()
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        match escape {
            Some(byte) => {
                decoded.push(byte);
                at += 3;
            }
            None => {
                decoded.push(bytes[at]);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

/// An address that could carry a credential is hidden whole. Anything else keeps its exact
/// spelling, including the `git@host:owner/repo.git` form, which has nowhere to put one.
fn address(text: &str) -> String {
    match Url::parse(text) {
        Ok(url)
            if !url.username().is_empty()
                || url.password().is_some_and(|password| !password.is_empty())
                || url.query().is_some_and(|query| !query.is_empty())
                || url.fragment().is_some_and(|fragment| !fragment.is_empty()) =>
        {
            "<redacted-url>".to_string()
        }
        _ => text.to_string(),
    }
}

fn json(value: &mut Value, key: &str) {
    if SECRET_KEYS.contains(&key) {
        *value = Value::String("<redacted-token>".to_string());
        return;
    }
    match value {
        Value::String(text) if ADDRESS_KEYS.contains(&key) => *text = address(text),
        Value::Array(items) => items.iter_mut().for_each(|item| json(item, "")),
        Value::Object(fields) => fields.iter_mut().for_each(|(key, field)| json(field, key)),
        _ => {}
    }
}

fn structured(text: &str) -> String {
    if text.trim().is_empty() {
        return text.to_string();
    }
    if let Some(clean) = one_json(text) {
        return clean;
    }
    let lines: Vec<Option<String>> = text.split('\n').map(one_json).collect();
    if lines.iter().all(Option::is_none) {
        return text.to_string();
    }
    text.split('\n')
        .zip(lines)
        .map(|(line, clean)| clean.unwrap_or_else(|| line.to_string()))
        .collect::<Vec<_>>()
        .join("\n")
}

fn one_json(text: &str) -> Option<String> {
    let mut value: Value = serde_json::from_str(text).ok()?;
    json(&mut value, "");
    Some(value.to_string())
}

/// Every `scheme://…` in the text, up to whitespace, a quote or an angle bracket.
fn replace_addresses(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(separator) = rest.find("://") {
        let scheme = scheme_start(&rest[..separator]);
        let Some(scheme) = scheme else {
            clean.push_str(&rest[..separator + 3]);
            rest = &rest[separator + 3..];
            continue;
        };
        let end = rest[separator..]
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>'))
            .map_or(rest.len(), |length| separator + length);
        if end == separator + 3 {
            clean.push_str(&rest[..end]);
        } else {
            clean.push_str(&rest[..scheme]);
            clean.push_str(&address(&rest[scheme..end]));
        }
        rest = &rest[end..];
    }
    clean.push_str(rest);
    clean
}

/// Where the scheme that ends at the end of `before` starts. A scheme begins with a letter.
fn scheme_start(before: &str) -> Option<usize> {
    let run = before
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
        .last()
        .map(|(at, _)| at)?;
    before[run..]
        .find(|c: char| c.is_ascii_alphabetic())
        .map(|letter| run + letter)
}
