//! The one host-to-interface contract.
//!
//! The same builder mounts every Tauri command and exports its TypeScript caller, so neither
//! command names nor argument shapes can acquire a second hand-maintained declaration.

mod channel;
pub(crate) mod commands;
pub(crate) mod page;

/// The one list of commands.
///
/// It mounts the handlers **and** generates `app/src/client/generated/host/commands.ts`, so the names
/// and argument shapes the UI calls with cannot drift from the ones defined here — the
/// invoke strings used to be spelled out a second time by hand on the TypeScript side.
/// Adding a command means adding it here and nowhere else.
pub(crate) fn commands() -> tauri_specta::Builder<tauri::Wry> {
    tauri_specta::Builder::<tauri::Wry>::new()
        .commands(tauri_specta::collect_commands![
            crate::ipc::commands::client::client_attach,
            crate::ipc::commands::client::client_send,
            crate::ipc::commands::terminal::term_open,
            crate::ipc::commands::terminal::term_detach,
            crate::ipc::commands::terminal::term_write,
            crate::ipc::commands::terminal::term_resize,
            crate::ipc::commands::external_open::has_editor,
            crate::ipc::commands::external_open::has_terminal,
            crate::ipc::commands::external_open::open_in_editor,
            crate::ipc::commands::external_open::open_in_terminal,
            crate::ipc::commands::desktop::desktop_environment,
            crate::ipc::commands::desktop::set_badge,
        ])
        .typ::<gitdash_rules::commands::WindowCommand>()
        .constant("WINDOW_COMMANDS", gitdash_rules::commands::WINDOW_COMMANDS)
        .constant("SHORTCUTS", gitdash_rules::commands::SHORTCUTS)
}

/// Writes the TypeScript side of the command surface. Reached through the binary's own
/// `--export-bindings` flag, which is what `npm run bindings` runs.
pub fn export_bindings() -> Result<(), Box<dyn std::error::Error>> {
    // Anchored to the manifest rather than written relative to the working directory: this
    // is invoked through `cargo run --manifest-path …` from app/, where a relative path
    // resolves against app/ and quietly writes the bindings outside the repository.
    const OUT: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../src/client/generated/host"
    );
    std::fs::create_dir_all(OUT)?;

    commands().export(
        specta_typescript::Typescript::default(),
        format!("{OUT}/commands.ts"),
    )?;

    Ok(())
}
