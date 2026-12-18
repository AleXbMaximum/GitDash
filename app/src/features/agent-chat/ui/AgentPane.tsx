// The Agent tab: a conversation about this one repository, with whichever agent is picked.
//
// Everything it says, and every choice it offers, comes from the Rust client as finished text;
// what is typed and not yet sent is the only thing kept here. Tool calls are one line each,
// with their state as a word, because that is the difference between watching an agent work
// and watching a spinner. The answer is the most decision-bearing text in this window, so it
// gets `--text-1`; the reasoning and the accompaniment around it do not.
//
// What it does not draw is a permission dialog, because nothing here can ask one. The floor is
// decided before the process starts and enforced where the interface cannot reach it — see
// `shared/adapters/src/agents/safety/floor.rs`.

import { useEffect, useRef } from "react";
import { TriangleAlert } from "lucide-react";
import type {
  AgentConfig,
  AgentPane as AgentPaneView,
  Intent,
  Shown,
} from "@/client/generated/host/commands";
import type { AgentDrafts } from "@/features/agent-chat/model/AgentDrafts";
import { AgentConfigDialog } from "@/features/agent-chat/ui/AgentConfigDialog";
import { AgentShell } from "@/features/agent-chat/ui/AgentShell";
import { Transcript } from "@/features/agent-chat/ui/Transcript";
import { copyToClipboard, pickAgentExe } from "@/client/host/desktop";
import { matchesAccelShortcut } from "@/shared/lib/keyboard";
import { Placeholder } from "@/shared/ui/feedback/Feedback";
import { useAutoGrow } from "@/shared/ui/input/useAutoGrow";

export function AgentPane({
  pane,
  config,
  blocks,
  drafts,
  send,
}: {
  pane: AgentPaneView;
  config: AgentConfig | null;
  blocks: readonly Shown[];
  drafts: AgentDrafts;
  send: (intent: Intent) => void;
}) {
  const { path, provider, streaming, problem, composer } = pane;
  const draft = drafts.draft(path);
  const box = useRef<HTMLTextAreaElement>(null);
  const log = useRef<HTMLDivElement>(null);
  useAutoGrow(box, draft);

  // Focusing on mount does not fight useFocusTrap: that focuses once, when the *sheet* opens,
  // and this runs when the tab is switched to.
  useEffect(() => {
    box.current?.focus();
  }, [path]);

  // Ask again every time the tab is opened, so "sign in, then try again" has something on the
  // other side of it.
  useEffect(() => {
    send({ kind: "probeAgent", provider });
  }, [provider]); // eslint-disable-line react-hooks/exhaustive-deps

  // Follow the answer as it is written, but only while already at the bottom — yanking the
  // view back down while someone is reading something further up is worse than not following.
  useEffect(() => {
    const el = log.current;
    if (!el) return;
    if (el.scrollHeight - el.scrollTop - el.clientHeight < 120) el.scrollTop = el.scrollHeight;
  });

  const sendDraft = () => {
    send({ kind: "sendAgent", path, prompt: draft });
    drafts.setDraft(path, "");
  };

  // Escape belongs to whoever has something to lose by it. Streaming means stop the turn; a
  // half-typed message means clear it; only when there is neither does it reach the sheet's
  // own handler and close the popup.
  //
  // It is the **native** event that has to be stopped, not React's synthetic one. The sheet
  // listens on `document`, whereas React dispatches from its root container further down.
  const onKeyDown = (e: React.KeyboardEvent) => {
    if (
      e.key === "Escape" &&
      !e.altKey &&
      !e.ctrlKey &&
      !e.metaKey &&
      !e.shiftKey &&
      !e.nativeEvent.isComposing &&
      e.nativeEvent.keyCode !== 229 &&
      !e.repeat &&
      (streaming || draft !== "")
    ) {
      e.nativeEvent.stopPropagation();
      if (streaming) send({ kind: "stopAgent", path });
      else drafts.setDraft(path, "");
      return;
    }
    // Ctrl+Enter sends, plain Enter is a newline — messages have paragraphs. isComposing is what
    // stops a CJK input method's candidate confirmation from sending half a sentence.
    // A turn is refused while another streams, so the draft waits for it.
    if (matchesAccelShortcut(e.nativeEvent, "Enter") && draft.trim() !== "" && !streaming) {
      e.preventDefault();
      sendDraft();
    }
  };

  const shell = (children: React.ReactNode) => (
    <AgentShell pane={pane} send={send}>
      {children}
      {config !== null ? (
        <AgentConfigDialog key={config.provider} config={config} send={send} />
      ) : null}
    </AgentShell>
  );

  if (problem !== null) {
    const { fix } = problem;
    const action =
      fix === null ? undefined : (
        <button
          type="button"
          className="btn"
          onClick={() => {
            if (fix.kind === "chooseExecutable") {
              void pickAgentExe(pane.label).then((exe) => {
                if (exe) send({ kind: "setAgentExe", provider, path: exe });
              });
            } else if (fix.kind === "copyCommand") void copyToClipboard(fix.command);
            else send({ kind: "configureAgent", provider });
          }}
        >
          {fix.label}
        </button>
      );
    return shell(
      <Placeholder
        icon={<TriangleAlert size={22} />}
        title={problem.title}
        description={problem.message}
        action={action}
      />,
    );
  }

  return shell(
    <>
      <div className="pane-scroll" ref={log}>
        {blocks.length > 0 ? (
          <div className="agent-log">
            {blocks.map((block, i) => (
              <Transcript key={i} block={block} />
            ))}
          </div>
        ) : null}
      </div>

      <div className="composer-box">
        <div className="composer-field">
          <textarea
            ref={box}
            className="composer-input agent-input"
            aria-label={composer.label}
            placeholder={composer.placeholder}
            rows={1}
            value={draft}
            onChange={(e) => drafts.setDraft(path, e.target.value)}
            onKeyDown={onKeyDown}
          />
          <div className="composer-send">
            {streaming ? <span className="spin">◌</span> : null}
            {streaming ? (
              <button
                type="button"
                className="btn btn-pill"
                title={composer.stopTitle}
                onClick={() => send({ kind: "stopAgent", path })}
              >
                Stop
              </button>
            ) : (
              <button
                type="button"
                className="btn btn-pill btn-primary"
                title={composer.sendTitle}
                disabled={draft.trim() === ""}
                onClick={sendDraft}
              >
                Send
              </button>
            )}
          </div>
        </div>
      </div>
    </>,
  );
}
