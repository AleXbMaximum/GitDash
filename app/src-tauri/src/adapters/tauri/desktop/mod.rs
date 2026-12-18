//! Native desktop lifecycle composition.

pub(crate) mod badge;
pub(crate) mod window;

pub(crate) fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    window::enforce_initial_width(app)?;
    Ok(())
}

pub(crate) fn configure(builder: tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> {
    builder.on_window_event(window::handle)
}
