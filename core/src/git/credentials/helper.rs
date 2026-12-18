//! The Git credential-helper protocol, which is how a stored credential actually reaches a
//! fetch.
//!
//! Git invokes a helper as `<command> <operation>`, writes `key=value` lines to its stdin
//! terminated by a blank line or EOF, and reads the same grammar back. `get` is the only
//! operation expected to answer; `store` and `erase` are notifications.
//!
//! Being a helper rather than an injected header keeps the secret off the command line: the
//! value crosses on a pipe, and `command.rs` passes the helper's *command* through
//! `GIT_CONFIG_KEY_n` rather than `argv`.
//!
//! Git's `erase` is not acted on. Git sends it after any refused request, and a network or
//! server hiccup produces the same call as a revoked token, so deleting on it threw away tokens
//! that still worked. Only `forget`, which signing out sends, removes a credential.
//!
//! Git's `store` is not acted on either. Git sends it after every authenticated request with
//! the credential that request used, which is the credential `get` read when the request began.
//! A background check that read the old token before the user signed in again, and finished
//! after, would send that old token back over the new one; a request `get` answered from the
//! host-wide entry would copy that token into the account's own. A save the user asked for
//! arrives as `save`, a verb Git never sends, so the two can no longer be confused.

use super::store::{self, Credential};
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::Path;

/// What Git asked about, reduced to the fields this helper acts on.
struct Request {
    protocol: String,
    host: String,
    path: String,
    username: String,
    password: String,
}

impl Request {
    /// The account-scoped key for this request, or the host-wide key when Git supplied no
    /// path. `get` widens to the host on a miss; `save` and `forget` do not, so that signing
    /// into one account never overwrites another's entry.
    fn scope(&self) -> String {
        store::scope(
            &self.protocol,
            &self.host,
            store::owner_of(&self.path).filter(|_| !self.path.is_empty()),
        )
    }
}

/// Run one helper operation end to end. `operation` is the bare verb Git appended, or `save`
/// and `forget`, which only signing in and out send.
pub fn run(
    store: &Path,
    operation: &str,
    input: impl BufRead,
    output: impl Write,
) -> Result<(), String> {
    let request = read_request(input)?;
    match operation {
        "get" => get(store, &request, output),
        "save" => save(store, &request),
        "forget" => forget(store, &request),
        // `store` and `erase` land here with every verb Git adds over time: ignored rather than
        // failed, so an unknown verb never becomes a failed fetch.
        _ => Ok(()),
    }
}

/// What Git reported as refused, for the run log: the account scope and the repository path.
/// Never the secret.
pub fn refusal(input: impl BufRead) -> Result<String, String> {
    let request = read_request(input)?;
    Ok(format!("{} ({})", request.scope(), request.path))
}

fn get(store: &Path, request: &Request, mut output: impl Write) -> Result<(), String> {
    let scope = request.scope();
    let Some(credential) = store::get(store, &scope)? else {
        // Say so on stderr, where Git passes it through to the receipt the user reads. With
        // the OS helper chain deliberately switched off, Git's own message would be
        // "could not read Username", which names neither the account nor the way out.
        eprintln!(
            "GitDash has no saved credential for {scope}. Sign in to this account in GitDash to \
             store one."
        );
        // No output and a success exit: Git treats that as "this helper has nothing" rather
        // than as a broken helper, which keeps the failure a clean authentication failure.
        return Ok(());
    };

    // Git may already have a username in hand — from the URL, or from an earlier helper. If it
    // names a different account than the one stored here, answering with ours would hand back
    // a credential for somebody else.
    if !request.username.is_empty() && !request.username.eq_ignore_ascii_case(&credential.username)
    {
        eprintln!(
            "GitDash has a credential for {scope} under a different account than the one this \
             remote requested ({}).",
            request.username
        );
        return Ok(());
    }

    let mut answer = String::new();
    answer.push_str(&format!("username={}\n", credential.username));
    answer.push_str(&format!("password={}\n", credential.password));
    output
        .write_all(answer.as_bytes())
        .map_err(|error| format!("couldn't answer git: {error}"))
}

/// Save the credential given, replacing the account's entry. Sent by signing in, never by Git.
fn save(store: &Path, request: &Request) -> Result<(), String> {
    if request.username.is_empty() {
        return Err("a credential needs a username to be saved".into());
    }
    store::put(
        store,
        &request.scope(),
        &Credential {
            username: request.username.clone(),
            password: request.password.clone(),
        },
    )
}

/// Remove the account's credential. Sent by signing out, never by Git.
fn forget(store: &Path, request: &Request) -> Result<(), String> {
    store::erase(store, &request.scope())
}

fn read_request(input: impl BufRead) -> Result<Request, String> {
    let mut fields: HashMap<String, String> = HashMap::new();
    for line in input.lines() {
        let line = line.map_err(|error| format!("couldn't read git's request: {error}"))?;
        if line.trim().is_empty() {
            break;
        }
        if let Some((key, value)) = line.split_once('=') {
            fields.insert(key.to_string(), value.to_string());
        }
    }
    let take = |key: &str| fields.get(key).cloned().unwrap_or_default();
    Ok(Request {
        protocol: take("protocol"),
        host: take("host"),
        path: take("path"),
        username: take("username"),
        password: take("password"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn answer(store: &Path, operation: &str, request: &str) -> String {
        let mut output = Vec::new();
        run(store, operation, request.as_bytes(), &mut output).expect("helper run");
        String::from_utf8(output).expect("utf-8")
    }

    /// Git's grammar is the contract: a wrong field name or a missing terminator would look
    /// like an authentication failure rather than a bug. The mismatch case is here because
    /// handing one account's token to a URL naming another is the worst failure this can have.
    #[test]
    fn a_stored_credential_is_returned_only_to_the_account_it_belongs_to() {
        let store = test_store("get");
        let host = unique_host("get");
        let scope = format!("https://{host}/exampleorg");
        let _cleanup = CredentialCleanup {
            store: store.clone(),
            scopes: vec![scope.clone()],
        };
        store::put(
            &store,
            &scope,
            &Credential {
                username: "ExampleOrg".into(),
                password: "gho_secret".into(),
            },
        )
        .unwrap();

        assert_eq!(
            answer(
                &store,
                "get",
                &format!("protocol=https\nhost={host}\npath=ExampleOrg/x.git\n\n")
            ),
            "username=ExampleOrg\npassword=gho_secret\n"
        );
        assert_eq!(
            answer(
                &store,
                "get",
                &format!(
                    "protocol=https\nhost={host}\npath=ExampleOrg/x.git\nusername=SomebodyElse\n\n"
                )
            ),
            "",
            "a URL naming another user must not receive this account's token"
        );
        // No output and exit 0 is how Git is told "this helper has none"; an error here would
        // become a broken-helper abort instead of a clean authentication failure.
        assert_eq!(
            answer(
                &store,
                "get",
                &format!("protocol=https\nhost={host}\npath=Nobody/x.git\n\n")
            ),
            ""
        );
        store::erase(&store, &scope).unwrap();
        assert_eq!(store::get(&store, &scope).unwrap(), None);
    }

    /// Git sends `erase` after any refused request, and a network or server hiccup sends the
    /// same call as a revoked token. Deleting on it is how a token that still worked vanished,
    /// so only `forget` — signing out — may remove one.
    #[test]
    fn a_refusal_keeps_the_token_and_only_forget_removes_it() {
        let store = test_store("erase");
        let host = unique_host("erase");
        let scope = format!("https://{host}/exampleorg");
        let _cleanup = CredentialCleanup {
            store: store.clone(),
            scopes: vec![scope.clone()],
        };
        store::put(
            &store,
            &scope,
            &Credential {
                username: "ExampleOrg".into(),
                password: "gho_secret".into(),
            },
        )
        .unwrap();
        let request = format!("protocol=https\nhost={host}\npath=ExampleOrg/x.git\n\n");

        run(&store, "erase", request.as_bytes(), &mut Vec::new()).unwrap();
        assert!(
            store::get(&store, &scope).unwrap().is_some(),
            "a refused request must not delete a saved token"
        );

        run(&store, "forget", request.as_bytes(), &mut Vec::new()).unwrap();
        assert_eq!(store::get(&store, &scope).unwrap(), None);
    }

    /// Git's `store` carries whatever credential the finished request began with, which can be
    /// a token the user has since replaced. It must never create or change a saved entry; only
    /// `save`, which Git never sends, writes. Neither half reaches the keychain: `store` touches
    /// nothing, and `save` is refused on its empty token before anything is written.
    #[test]
    fn only_an_explicit_save_writes_and_gits_store_changes_nothing() {
        let store = test_store("store");
        let host = unique_host("store");
        let used = format!(
            "protocol=https\nhost={host}\npath=ExampleOrg/x.git\nusername=ExampleOrg\npassword=gho_old\n\n"
        );

        run(&store, "store", used.as_bytes(), &mut Vec::new()).unwrap();
        assert!(!store.exists(), "git's store must not create an entry");

        std::fs::write(&store, b"scope=https://other.invalid/x\nusername=x\n\n").unwrap();
        run(&store, "store", used.as_bytes(), &mut Vec::new()).unwrap();
        assert_eq!(
            std::fs::read(&store).unwrap(),
            b"scope=https://other.invalid/x\nusername=x\n\n",
            "git's store must not rewrite the saved entries"
        );
        let _ = std::fs::remove_file(&store);

        let refused = format!(
            "protocol=https\nhost={host}\npath=ExampleOrg/\nusername=ExampleOrg\npassword=  \n\n"
        );
        assert_eq!(
            run(&store, "save", refused.as_bytes(), &mut Vec::new()),
            Err("an empty token cannot be stored".to_string()),
            "save goes to the store, which judges what it is given"
        );
        let nameless = format!("protocol=https\nhost={host}\npath=ExampleOrg/\npassword=t\n\n");
        assert!(run(&store, "save", nameless.as_bytes(), &mut Vec::new()).is_err());
        let _ = std::fs::remove_file(store.with_extension("lock"));
        let _ = std::fs::remove_file(&store);
    }

    struct CredentialCleanup {
        store: PathBuf,
        scopes: Vec<String>,
    }

    impl Drop for CredentialCleanup {
        fn drop(&mut self) {
            for scope in &self.scopes {
                let _ = store::erase(&self.store, scope);
            }
            let _ = std::fs::remove_file(self.store.with_extension("tmp"));
            let _ = std::fs::remove_file(self.store.with_extension("lock"));
            let _ = std::fs::remove_file(&self.store);
        }
    }

    fn unique_host(tag: &str) -> String {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        format!("gitdash-{tag}-{}-{nonce}.invalid", std::process::id())
    }

    fn test_store(tag: &str) -> PathBuf {
        let mut store = std::env::temp_dir();
        store.push(format!("gitdash-helper-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_file(store.with_extension("tmp"));
        let _ = std::fs::remove_file(&store);
        store
    }
}
