import type { EditorWords } from "@/client/generated/host/commands";

/** As Rust words the editor's frame for a buffer with unsaved changes. */
export function editorWords(over: Partial<EditorWords> = {}): EditorWords {
  return {
    back: "Back to diff",
    mode: "Edit",
    save: "Save",
    saveHelp: "Save the working file",
    status: "Unsaved changes",
    statusNote: "Save updates the working copy only; it does not stage the file.",
    loading: "Loading file…",
    openFailed: "Couldn't open the file",
    unavailable: "The file is unavailable.",
    ...over,
  };
}

export const readOnlyWords = editorWords({
  mode: "View",
  status: "Read-only working copy",
  statusNote: "This buffer cannot be saved in GitDash.",
});
