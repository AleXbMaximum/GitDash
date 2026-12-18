import { getCurrentWindow } from "@tauri-apps/api/window";
import { isRegistered, register, unregister } from "@tauri-apps/plugin-global-shortcut";

export const HOTKEY = "Control+Alt+G";

/** Put the window away, or bring it back. Answers whether it can now be seen. */
async function toggleWindow(): Promise<boolean> {
  const window = getCurrentWindow();
  if (await window.isFocused()) {
    await window.hide();
    return false;
  }
  if (await window.isMinimized()) await window.unminimize();
  await window.show();
  await window.setFocus();
  return true;
}

export async function registerHotkey(toggled: (visible: boolean) => void): Promise<void> {
  await register(HOTKEY, (event) => {
    if (event.state === "Pressed") void toggleWindow().then(toggled);
  });
}

export async function unregisterHotkey(): Promise<void> {
  if (await isRegistered(HOTKEY)) await unregister(HOTKEY);
}

/** Tauri owns drag/drop for the WebView, so HTML drop events never see these paths. */
export async function onFileDrop(fn: (path: string) => void): Promise<() => void> {
  const { getCurrentWebview } = await import("@tauri-apps/api/webview");
  const webview = getCurrentWebview();
  return webview.onDragDropEvent((event) => {
    if (event.payload.type === "drop") {
      const first = event.payload.paths[0];
      if (first) fn(first);
    }
  });
}
