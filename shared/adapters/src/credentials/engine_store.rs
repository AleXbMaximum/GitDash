//! The credential store, reached the only way the host can reach it: by running the engine.
//!
//! The store's format, its scoping and its at-rest encryption are the engine's, and this
//! adapter deliberately reimplements none of them. It speaks the same `key=value` grammar Git
//! speaks to the helper, over the same stdin, so there is exactly one writer of that format in
//! the product and it is the one Git itself calls.
//!
//! The secret goes in on a **pipe**, never an argument. A command line is visible to any
//! process listing on the machine, and on Windows it is visible for the lifetime of the
//! process; stdin is not.

use crate::engine_sidecar::EngineSidecar;
use crate::platform::process;
use gitdash_client::ports::credential_store::{CredentialStore, StoredAccount};
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::Arc;

pub struct EngineCredentialStore {
    sidecar: Arc<EngineSidecar>,
}

impl EngineCredentialStore {
    pub fn new(sidecar: Arc<EngineSidecar>) -> Self {
        Self { sidecar }
    }

    fn command(&self, operation: &str) -> Result<Command, String> {
        let exe = self.sidecar.locate()?;
        let mut command = Command::new(exe);
        command
            .arg("--credential")
            .arg(operation)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        process::augment_path(&mut command);
        process::no_window(&mut command);
        Ok(command)
    }

    /// Run one credential operation, writing `request` to the engine's stdin.
    fn run(&self, operation: &str, request: &str) -> Result<String, String> {
        let mut child = self
            .command(operation)?
            .spawn()
            .map_err(|error| format!("Couldn't start the engine to reach the credential store: {error}"))?;

        // Taken and dropped before waiting. Without the drop the engine's read of stdin never
        // sees end-of-input, and both processes wait on each other.
        {
            let mut stdin = child
                .stdin
                .take()
                .ok_or("The engine did not accept the credential request.")?;
            stdin
                .write_all(request.as_bytes())
                .map_err(|error| format!("Couldn't send the credential request: {error}"))?;
        }

        let output = child
            .wait_with_output()
            .map_err(|error| format!("The credential operation did not finish: {error}"))?;
        if !output.status.success() {
            let reason = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(if reason.is_empty() {
                "The credential store rejected the operation.".to_string()
            } else {
                reason
            });
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

impl CredentialStore for EngineCredentialStore {
    fn list(&self) -> Result<Vec<StoredAccount>, String> {
        Ok(parse_listing(&self.run("list", "")?))
    }

    fn save(
        &self,
        protocol: &str,
        host: &str,
        owner: Option<&str>,
        username: &str,
        secret: &str,
    ) -> Result<(), String> {
        let request = save_request(protocol, host, owner, username, secret);
        // Not `store`: Git sends that after every authenticated request, so the engine can
        // only treat an explicit save the user asked for differently if it arrives as its own
        // verb.
        self.run("save", &request).map(|_| ())
    }

    fn forget(&self, scope: &str) -> Result<(), String> {
        self.run("forget", &erase_request(scope)?).map(|_| ())
    }
}

/// The engine derives the account from `path`, exactly as it does for Git, so the entry
/// written here lands on the key the helper will later look up. A trailing separator keeps it
/// a path rather than a bare owner.
fn save_request(
    protocol: &str,
    host: &str,
    owner: Option<&str>,
    username: &str,
    secret: &str,
) -> String {
    let path = match owner {
        Some(owner) => format!("{owner}/"),
        None => String::new(),
    };
    format!(
        "protocol={protocol}\nhost={host}\npath={path}\nusername={username}\npassword={secret}\n\n"
    )
}

fn erase_request(scope: &str) -> Result<String, String> {
    let (protocol, rest) = scope
        .split_once("://")
        .ok_or_else(|| format!("{scope} is not a credential scope GitDash recognises."))?;
    let (host, owner) = match rest.split_once('/') {
        Some((host, owner)) if !owner.is_empty() => (host, format!("{owner}/")),
        _ => (rest, String::new()),
    };
    Ok(format!("protocol={protocol}\nhost={host}\npath={owner}\n\n"))
}

fn parse_listing(listing: &str) -> Vec<StoredAccount> {
    listing
        .lines()
        .filter_map(|line| {
            let (scope, username) = line.split_once('\t')?;
            let scope = scope.trim();
            if scope.is_empty() {
                return None;
            }
            Some(StoredAccount {
                scope: scope.to_string(),
                username: username.trim().to_string(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The grammar the engine parses. A wrong field name or a missing blank terminator writes
    /// a credential the helper never finds, and that failure looks like a sign-in that
    /// silently did nothing. `erase` has to rebuild the same fields from the scope.
    #[test]
    fn requests_are_spelled_the_way_the_engine_parses_them() {
        assert_eq!(
            save_request("https", "github.com", Some("ExampleOrg"), "ExampleOrg", "gho_x"),
            "protocol=https\nhost=github.com\npath=ExampleOrg/\nusername=ExampleOrg\npassword=gho_x\n\n"
        );
        // A host-wide credential has no owner; an empty path is how the engine is told so.
        assert!(save_request("https", "ghe.internal", None, "shared", "t").contains("\npath=\n"));
        assert_eq!(
            erase_request("https://github.com/exampleorg").unwrap(),
            "protocol=https\nhost=github.com\npath=exampleorg/\n\n"
        );
        assert!(erase_request("github.com/exampleorg").is_err());
    }
}
