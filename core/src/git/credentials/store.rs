//! GitDash's own credential cache: where it lives, what shape it has on disk, and the four
//! operations the helper and the desktop host both go through.
//!
//! Dependency direction: standard library only. That rules out `support::json`, so the record
//! format here is the same `key=value` line grammar Git's own credential protocol uses. Two
//! formats to read would be one too many, and the grammar is small enough that sharing it
//! costs nothing.
//!
//! ## What a scope is
//!
//! One entry covers one *account on one host* — `https://github.com/ExampleOrg` — not one
//! repository. Twelve repositories under the same owner authenticate from one sign-in, which
//! is what makes a single dialog worth showing. Git supplies the path only when
//! `credential.useHttpPath` is on, so `command.rs` turns it on; without it Git would ask
//! about `https://github.com` and every account on a host would collapse into one entry.
//!
//! ## Why the platforms diverge
//!
//! On a `Sealed` platform the whole store is one encrypted blob, so the file holds usernames
//! and secrets together. On a `Managed` platform the secrets are keychain items, and the file
//! that remains is only an index of which scopes exist and who they belong to — no secret is
//! written to it, which is why it is plain text on that platform and not a weaker version of
//! the same thing.

use super::secret::{self, Vault, VAULT};
use std::path::{Path, PathBuf};

/// One stored sign-in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Credential {
    pub username: String,
    pub password: String,
}

/// A scope and the account behind it, without the secret. This is what listing returns, so
/// that showing the user their signed-in accounts never has to load one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub scope: String,
    pub username: String,
}

/// Where the store lives.
///
/// `GITDASH_CREDENTIAL_STORE` overrides it. That exists for tests — which must never touch a
/// developer's real store — and it doubles as the escape hatch for a portable install.
pub fn path() -> PathBuf {
    if let Some(dir) = std::env::var_os("GITDASH_CREDENTIAL_STORE") {
        return PathBuf::from(dir);
    }
    default_path()
}

fn default_path() -> PathBuf {
    super::folder::shared_folder().join(FILE)
}

#[cfg(windows)]
const FILE: &str = "credentials.dat";
#[cfg(not(windows))]
const FILE: &str = "credentials";

/// Build the scope key for a host and optional account owner.
///
/// Case matters to nobody here and confuses everybody: Git reports whatever the remote URL
/// spelled, and `GitHub.com/ExampleOrg` and `github.com/exampleorg` are one account. Folding once,
/// at the only place keys are made, keeps a sign-in from being invisible to the lookup that
/// follows it.
pub fn scope(protocol: &str, host: &str, owner: Option<&str>) -> String {
    let base = format!("{}://{}", protocol.to_lowercase(), host.to_lowercase());
    match owner.map(str::trim).filter(|owner| !owner.is_empty()) {
        Some(owner) => format!("{base}/{}", owner.to_lowercase()),
        None => base,
    }
}

/// The account segment of a Git credential `path=` value: `ExampleOrg/GitDash.git` -> `ExampleOrg`.
///
/// Returns `None` for a path with no owner segment, which is how a self-hosted remote at the
/// root of a host arrives. Those fall back to a host-wide scope rather than inventing an
/// owner.
pub fn owner_of(path: &str) -> Option<&str> {
    path.trim_start_matches('/')
        .split('/')
        .next()
        .map(str::trim)
        .filter(|segment| !segment.is_empty() && *segment != ".git")
}

/// Look one scope up, falling back to a host-wide entry when the account-scoped one is absent.
///
/// The fallback is what lets a single token cover a host whose accounts GitDash cannot infer,
/// while still preferring the specific entry when the user has signed into that account.
pub fn get(store: &Path, scope_key: &str) -> Result<Option<Credential>, String> {
    let entries = load(store)?;
    if let Some(found) = lookup(store, &entries, scope_key)? {
        return Ok(Some(found));
    }
    match scope_key.rsplit_once('/') {
        // Only a scope carrying an owner has a host-wide parent; `https://github.com` splits
        // at the `//` and must not be retried as `https:`.
        Some((parent, _)) if !parent.ends_with(':') && !parent.is_empty() => {
            lookup(store, &entries, parent)
        }
        _ => Ok(None),
    }
}

fn lookup(
    #[cfg_attr(not(target_os = "macos"), allow(unused_variables))] store: &Path,
    entries: &[Record],
    scope_key: &str,
) -> Result<Option<Credential>, String> {
    let Some(record) = entries.iter().find(|record| record.scope == scope_key) else {
        return Ok(None);
    };
    let password = match VAULT {
        #[cfg(not(target_os = "macos"))]
        Vault::Sealed => record.password.clone(),
        #[cfg(target_os = "macos")]
        Vault::Managed => {
            // A batch fetch runs one helper process per repository, and macOS queues a prompt
            // for each one that reads before the first is answered: an "Always Allow" does not
            // withdraw the prompts behind it. One reader at a time means one prompt. A lock that
            // cannot be taken only costs that, so it never fails the read.
            let _turn = lock(store).ok();
            match secret::read(scope_key)? {
                Some(password) => password,
                // The index knows the scope but the keychain item is gone — the user deleted it
                // in Keychain Access, or a restore brought the file back without it. Reporting
                // "not signed in" routes to the sign-in path, which is the only useful move.
                None => return Ok(None),
            }
        }
    };
    Ok(Some(Credential {
        username: record.username.clone(),
        password,
    }))
}

/// Add or replace one scope's credential.
pub fn put(store: &Path, scope_key: &str, credential: &Credential) -> Result<(), String> {
    // A newline would end the record early and let the remainder be read back as further
    // fields, so a token containing one is refused rather than silently truncated. Git's own
    // protocol rejects these for the same reason.
    for (field, value) in [
        ("scope", scope_key),
        ("username", &credential.username),
        ("password", &credential.password),
    ] {
        if value.contains(['\n', '\r', '\0']) {
            return Err(format!(
                "the {field} contains a line break, which cannot be stored"
            ));
        }
    }
    if credential.password.trim().is_empty() {
        return Err("an empty token cannot be stored".into());
    }

    update(store, |entries| {
        let stored_password = match VAULT {
            #[cfg(not(target_os = "macos"))]
            Vault::Sealed => credential.password.clone(),
            #[cfg(target_os = "macos")]
            Vault::Managed => {
                secret::write(scope_key, &credential.password)?;
                String::new()
            }
        };
        let record = Record {
            scope: scope_key.to_string(),
            username: credential.username.clone(),
            password: stored_password,
        };
        match entries.iter_mut().find(|entry| entry.scope == scope_key) {
            Some(existing) => *existing = record,
            None => entries.push(record),
        }
        Ok(true)
    })
}

/// Remove one scope. A scope that was never stored is already in the requested state.
pub fn erase(store: &Path, scope_key: &str) -> Result<(), String> {
    update(store, |entries| {
        #[cfg(target_os = "macos")]
        secret::erase(scope_key)?;
        let before = entries.len();
        entries.retain(|entry| entry.scope != scope_key);
        Ok(entries.len() != before)
    })
}

/// Load, change and save the store as one step for every writer, in this process or another.
///
/// Without it, two saves that overlap — signing into two accounts at once, or a save racing a
/// sign-out — each load the same entries, and whichever saves second drops the other's change.
/// The keychain item is written inside the same step, so the index and the item it names cannot
/// be left disagreeing either. `change` returns whether there is anything to save.
fn update(
    store: &Path,
    change: impl FnOnce(&mut Vec<Record>) -> Result<bool, String>,
) -> Result<(), String> {
    let _turn = lock(store)?;
    let mut entries = load(store)?;
    if change(&mut entries)? {
        save(store, &entries)?;
    }
    Ok(())
}

/// Wait for this process's turn with the store; the turn ends when the handle is dropped.
///
/// The lock is the operating system's advisory lock on a file beside the store, held for the
/// life of the open handle, so a holder that dies releases it rather than leaving it stale.
/// The file is never deleted: removing a lock file while another process waits on it would hand
/// the next one a different file to lock.
fn lock(store: &Path) -> Result<std::fs::File, String> {
    if let Some(parent) = store.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("couldn't create {}: {error}", parent.display()))?;
    }
    let lock_path = store.with_extension("lock");
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&lock_path)
        .map_err(|error| format!("couldn't open {}: {error}", lock_path.display()))?;
    lock.lock()
        .map_err(|error| format!("couldn't lock {}: {error}", lock_path.display()))?;
    Ok(lock)
}

/// Every stored scope, without secrets, in insertion order.
pub fn list(store: &Path) -> Result<Vec<Entry>, String> {
    Ok(load(store)?
        .into_iter()
        .map(|record| Entry {
            scope: record.scope,
            username: record.username,
        })
        .collect())
}

/// One line-group in the store file. `password` is empty on a `Managed` platform.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Record {
    scope: String,
    username: String,
    password: String,
}

fn load(path: &Path) -> Result<Vec<Record>, String> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        // A store that does not exist yet is an empty store, not a failure: the very first
        // credential read on a fresh install goes through here.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("couldn't read {}: {error}", path.display())),
    };
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    let plaintext = match VAULT {
        #[cfg(not(target_os = "macos"))]
        Vault::Sealed => secret::unseal(&bytes)?,
        #[cfg(target_os = "macos")]
        Vault::Managed => bytes,
    };
    let text = String::from_utf8(plaintext)
        .map_err(|_| "the credential store is damaged and cannot be read".to_string())?;
    Ok(parse(&text))
}

fn save(path: &Path, records: &[Record]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("couldn't create {}: {error}", parent.display()))?;
    }
    let body = render(records);
    let bytes = match VAULT {
        #[cfg(not(target_os = "macos"))]
        Vault::Sealed => secret::seal(body.as_bytes())?,
        #[cfg(target_os = "macos")]
        Vault::Managed => body.into_bytes(),
    };

    // Write beside the target and rename, so an interrupted write cannot leave a half-store
    // that reads as "no credentials" and sends the user back through sign-in. The name is per
    // process: with one shared name, two writers renamed each other's half-written file.
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&tmp, &bytes)
        .map_err(|error| format!("couldn't write {}: {error}", tmp.display()))?;
    secret::restrict(&tmp);
    std::fs::rename(&tmp, &path)
        .map_err(|error| format!("couldn't move it into place at {}: {error}", path.display()))
}

fn render(records: &[Record]) -> String {
    let mut text = String::new();
    for record in records {
        text.push_str(&format!("scope={}\n", record.scope));
        text.push_str(&format!("username={}\n", record.username));
        if !record.password.is_empty() {
            text.push_str(&format!("password={}\n", record.password));
        }
        text.push('\n');
    }
    text
}

/// Read the record grammar back. Unknown keys are skipped rather than rejected so that a
/// store written by a later version stays usable by this one.
fn parse(text: &str) -> Vec<Record> {
    let mut records = Vec::new();
    let mut scope = None;
    let mut username = String::new();
    let mut password = String::new();

    let mut flush = |scope: &mut Option<String>, username: &mut String, password: &mut String| {
        if let Some(scope) = scope.take() {
            records.push(Record {
                scope,
                username: std::mem::take(username),
                password: std::mem::take(password),
            });
        } else {
            username.clear();
            password.clear();
        }
    };

    for line in text.lines() {
        if line.trim().is_empty() {
            flush(&mut scope, &mut username, &mut password);
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key {
            "scope" => scope = Some(value.to_string()),
            "username" => username = value.to_string(),
            "password" => password = value.to_string(),
            _ => {}
        }
    }
    // A store whose final record is not followed by a blank line is still a complete record.
    flush(&mut scope, &mut username, &mut password);
    records
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Moving the store would lose every saved sign-in.
    #[test]
    fn the_store_stays_where_it_has_always_been() {
        let var = |key: &str| PathBuf::from(std::env::var_os(key).unwrap_or_default());
        #[cfg(windows)]
        let expected = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| var("USERPROFILE"))
            .join("GitDash\\credentials.dat");
        #[cfg(target_os = "macos")]
        let expected = var("HOME").join("Library/Application Support/GitDash/credentials");
        #[cfg(all(unix, not(target_os = "macos")))]
        let expected = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| var("HOME").join(".config"))
            .join("gitdash/credentials");
        assert_eq!(default_path(), expected);
    }

    /// Case folding is a lookup-correctness rule, not cosmetics: Git reports whatever the
    /// remote URL spelled, so a sign-in stored under one spelling would be invisible to the
    /// lookup that follows it. Owner parsing shares this test because they compose.
    #[test]
    fn a_scope_folds_case_and_takes_the_owner_from_the_first_path_segment() {
        assert_eq!(
            scope("HTTPS", "GitHub.com", owner_of("ExampleOrg/GitDash.git")),
            "https://github.com/exampleorg"
        );
        assert_eq!(
            scope("https", "github.com", owner_of("")),
            "https://github.com"
        );
        assert_eq!(owner_of("/group/sub/project.git"), Some("group"));
    }

    /// A newline would end the record early and let the rest be read back as further fields,
    /// forging a second credential.
    #[test]
    fn a_line_break_in_a_field_is_refused() {
        let store = tempdir("reject-newline");
        assert!(put(
            &store,
            "https://github.com/x",
            &Credential {
                username: "u".into(),
                password: "tok\nscope=https://evil/x\nusername=a\npassword=b".into(),
            }
        )
        .is_err());
    }

    /// The whole cycle against the real platform mechanism: transform, file, record grammar
    /// and the host-wide fallback, which are only exercised together.
    #[test]
    fn a_credential_round_trips_and_an_account_scope_beats_the_host_wide_fallback() {
        let store = tempdir("round-trip");
        let host_scope = unique_scope("round-trip");
        let account_scope = format!("{host_scope}/exampleorg");
        let nobody_scope = format!("{host_scope}/nobody");
        let _cleanup = CredentialCleanup {
            store: store.clone(),
            scopes: vec![account_scope.clone(), host_scope.clone()],
        };
        let credential = Credential {
            username: "ExampleOrg".into(),
            password: "gho_secret".into(),
        };
        assert_eq!(get(&store, &account_scope).unwrap(), None);

        put(&store, &account_scope, &credential).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&store).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "the on-disk index must stay owner-only");
        }
        #[cfg(target_os = "macos")]
        assert!(
            !std::fs::read_to_string(&store)
                .unwrap()
                .contains("gho_secret"),
            "a managed credential must not be copied into the macOS index"
        );
        assert_eq!(get(&store, &account_scope).unwrap(), Some(credential));
        assert_eq!(list(&store).unwrap().len(), 1);

        // Re-signing in replaces rather than appends, or the lookup would shadow a duplicate
        // forever.
        let rotated = Credential {
            username: "ExampleOrg".into(),
            password: "gho_rotated".into(),
        };
        put(&store, &account_scope, &rotated).unwrap();
        assert_eq!(list(&store).unwrap().len(), 1);

        // A host-wide token covers accounts GitDash could not infer, but never displaces one
        // stored for the account itself.
        put(
            &store,
            &host_scope,
            &Credential {
                username: "shared".into(),
                password: "host_wide".into(),
            },
        )
        .unwrap();
        assert_eq!(get(&store, &account_scope).unwrap().unwrap(), rotated);
        assert_eq!(
            get(&store, &nobody_scope).unwrap().unwrap().password,
            "host_wide"
        );

        erase(&store, &account_scope).unwrap();
        assert_eq!(
            get(&store, &account_scope).unwrap().unwrap().password,
            "host_wide",
            "erasing the account entry falls back rather than deleting the host token"
        );
        erase(&store, &host_scope).unwrap();
        assert!(list(&store).unwrap().is_empty());
    }

    /// Writers overlap for real — two accounts signed into at once, or a save beside a
    /// sign-out — and a load-modify-save without the lock lets the later save drop the earlier
    /// one's entry. Records without a password keep this off the keychain on every platform.
    #[test]
    fn concurrent_writers_never_drop_each_others_entries() {
        let store = tempdir("concurrent");
        let writers: Vec<_> = (0..8)
            .map(|writer| {
                let store = store.clone();
                std::thread::spawn(move || {
                    for round in 0..4 {
                        update(&store, |entries| {
                            // Widen the window between load and save that the lock closes.
                            std::thread::sleep(std::time::Duration::from_millis(2));
                            entries.push(Record {
                                scope: format!("https://writer-{writer}.invalid/{round}"),
                                username: "u".into(),
                                password: String::new(),
                            });
                            Ok(true)
                        })
                        .unwrap();
                    }
                })
            })
            .collect();
        for writer in writers {
            writer.join().unwrap();
        }
        let stored = list(&store).unwrap().len();
        let _ = std::fs::remove_file(store.with_extension("lock"));
        let _ = std::fs::remove_file(&store);
        assert_eq!(stored, 32);
    }

    /// Reading out of turn is what put one macOS prompt per repository on screen. The scope has
    /// no keychain item, so the answer is "not signed in" and nothing can prompt here.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_keychain_read_waits_for_its_turn() {
        let store = tempdir("turn");
        let scope = unique_scope("turn");
        let record = Record {
            scope: scope.clone(),
            username: "u".into(),
            password: String::new(),
        };
        save(&store, &[record]).unwrap();

        let turn = lock(&store).unwrap();
        let (answered, answer) = std::sync::mpsc::channel();
        let reader = std::thread::spawn({
            let store = store.clone();
            move || answered.send(get(&store, &scope)).unwrap()
        });
        let early = answer.recv_timeout(std::time::Duration::from_millis(300));
        drop(turn);
        let in_turn = answer.recv_timeout(std::time::Duration::from_secs(10));
        reader.join().unwrap();
        let _ = std::fs::remove_file(store.with_extension("lock"));
        let _ = std::fs::remove_file(&store);

        assert!(early.is_err(), "the read did not wait");
        assert_eq!(in_turn.unwrap(), Ok(None));
    }

    struct CredentialCleanup {
        store: PathBuf,
        scopes: Vec<String>,
    }

    impl Drop for CredentialCleanup {
        fn drop(&mut self) {
            for scope in &self.scopes {
                let _ = erase(&self.store, scope);
            }
            let _ = std::fs::remove_file(self.store.with_extension("tmp"));
            let _ = std::fs::remove_file(self.store.with_extension("lock"));
            let _ = std::fs::remove_file(&self.store);
        }
    }

    fn unique_scope(tag: &str) -> String {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        format!(
            "https://gitdash-{tag}-{}-{nonce}.invalid",
            std::process::id()
        )
    }

    fn tempdir(tag: &str) -> PathBuf {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "gitdash-credential-test-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_file(path.with_extension("tmp"));
        let _ = std::fs::remove_file(&path);
        path
    }
}
