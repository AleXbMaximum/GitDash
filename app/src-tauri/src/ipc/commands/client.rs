//! Thin Tauri commands for the shared client.

use crate::ipc::page::Page;
use gitdash_client::api::intent::Intent;
use gitdash_client::api::patch::{Patch, PlatformEffect, Settled};
use gitdash_client::api::Client;
use std::sync::Arc;
use tauri::ipc::Channel;
use tauri::State;

/// A page has loaded. From here on it is the one that receives patches and effects, starting with
/// everything there is.
#[tauri::command]
#[specta::specta]
pub async fn client_attach(
    client: State<'_, Client>,
    page: State<'_, Arc<Page>>,
    patches: Channel<Patch>,
    effects: Channel<PlatformEffect>,
) -> Result<Settled<()>, String> {
    page.replace(patches, effects);
    client.attach().await
}

/// Everything the user asks for. What comes of it arrives as patches and effects.
#[tauri::command]
#[specta::specta]
pub fn client_send(client: State<'_, Client>, intent: Intent) {
    client.send(intent);
}
