//! Publishing a local project that has no remote yet.

use crate::features::repository_publishing::{self as publishing, PublishField};
use crate::store::Ctx;
use gitdash_rules::repository_publishing::view::PublishAct;
use gitdash_rules::repository_publishing::{CloneTransport, Destination, RepositoryVisibility};
use serde::Deserialize;
use specta::Type;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PublishingIntent {
    /// Opens the wizard, for this repository or to choose one.
    OpenPublishProject {
        path: Option<String>,
    },
    ChoosePublishRepository {
        path: String,
    },
    SetPublishDestination {
        destination: Destination,
    },
    SetPublishText {
        field: PublishField,
        value: String,
    },
    SetPublishVisibility {
        visibility: RepositoryVisibility,
    },
    SetPublishTransport {
        transport: CloneTransport,
    },
    /// Asks the provider whether it is installed and signed in.
    CheckPublishAccount,
    /// One of the actions the view offers.
    PressPublishAction {
        act: PublishAct,
    },
}

impl PublishingIntent {
    pub(super) fn perform(self, ctx: &Ctx) {
        match self {
            Self::OpenPublishProject { path } => publishing::open(ctx, path),
            Self::ChoosePublishRepository { path } => publishing::choose(ctx, &path),
            Self::SetPublishDestination { destination } => {
                publishing::set_destination(ctx, destination);
            }
            Self::SetPublishText { field, value } => publishing::set_text(ctx, field, value),
            Self::SetPublishVisibility { visibility } => {
                publishing::set_visibility(ctx, visibility);
            }
            Self::SetPublishTransport { transport } => publishing::set_transport(ctx, transport),
            Self::CheckPublishAccount => ctx.spawn(publishing::check_account(ctx.clone())),
            Self::PressPublishAction { act } => match act {
                PublishAct::Publish => ctx.spawn(publishing::publish(ctx.clone())),
                PublishAct::Reset => publishing::reset(ctx),
                PublishAct::Acknowledge => publishing::acknowledge(ctx),
            },
        }
    }
}
