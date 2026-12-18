// The Terminal tab: either the user's own shell or a confirmed native agent CLI, in this
// repository, inside the window.
//
// **This pane owns its own DOM.** xterm.js writes into the div itself, which makes it the one
// place in this app where React is not the thing drawing. So the store is deliberately not
// involved: a terminal produces output faster than any state container should be asked to
// re-render, and routing bytes through `touch()` would re-derive the whole repository list
// on every keystroke of a `cargo build`. The session lives in the Rust host, keyed by
// repository path, and survives this component unmounting — switching tabs and coming back
// finds the same session where you left it.

import { useEffect, useRef, useState } from "react";
import { FitAddon } from "@xterm/addon-fit";
import { Terminal, type ITheme } from "@xterm/xterm";
import type { Intent, TerminalHandle, TerminalView } from "@/client/generated/host/commands";
import * as terminal from "@/client/terminal";

/// Read back out of the stylesheet rather than written twice. The terminal is drawn to a
/// canvas by xterm, so it cannot inherit anything — every colour has to be handed over as a
/// literal, and the only way for it to stay in step with the rest of the window is to ask the
/// window what it is currently using.
function themeFromCss(): ITheme {
  const css = getComputedStyle(document.documentElement);
  const v = (name: string, fallback: string) => css.getPropertyValue(name).trim() || fallback;
  return {
    background: v("--code-bg", "#111113"),
    foreground: v("--text-1", "#f0f0f2"),
    cursor: v("--accent", "#5b9dff"),
    selectionBackground: v("--accent-soft", "rgba(91,157,255,0.2)"),
  };
}

export function TerminalPane({
  view,
  send,
}: {
  view: TerminalView;
  send: (intent: Intent) => void;
}) {
  const host = useRef<HTMLDivElement>(null);
  const { path, wording } = view;
  const [handle, setHandle] = useState<TerminalHandle | null>(null);
  const [failed, setFailed] = useState(false);
  const [sessionExited, setSessionExited] = useState(false);

  useEffect(() => {
    const el = host.current;
    if (!el) return;

    const term = new Terminal({
      fontFamily: getComputedStyle(document.documentElement).getPropertyValue("--mono").trim(),
      fontSize: 12,
      theme: themeFromCss(),
      cursorBlink: true,
      // Enough to scroll back through a build, bounded so a runaway loop cannot grow the
      // renderer's memory without limit.
      scrollback: 5000,
      allowProposedApi: true,
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(el);
    fit.fit();

    let connected: TerminalHandle | null = null;
    let closed = false;
    let hostReportedExit = false;
    const onOutput = (text: string) => {
      if (closed) return;
      // The host sends one empty string when the session exits. Saying so beats a rectangle
      // that has silently stopped responding to typing.
      if (text === "") {
        hostReportedExit = true;
        setSessionExited(true);
        term.write(`\r\n\x1b[2m${wording.exitedLine}\x1b[0m\r\n`);
      } else term.write(text);
    };

    void terminal.open(path, term.cols, term.rows, view.nativeCli, onOutput, view.mount).then(
      (attachment) => {
        if (closed) { void terminal.detach(attachment); return; }
        connected = attachment;
        setHandle(attachment);
        if (!hostReportedExit) void terminal.resize(attachment, term.cols, term.rows);
      },
      (error: unknown) => {
        if (!closed && !hostReportedExit) {
          setFailed(true);
          const message = error instanceof Error ? error.message : String(error);
          term.write(`\r\n\x1b[31m${message}\x1b[0m\r\n`);
        }
      },
    );

    const typed = term.onData((data) => {
      if (!closed && connected && !hostReportedExit) void terminal.write(connected, data);
    });

    // Escape belongs to the shell, not to the popup.
    //
    // DetailSheet listens for keydown on `document` and closes the whole sheet on Escape,
    // which inside a terminal is the key vim is waiting for — without this, leaving insert
    // mode closes the window instead. Bubble phase on the host lets xterm consume the key at
    // its textarea first, then stops it before it reaches the document-owned Details sheet.
    //
    // Only unmodified Escape belongs to the shell.
    const guard = (e: KeyboardEvent) => {
      if (
        e.key === "Escape" &&
        !e.metaKey &&
        !e.ctrlKey &&
        !e.altKey &&
        !e.shiftKey &&
        !e.isComposing &&
        e.keyCode !== 229
      ) {
        e.stopPropagation();
      }
    };
    el.addEventListener("keydown", guard);

    // The pane is a flex child of a popup the user can resize, and xterm has no idea any of
    // that happened. Both ends have to be told: xterm so it reflows, and the pty so the shell
    // and anything full-screen inside it agree about the shape they are drawing into.
    const observer = new ResizeObserver(() => {
      fit.fit();
      if (!closed && connected && !hostReportedExit) void terminal.resize(connected, term.cols, term.rows);
    });
    observer.observe(el);

    term.focus();

    return () => {
      closed = true;
      if (connected) void terminal.detach(connected);
      observer.disconnect();
      el.removeEventListener("keydown", guard);
      typed.dispose();
      // The session is deliberately left running in the host — see the file header. It is
      // closed when the user asks, or when the application exits.
      term.dispose();
    };
    // The parent remounts this component for an explicit session change. Within one mount,
    // only a repository change should rebuild xterm; store updates do not redraw the session.
  }, [path, view.mount]); // eslint-disable-line react-hooks/exhaustive-deps

  return (
    <div className="pane">
      <div className="pane-title">
        <span className="pane-title-text">
          {sessionExited ? wording.exitedTitle : wording.title}
        </span>
        <span className="pane-suffix">{wording.suffix}</span>
        <span className="spacer" />
        {failed && (
          <button
            type="button"
            className="link"
            onClick={() => send({ kind: "retryTerminal", path, mount: view.mount })}
          >
            Retry
          </button>
        )}
        {failed && view.canReconnect && (
          <button
            type="button"
            className="link"
            onClick={() => send({ kind: "reconnectTerminal", path, mount: view.mount })}
          >
            Reconnect
          </button>
        )}
        <button
          disabled={!handle}
          type="button"
          className="link"
          title={wording.endTitle}
          onClick={() => handle && send({ kind: "endTerminalSession", handle, mount: view.mount })}
        >
          End session
        </button>
      </div>
      <div className="term-host" ref={host} />
    </div>
  );
}
