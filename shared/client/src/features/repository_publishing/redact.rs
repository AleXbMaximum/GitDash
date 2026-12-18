//! Taking the destination's address out of what a publish says.
//!
//! The engine's own log hides `--remote-url`, but a receipt repeats what Git said, and Git names
//! the remote. A clone URL can carry a user name or a token, so it never reaches a receipt.

use super::Draft;
use crate::engine::redact::paths_of_file_url;
use gitdash_rules::operation::receipt::Receipt;

const HIDDEN: &str = "<redacted-remote-url>";

pub(super) fn receipt(draft: &Draft, mut receipt: Receipt) -> Receipt {
    receipt.message = text(draft, &receipt.message);
    receipt.git_says = receipt.git_says.map(|said| text(draft, &said));
    receipt.advice = receipt.advice.map(|advice| text(draft, &advice));
    receipt
}

pub(super) fn text(draft: &Draft, said: &str) -> String {
    let hosted = draft
        .hosted
        .as_ref()
        .map(|hosted| hosted.remote_url.as_str());
    let addresses = [draft.remote_url.trim(), hosted.unwrap_or_default()];
    let mut said = said.to_string();
    for address in addresses.into_iter().filter(|address| !address.is_empty()) {
        said = said.replace(address, HIDDEN);
        for path in paths_of_file_url(address) {
            said = said.replace(&path, HIDDEN);
        }
    }
    said
}
