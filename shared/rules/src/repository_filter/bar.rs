//! The bar that arranges the list and narrows it.

use super::choices::{Density, Layout, SortOrder, StatusFilter, ViewMode};
use super::listing::Listing;
use crate::commands::WindowCommand;
use crate::platform::DesktopPlatform;
use serde::Serialize;
use specta::Type;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct FilterBar {
    pub search_help: String,
    /// What the empty search field says it matches.
    pub search_prompt: String,
    pub views: Vec<ViewChoice>,
    pub sort_title: String,
    pub sorts: Vec<SortChoice>,
    pub layouts: Vec<LayoutChoice>,
    /// Absent where the workspace has no hidden repository.
    pub hidden: Option<HiddenChoice>,
    pub total: u32,
    pub keep_pinned: bool,
    pub pinned_count: u32,
    pub pinned_help: String,
    pub filtered: bool,
    /// Primary filters stay visible even with no matches.
    pub statuses: Vec<StatusChoice>,
    pub more_statuses: Vec<StatusChoice>,
    /// How tall a list row is, chosen in the settings menu.
    pub density: DensityMenu,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct DensityMenu {
    pub title: String,
    pub choices: Vec<DensityChoice>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct DensityChoice {
    pub id: Density,
    pub title: String,
    pub help: Option<String>,
    pub chosen: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ViewChoice {
    pub id: ViewMode,
    pub title: String,
    pub chosen: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct SortChoice {
    pub id: SortOrder,
    pub title: String,
    pub chosen: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct LayoutChoice {
    pub id: Layout,
    pub title: String,
    pub chosen: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct StatusChoice {
    pub id: StatusFilter,
    pub title: String,
    pub help: String,
    pub count: u32,
    pub chosen: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct HiddenChoice {
    pub label: String,
    pub help: String,
    pub showing: bool,
}

/// What the bar shows as chosen.
#[derive(Clone, Copy, Debug)]
pub struct Chosen<'a> {
    pub view: ViewMode,
    pub sort: SortOrder,
    pub layout: Layout,
    pub statuses: &'a [StatusFilter],
    pub show_hidden: bool,
    pub density: Density,
}

impl FilterBar {
    /// `hidden` counts the hidden repositories in the workspace, whatever the search says.
    pub fn of(
        listing: &Listing,
        hidden: usize,
        chosen: Chosen<'_>,
        platform: DesktopPlatform,
    ) -> Self {
        let modifier = if platform == DesktopPlatform::Macos {
            "⌘ or Ctrl"
        } else {
            "Ctrl"
        };
        let statuses = StatusFilter::ALL
            .into_iter()
            .zip(listing.counts)
            .map(|(id, count)| StatusChoice {
                id,
                title: id.title().to_string(),
                help: format!(
                    "{}. Hold {modifier} and click to combine filters.",
                    id.help()
                ),
                count: count as u32,
                chosen: chosen.statuses.contains(&id),
            });
        let (statuses, more_statuses) = statuses.partition(|status| status.id.primary());
        Self {
            search_help: format!(
                "Search repositories ({})",
                WindowCommand::Find.shortcut_text(platform)
            ),
            search_prompt: "Search path / remote / branch".to_string(),
            views: ViewMode::ALL
                .map(|id| ViewChoice {
                    id,
                    title: id.title().to_string(),
                    chosen: id == chosen.view,
                })
                .into(),
            sort_title: chosen.sort.title().to_string(),
            sorts: SortOrder::ALL
                .map(|id| SortChoice {
                    id,
                    title: id.title().to_string(),
                    chosen: id == chosen.sort,
                })
                .into(),
            layouts: Layout::ALL
                .map(|id| LayoutChoice {
                    id,
                    title: id.title().to_string(),
                    chosen: id == chosen.layout,
                })
                .into(),
            hidden: (hidden > 0).then(|| HiddenChoice {
                label: format!("{hidden} hidden"),
                help: if chosen.show_hidden {
                    "Hide them again"
                } else {
                    "Show the hidden repositories"
                }
                .to_string(),
                showing: chosen.show_hidden,
            }),
            statuses,
            more_statuses,
            total: listing.total as u32,
            keep_pinned: listing.keep_pinned,
            pinned_count: listing.pinned_count as u32,
            pinned_help: "Keep pinned repositories visible across status filters. Only matches take part in batches.".to_string(),
            filtered: !chosen.statuses.is_empty(),
            density: DensityMenu::of(chosen.density),
        }
    }
}

impl DensityMenu {
    fn of(chosen: Density) -> Self {
        let choice = |id, title: &str, help: Option<&str>| DensityChoice {
            id,
            title: title.to_string(),
            help: help.map(str::to_string),
            chosen: id == chosen,
        };
        Self {
            title: match chosen {
                Density::Standard => "List rows — two lines",
                Density::Compact => "List rows — one line",
            }
            .to_string(),
            choices: vec![
                choice(Density::Standard, "Two lines, path under the name", None),
                choice(
                    Density::Compact,
                    "One line, path after the name",
                    Some("Cards keep their own layout"),
                ),
            ],
        }
    }
}
