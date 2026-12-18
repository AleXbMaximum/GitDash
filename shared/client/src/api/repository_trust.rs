//! Granting git's directory-ownership exception for one repository.

use crate::features::repository_trust;
use crate::store::Ctx;
use serde::Deserialize;
use specta::Type;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum TrustIntent {
    /// Reads what the grant would be, and asks.
    AskTrust { path: String },
}

impl TrustIntent {
    pub(super) fn perform(self, ctx: &Ctx) {
        match self {
            Self::AskTrust { path } => ctx.spawn(repository_trust::ask(ctx.clone(), path)),
        }
    }
}
