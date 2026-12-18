import { useRef, useState } from "react";
import { ArrowLeft, Save, TriangleAlert } from "lucide-react";
import { WINDOW_COMMANDS } from "@/client/generated/host/commands";
import type { ClientView } from "@/entities/client/model/ClientView";
import type { FileDraft } from "@/features/file-editor/model/FileDraft";
import { accelShortcutLabel, matchesAccelShortcut } from "@/shared/lib/keyboard";
import { Placeholder } from "@/shared/ui/feedback/Feedback";
import {
  COMMAND_SCOPE_PRIORITY,
  useCommandScope,
} from "@/shared/ui/command-scope/CommandScope";

/** One bounded UTF-8 working-copy buffer in the Content pane. What it holds is Rust's. */
export function FileEditor({ client, draft }: { client: ClientView; draft: FileDraft }) {
  const [focused, setFocused] = useState(false);
  const editor = useRef<HTMLDivElement>(null);
  const view = client.fileEditor;
  const document = view.document;
  const text = draft.read(client);
  const readOnly = view.saveBlocked !== null;
  const saveCommandEnabled = !view.saving && !readOnly;
  const save = () => client.send({ kind: "saveFile" });

  // Ctrl+S is the window's contextual Save / Sync. This focused scope owns Save only when the
  // host permits it and blocks repository accelerators from firing underneath.
  const commandScope = useCommandScope(
    [
      {
        id: WINDOW_COMMANDS.saveOrSync,
        run: save,
        enabled: () => saveCommandEnabled,
      },
    ],
    {
      active: focused,
      blocksUnhandled: true,
      priority: COMMAND_SCOPE_PRIORITY.focusedInput,
    },
  );

  // Asks first, in Rust, when the buffer is unsaved.
  const requestClose = () => client.send({ kind: "closeFile" });

  return (
    <div
      ref={editor}
      className="pane file-editor"
      onFocusCapture={() => setFocused(true)}
      onBlurCapture={(event) => {
        const next = event.relatedTarget;
        if (next instanceof Node) {
          if (!event.currentTarget.contains(next)) setFocused(false);
          return;
        }

        // Focus leaving the window has no relatedTarget while DOM focus stays inside the
        // editor. Recheck after the event so Save / Sync keeps the correct contextual owner.
        const owner = event.currentTarget;
        queueMicrotask(() => {
          if (editor.current === owner) {
            setFocused(owner.contains(globalThis.document.activeElement));
          }
        });
      }}
      onKeyDown={(event) => {
        if (matchesAccelShortcut(event.nativeEvent, "s") && commandScope.isTop()) {
          event.preventDefault();
          if (saveCommandEnabled) save();
        }
      }}
    >
      <div className="pane-title file-editor-title">
        <button
          type="button"
          className="icon-btn"
          aria-label={view.words.back}
          title={view.words.back}
          disabled={view.saving}
          onClick={requestClose}
        >
          <ArrowLeft size={14} />
        </button>
        <span className="pane-title-text">{view.words.mode}</span>
        {document ? (
          <span className="file-editor-path" title={document.path}>
            {document.path}
          </span>
        ) : null}
        <span className="spacer" />
        {document ? (
          <>
            <span className="pane-suffix">
              {document.encoding}
            </span>
            <button
              type="button"
              className="btn btn-primary btn-small"
              title={`${view.words.saveHelp} (${accelShortcutLabel("S")})`}
              disabled={!view.dirty || view.saving || readOnly}
              onClick={save}
            >
              <Save size={13} /> {view.words.save}
            </button>
          </>
        ) : null}
      </div>

      {view.loading && !document ? (
        <Placeholder icon={<span className="spin">◌</span>} title={view.words.loading} />
      ) : document ? (
        <>
          {view.error ? (
            <div className="file-editor-message file-editor-error" role="alert">
              <TriangleAlert size={14} /> {view.error}
            </div>
          ) : null}
          {view.warning ? (
            <div className="file-editor-message file-editor-warning" role="status">
              <TriangleAlert size={14} /> {view.warning}
            </div>
          ) : null}
          {view.saveBlocked ? (
            <div className="file-editor-message" role="status">
              {view.saveBlocked}
            </div>
          ) : null}
          <textarea
            className="file-editor-input"
            aria-label={`${view.words.mode} ${document.path}`}
            autoFocus
            value={text}
            readOnly={readOnly}
            spellCheck={false}
            wrap="off"
            onChange={(event) => draft.edit(client, event.currentTarget.value)}
            onKeyDown={(event) => {
              if (
                event.key === "Escape" &&
                !event.altKey &&
                !event.ctrlKey &&
                !event.metaKey &&
                !event.shiftKey &&
                !event.repeat &&
                !event.nativeEvent.isComposing &&
                event.nativeEvent.keyCode !== 229
              ) {
                event.preventDefault();
                event.currentTarget.blur();
              }
            }}
          />
          <div className="file-editor-status" role="status">
            <span>{view.words.status}</span>
            <span>{view.words.statusNote}</span>
          </div>
        </>
      ) : (
        <Placeholder
          icon={<TriangleAlert size={22} />}
          title={view.words.openFailed}
          description={view.error ?? view.words.unavailable}
        />
      )}

    </div>
  );
}
