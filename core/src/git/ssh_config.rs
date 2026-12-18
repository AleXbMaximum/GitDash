//! The slice of OpenSSH client configuration that decides where an ssh remote really goes.
//!
//! Git hands ssh the host token of an ssh-shaped remote, and ssh consults
//! `~/.ssh/config` before connecting: a `Host` alias with a `HostName` directive is how
//! one machine talks to two accounts on the same forge with two keys. The engine groups
//! and labels repositories by host, so without this knowledge an alias looks like a
//! separate forge and one account splits into two groups. This module answers exactly
//! one question — what host does ssh actually reach — and nothing else: keys, users and
//! ports stay ssh's business.
//!
//! Supported: `Host` pattern lists with `*`/`?` wildcards and `!` negation,
//! first-obtained-value semantics for `HostName`, `%h`/`%%` tokens, quoted arguments,
//! `=` separators, and `Include` with a glob in the final component, at bounded depth.
//! Deliberately not evaluated: `Match` paragraphs (their bodies are skipped, because
//! evaluating their criteria means reimplementing half of ssh), hostname
//! canonicalisation, and the system-wide files — none of which is how per-account
//! aliases are written in practice.
//!
//! Failure never travels: an unreadable or malformed file resolves nothing and the
//! remote is shown exactly as spelled. `GITDASH_SSH_CONFIG` overrides the file read —
//! a path, or empty to read none — which is what keeps tests off the real one.
//!
//! Dependency direction: standard library only.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Resolve one host alias through the user's client configuration, read once per
/// process. `None` means the configuration has nothing to say about this host.
pub fn resolve(host: &str) -> Option<String> {
    static PARAGRAPHS: OnceLock<Vec<Paragraph>> = OnceLock::new();
    let paragraphs = PARAGRAPHS.get_or_init(|| match config_path() {
        Some(path) => load(&path),
        None => Vec::new(),
    });
    resolve_with(host, paragraphs)
}

/// One `Host` paragraph, reduced to what resolution needs.
struct Paragraph {
    /// Lowercased patterns; a leading `!` marks negation.
    patterns: Vec<String>,
    host_name: Option<String>,
}

/// Where directives currently land while parsing.
enum Cursor {
    /// Before any `Host` — options here are unconditional, as if under `Host *`.
    TopLevel,
    /// Inside a `Match` paragraph, whose criteria this module does not evaluate.
    Dead,
    Inside(usize),
}

/// First matching paragraph that carries a `HostName` wins — the same
/// first-obtained-value rule ssh itself applies, which is why a matching paragraph
/// without one falls through rather than concluding the search. Matching is
/// case-insensitive because ssh lowercases the requested host before comparing.
fn resolve_with(host: &str, paragraphs: &[Paragraph]) -> Option<String> {
    let lowered = host.to_ascii_lowercase();
    for paragraph in paragraphs {
        if !admits(&paragraph.patterns, &lowered) {
            continue;
        }
        if let Some(name) = &paragraph.host_name {
            return Some(substitute(name, host));
        }
    }
    None
}

/// OpenSSH list semantics: one negated match vetoes the paragraph outright, no matter
/// what else on the line matches; otherwise any positive pattern admits it.
fn admits(patterns: &[String], host: &str) -> bool {
    let mut admitted = false;
    for pattern in patterns {
        if let Some(negated) = pattern.strip_prefix('!') {
            if glob_match(negated, host) {
                return false;
            }
        } else if glob_match(pattern, host) {
            admitted = true;
        }
    }
    admitted
}

/// `*` and `?` in the OpenSSH pattern dialect, with classic star backtracking.
fn glob_match(pattern: &str, text: &str) -> bool {
    let (p, t) = (pattern.as_bytes(), text.as_bytes());
    let (mut pi, mut ti) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while ti < t.len() {
        if pi < p.len() && (p[pi] == b'?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == b'*' {
            star = Some((pi, ti));
            pi += 1;
        } else if let Some((sp, st)) = star {
            pi = sp + 1;
            ti = st + 1;
            star = Some((sp, st + 1));
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == b'*' {
        pi += 1;
    }
    pi == p.len()
}

/// `%h` is the host as the remote spelled it and `%%` a literal percent — the two
/// tokens `HostName` documents. An unknown token passes through untouched, which shows
/// the mistake instead of hiding it.
fn substitute(value: &str, host: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('h') => out.push_str(host),
            Some('%') => out.push('%'),
            Some(other) => {
                out.push('%');
                out.push(other);
            }
            None => out.push('%'),
        }
    }
    out
}

/// Test-only replacement for the configuration path, so a probe-level test can supply a
/// fixture without mutating the process environment — `setenv` beside threads that read
/// it (`temp_dir()` does) is undefined behaviour on POSIX. Set it before the first
/// `resolve` call anywhere in the process: the paragraphs cache on first touch.
#[cfg(test)]
pub(crate) static TEST_CONFIG_PATH: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

fn config_path() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(path) = TEST_CONFIG_PATH.lock().unwrap().clone() {
        return Some(path);
    }
    if let Some(over) = std::env::var_os("GITDASH_SSH_CONFIG") {
        if over.is_empty() {
            return None;
        }
        return Some(PathBuf::from(over));
    }
    home_dir().map(|home| home.join(".ssh").join("config"))
}

fn home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    let var = "USERPROFILE";
    #[cfg(not(windows))]
    let var = "HOME";
    std::env::var_os(var).map(PathBuf::from)
}

/// Include cannot recurse forever; ssh itself caps the depth rather than detecting
/// cycles, and so does this.
const MAX_INCLUDE_DEPTH: usize = 16;

fn load(path: &Path) -> Vec<Paragraph> {
    let mut paragraphs = Vec::new();
    let mut cursor = Cursor::TopLevel;
    read_file_into(path, &mut paragraphs, &mut cursor, 0);
    paragraphs
}

fn read_file_into(path: &Path, paragraphs: &mut Vec<Paragraph>, cursor: &mut Cursor, depth: usize) {
    if depth > MAX_INCLUDE_DEPTH {
        return;
    }
    let Ok(text) = std::fs::read_to_string(path) else {
        return;
    };
    parse_text(&text, paragraphs, cursor, depth);
}

/// The cursor threads through `Include` on purpose: an included file's directives keep
/// the including paragraph's context, and an included `Host` line moves the context for
/// the lines that follow the `Include` — the inlining semantics ssh applies.
fn parse_text(text: &str, paragraphs: &mut Vec<Paragraph>, cursor: &mut Cursor, depth: usize) {
    for line in text.lines() {
        let line = line.trim();
        // Comments are whole lines only; a `#` after arguments is data to ssh, so it is
        // data here.
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((keyword, args)) = split_directive(line) else {
            continue;
        };
        match keyword.as_str() {
            "host" => {
                // A bare `Host` with no patterns still moves the cursor: its paragraph
                // matches nothing, which quarantines the directives under it.
                let patterns = args.iter().map(|p| p.to_ascii_lowercase()).collect();
                paragraphs.push(Paragraph {
                    patterns,
                    host_name: None,
                });
                *cursor = Cursor::Inside(paragraphs.len() - 1);
            }
            "match" => *cursor = Cursor::Dead,
            "include" => {
                for arg in &args {
                    for file in include_files(arg) {
                        read_file_into(&file, paragraphs, cursor, depth + 1);
                    }
                }
            }
            "hostname" => {
                let Some(value) = args.into_iter().next() else {
                    continue;
                };
                match *cursor {
                    Cursor::Dead => {}
                    // Keeping file position matters: first-obtained-value means an
                    // unconditional HostName above the paragraphs beats all of them.
                    Cursor::TopLevel => paragraphs.push(Paragraph {
                        patterns: vec!["*".to_string()],
                        host_name: Some(value),
                    }),
                    Cursor::Inside(index) => {
                        let paragraph = &mut paragraphs[index];
                        if paragraph.host_name.is_none() {
                            paragraph.host_name = Some(value);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// Split `Keyword value…`, `Keyword=value` or `Keyword = value`; the keyword comes back
/// lowercased because ssh reads keywords case-insensitively.
fn split_directive(line: &str) -> Option<(String, Vec<String>)> {
    let end = line
        .find(|c: char| c.is_whitespace() || c == '=')
        .unwrap_or(line.len());
    let keyword = line[..end].to_ascii_lowercase();
    if keyword.is_empty() {
        return None;
    }
    let mut tail = line[end..].trim_start();
    if let Some(stripped) = tail.strip_prefix('=') {
        tail = stripped.trim_start();
    }
    Some((keyword, tokens(tail)))
}

/// Whitespace-separated arguments, where double quotes protect embedded spaces. ssh has
/// no backslash escapes in its configuration, so neither does this.
fn tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for c in text.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !current.is_empty() {
                    out.push(std::mem::take(&mut current));
                }
            }
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// Expand one `Include` argument to concrete files. `~/` and relative paths anchor
/// where ssh anchors them for a user configuration — the home and `~/.ssh`
/// respectively — and a glob is honoured in the final component only, sorted so the
/// first-obtained-value rule stays deterministic.
fn include_files(arg: &str) -> Vec<PathBuf> {
    let expanded = if let Some(rest) = arg.strip_prefix("~/") {
        match home_dir() {
            Some(home) => home.join(rest),
            None => return Vec::new(),
        }
    } else {
        let path = PathBuf::from(arg);
        if path.is_absolute() {
            path
        } else {
            match home_dir() {
                Some(home) => home.join(".ssh").join(arg),
                None => return Vec::new(),
            }
        }
    };
    let name = expanded
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    if !name.contains('*') && !name.contains('?') {
        return vec![expanded];
    }
    let Some(dir) = expanded.parent() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let pattern = name.to_ascii_lowercase();
    let mut found: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .map_or(false, |n| glob_match(&pattern, &n.to_ascii_lowercase()))
        })
        .map(|entry| entry.path())
        .collect();
    found.sort();
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(text: &str) -> Vec<Paragraph> {
        let mut paragraphs = Vec::new();
        let mut cursor = Cursor::TopLevel;
        parse_text(text, &mut paragraphs, &mut cursor, 0);
        paragraphs
    }

    fn resolved(text: &str, host: &str) -> Option<String> {
        resolve_with(host, &parsed(text))
    }

    /// Scratch directory for Include tests; config files carry no read-only bits, so a
    /// plain recursive remove suffices on drop.
    struct Dir(PathBuf);

    impl Dir {
        fn new(tag: &str) -> Dir {
            let path = std::env::temp_dir()
                .join(format!("gitdash-sshconfig-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Dir(path)
        }

        fn write(&self, name: &str, text: &str) -> PathBuf {
            let file = self.0.join(name);
            std::fs::write(&file, text).unwrap();
            file
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_plain_alias_paragraph_resolves_through_every_spelling() {
        // Keyword case, `=` separators, quotes, indentation, comments and CRLF all in
        // one file — the shapes real configs and real editors produce.
        let text = "# personal forge accounts\r\n\
                    HOST github-secondary\r\n\
                    \tHostName = \"github.com\"\r\n\
                    host=other\r\n\
                    \thostname example.org\r\n";
        assert_eq!(
            resolved(text, "github-secondary").as_deref(),
            Some("github.com")
        );
        assert_eq!(resolved(text, "other").as_deref(), Some("example.org"));
        assert_eq!(resolved(text, "unlisted"), None);
    }

    #[test]
    fn host_matching_is_case_insensitive_both_ways() {
        let text = "Host GitHub-Secondary\n  HostName github.com\n";
        assert_eq!(
            resolved(text, "github-secondary").as_deref(),
            Some("github.com")
        );
        assert_eq!(
            resolved("Host gh2\n HostName github.com\n", "GH2").as_deref(),
            Some("github.com")
        );
    }

    #[test]
    fn first_obtained_hostname_wins_and_a_gap_falls_through() {
        let dueling = "Host gh\n HostName first.example\nHost gh\n HostName second.example\n";
        assert_eq!(resolved(dueling, "gh").as_deref(), Some("first.example"));

        // A matching paragraph without HostName does not conclude the search — ssh keeps
        // reading for the option's first value, and so must this.
        let gapped = "Host gh\n User git\nHost gh\n HostName real.example\n";
        assert_eq!(resolved(gapped, "gh").as_deref(), Some("real.example"));
    }

    #[test]
    fn wildcards_and_negation_follow_the_list_semantics() {
        let text = "Host *.corp !bad.corp\n HostName inside.example\n";
        assert_eq!(resolved(text, "a.corp").as_deref(), Some("inside.example"));
        assert_eq!(resolved(text, "bad.corp"), None, "a negated match vetoes");
        assert_eq!(resolved(text, "corp"), None, "the dot is required");

        let single = "Host gh?\n HostName x.example\n";
        assert_eq!(resolved(single, "gh2").as_deref(), Some("x.example"));
        assert_eq!(resolved(single, "gh22"), None);
    }

    #[test]
    fn a_top_level_hostname_is_unconditional_and_keeps_its_position() {
        let text = "HostName everywhere.example\nHost gh\n HostName specific.example\n";
        assert_eq!(
            resolved(text, "gh").as_deref(),
            Some("everywhere.example"),
            "first obtained value: the unconditional line sits above the paragraph"
        );
    }

    #[test]
    fn match_paragraphs_contribute_nothing() {
        let text =
            "Match host *.corp\n HostName hijacked.example\nHost gh\n HostName real.example\n";
        assert_eq!(resolved(text, "gh").as_deref(), Some("real.example"));
        assert_eq!(resolved(text, "a.corp"), None);
    }

    #[test]
    fn percent_h_names_the_alias_as_the_remote_spelled_it() {
        let text = "Host gh-*\n HostName %h.example.com\n";
        assert_eq!(
            resolved(text, "gh-Two").as_deref(),
            Some("gh-Two.example.com"),
            "%h keeps the remote's own casing even though matching lowercases"
        );
        assert_eq!(
            resolved("Host p\n HostName 100%%.example\n", "p").as_deref(),
            Some("100%.example")
        );
    }

    #[test]
    fn include_expands_a_final_component_glob_in_sorted_order() {
        let dir = Dir::new("include-glob");
        dir.write("a.conf", "Host gh\n HostName from-a.example\n");
        dir.write("b.conf", "Host gh\n HostName from-b.example\n");
        dir.write("notes.txt", "Host gh\n HostName from-notes.example\n");
        let main = dir.write(
            "config",
            &format!("Include {}\n", dir.0.join("*.conf").display()),
        );
        assert_eq!(
            resolve_with("gh", &load(&main)).as_deref(),
            Some("from-a.example"),
            "a.conf sorts first and first-obtained-value keeps it"
        );
    }

    #[test]
    fn an_included_file_continues_the_including_paragraph() {
        let dir = Dir::new("include-context");
        let body = dir.write("body.conf", "HostName carried.example\n");
        let main = dir.write("config", &format!("Host gh\nInclude {}\n", body.display()));
        assert_eq!(
            resolve_with("gh", &load(&main)).as_deref(),
            Some("carried.example")
        );
    }

    #[test]
    fn a_self_include_terminates_at_the_depth_cap() {
        let dir = Dir::new("include-cycle");
        let file = dir.0.join("config");
        std::fs::write(
            &file,
            format!(
                "Include {}\nHost gh\n HostName still.example\n",
                file.display()
            ),
        )
        .unwrap();
        assert_eq!(
            resolve_with("gh", &load(&file)).as_deref(),
            Some("still.example")
        );
    }

    #[test]
    fn an_unreadable_file_resolves_nothing() {
        let ghost = std::env::temp_dir().join("gitdash-sshconfig-no-such-file");
        assert!(load(&ghost).is_empty());
    }
}
