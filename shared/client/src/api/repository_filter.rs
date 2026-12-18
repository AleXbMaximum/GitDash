//! The list: which repositories are in it, how it is arranged, and which are chosen.

use crate::features::repository_filter::{self as filter, Choice};
use crate::store::Ctx;
use gitdash_rules::repository_catalog::empty::EmptyList;
use gitdash_rules::repository_filter::bar::FilterBar;
use gitdash_rules::repository_filter::batch::BatchBar;
use gitdash_rules::repository_filter::choices::{
    Density, Layout, SortOrder, StatusFilter, ViewMode,
};
use gitdash_rules::repository_filter::groups::GroupView;
use gitdash_rules::workspaces::bar::WorkspaceBar;
use serde::{Deserialize, Serialize};
use specta::Type;

/// The list as it is drawn. The repositories themselves arrive by path, so that a change to one
/// does not send the others again.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct ListingView {
    pub groups: Vec<GroupView>,
    /// What stands in place of a list with nothing in it.
    pub empty: Option<EmptyList>,
    pub filter: FilterBar,
    pub layout: Layout,
    pub density: Density,
    pub search: String,
    pub batch: BatchBar,
    pub batch_generation: u32,
    pub workspace_generation: u32,
    pub batch_commands: Vec<gitdash_rules::repository_filter::batch::BatchCommand>,
    pub targets: BatchTargets,
    /// Nothing until there is a workspace.
    pub workspaces: Option<WorkspaceBar>,
    /// Empty when every repository is shown.
    pub active_workspace: String,
}

/// The repositories each batch acts on, by path.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct BatchTargets {
    pub selected: Vec<String>,
    pub pushable: Vec<String>,
    pub all_visible: Vec<String>,
    pub all_pushable: Vec<String>,
    /// Everything in the active workspace, hidden or not.
    pub workspace: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum FilterIntent {
    SetView { view: ViewMode },
    SetSort { sort: SortOrder },
    SetLayout { layout: Layout },
    SetDensity { density: Density },
    ToggleStatus { status: StatusFilter, additive: bool },
    ClearStatuses,
    KeepPinned { on: bool },
    SetSearch { text: String },
    ShowHidden { on: bool },
    Pin { path: String, on: bool },
    Hide { path: String, on: bool },
    Select { path: String, on: bool },
    SelectGroup { id: String, on: bool },
    SelectVisible { on: bool },
}

impl FilterIntent {
    pub(super) fn perform(self, ctx: &Ctx) {
        match self {
            Self::SetView { view } => filter::choose(ctx, Choice::View(view)),
            Self::SetSort { sort } => filter::choose(ctx, Choice::Sort(sort)),
            Self::SetLayout { layout } => filter::choose(ctx, Choice::Layout(layout)),
            Self::SetDensity { density } => filter::choose(ctx, Choice::Density(density)),
            Self::ToggleStatus { status, additive } => {
                filter::choose(ctx, Choice::ToggleStatus(status, additive))
            }
            Self::ClearStatuses => filter::choose(ctx, Choice::ClearStatuses),
            Self::KeepPinned { on } => filter::choose(ctx, Choice::KeepPinned(on)),
            Self::SetSearch { text } => filter::choose(ctx, Choice::Search(text)),
            Self::ShowHidden { on } => filter::choose(ctx, Choice::ShowHidden(on)),
            Self::Pin { path, on } => filter::pin(ctx, path, on),
            Self::Hide { path, on } => filter::hide(ctx, path, on),
            Self::Select { path, on } => {
                if ctx.read(|state| state.selectable(&path)) {
                    filter::select(ctx, vec![path], on);
                }
            }
            Self::SelectGroup { id, on } => {
                let paths = ctx.read(|state| state.selectable_in(&id));
                filter::select(ctx, paths, on);
            }
            Self::SelectVisible { on } => {
                let paths = ctx.read(|state| state.targets().all_visible);
                filter::select(ctx, paths, on);
            }
        }
    }
}
