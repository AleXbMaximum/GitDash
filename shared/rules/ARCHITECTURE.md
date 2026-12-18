# gitdash-rules

What GitDash decides and what it says. Both apps get their answers and their sentences here, through
`shared/client`.

## The one rule

Values in, values out. Nothing here remembers anything, reads a file, a clock or the environment, starts a
process or waits. A rule that needs the time is given a `time::Now`. The architecture check enforces this,
and the manifest may name only the engine's types, serde, specta, Unicode normalization, and UniFFI
behind the `uniffi` feature that only the Mac app's bridge turns on.

## Where things are

One folder per capability, with the same name as everywhere else in GitDash.

| Folder | Holds |
|---|---|
| `repository/`, `operation/` | What several capabilities ask: identity, state, work-tree families, receipts, what is running |
| `change/` | How a changed file is named, the folder tree changed files are drawn in, and the change list Details draws (`list/`) |
| `repository_catalog/` | A repository's row with its badges, the folders, and what stands where the list would be |
| `repository_filter/` | The listing: which repositories, in which groups, and what each batch button acts on |
| `workspaces/`, `working_tree/`, `remote_sync/` | Their own decisions and wording. `working_tree/discard.rs` is the one check of whether a discard, Undo or Forget answer may be acted on; `working_tree/preview.rs` bounds a row's diff preview |
| `file_editor.rs` | What the editor says, and the question asked before leaving unsaved text |
| `credentials/` | Which account a remote needs, the signed-out marks, the sign-in polling cadence and the sign-in dialog |
| `repository_publishing/` | When a project may be published, what counts as published, and the wizard's view |
| `details.rs` | What the Details header, footer and stepping say |
| `commands.rs`, `platform.rs` | The window's commands and shortcuts, and how each system writes them |
| `wording.rs`, `time.rs`, `name_order.rs`, `dialog.rs`, `phrase.rs` | Small things many sentences and lists are built from |

A type that a UI draws holds finished text. `Row::of`, `BatchBar::of` and the others build one from plain
values, so a test can compare the whole sentence.

## Tests

`tests/recorded/` holds the answers the TypeScript rules gave before they were replaced, and
`tests/recorded_cases.rs` asks Rust the same questions. `tests/list_view.rs` covers what is drawn around them.
