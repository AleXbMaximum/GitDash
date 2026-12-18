// The durable receipt shown where an operation reports what happened.
//
// Most surfaces keep the compact status mark and message on one line. A dense two-line owner,
// such as the repository list, may place the mark in its status line and render only the
// message below it. The engine's own words and modelled guidance still need a separate reading
// surface when they are present.
//
// So the label becomes pressable exactly when pressing it yields something. That is the
// graph's inert-row rule read forwards: cursor, hover and role appear only on a receipt
// with more to say, and a plain "pulled 1 commit" stays the inert span it always was. What
// opens is a reading surface — it explains, and any act it offers is a door back to the
// confirmation that owns that act.

import { useState } from "react";
import type { Receipt, ReceiptAct } from "@/client/generated/host/commands";
import { DialogShell, useDialogKeyboardOwnership } from "@/shared/ui/dialog/Dialog";

const GLYPHS = { ok: "✓", neutral: "=", warning: "!", failed: "×" } as const;

/** The compact visual status, exported so a two-line owner can place it above the message. */
export function ResultStatusMark({ result }: { result: Receipt }) {
  return (
    <span className={`result-status-mark result-${result.tone}`} aria-hidden="true">
      <span className="result-glyph">{GLYPHS[result.tone]}</span>
    </span>
  );
}

export function ResultLabel({
  result,
  acts,
  showStatus = true,
}: {
  result: Receipt;
  /// The doors this surface can open, by name. A reason whose act is not in here shows no
  /// button — the table names acts, and this says which of them the surface can honour, so
  /// a suggestion the surface cannot carry out never reaches the screen as one.
  acts?: Partial<Record<ReceiptAct, () => void>>;
  /// A two-line owner may render ResultStatusMark in its first line and the message here.
  /// Inline callers keep the established status-plus-message label by default.
  showStatus?: boolean;
}) {
  const kind = result.tone;
  // The result as it was when the dialog opened, not as the store holds it now. Receipts
  // are swept after a minute — and only the ok-toned ones are, which is exactly the case
  // that carries a transcript, since a successful push is where the server's reply lands.
  // Read from the store each frame, the sweep would unmount the dialog under a reader.
  const [reading, setReading] = useState<Receipt | null>(null);
  const more = Boolean(result.gitSays || result.advice);

  if (!more) {
    return (
      <span className={`result result-${kind}`} title={result.help}>
        {showStatus ? <span className="result-glyph">{GLYPHS[kind]}</span> : null}
        <span className="result-text">{result.message}</span>
      </span>
    );
  }

  return (
    <>
      <button
        type="button"
        className={`result result-${kind} result-more`}
        title={result.help}
        onClick={(e) => {
          e.stopPropagation();
          setReading(result);
        }}
      >
        {showStatus ? <span className="result-glyph">{GLYPHS[kind]}</span> : null}
        <span className="result-text">{result.message}</span>
        <span className="result-hint" aria-hidden>
          ⋯
        </span>
      </button>
      {reading ? (
        <ReceiptDialog result={reading} acts={acts} onClose={() => setReading(null)} />
      ) : null}
    </>
  );
}

function ReceiptDialog({
  result,
  acts,
  onClose,
}: {
  result: Receipt;
  acts?: Partial<Record<ReceiptAct, () => void>>;
  onClose: () => void;
}) {
  const suggested = result.act;
  // The act appears only when this surface declared it. Otherwise the popover explains and
  // the reader acts where the act lives, which is better than a primary button that does
  // nothing when pressed.
  const run = suggested && acts?.[suggested.act];
  useDialogKeyboardOwnership(onClose);

  return (
    <DialogShell title={result.message} className="receipt" onDismiss={onClose}>
      {result.advice ? <div className="receipt-advice">{result.advice}</div> : null}
      {result.gitSays ? (
        <>
          <div className="receipt-label">What git said</div>
          <pre className="receipt-transcript">{result.gitSays}</pre>
        </>
      ) : null}
      <div className="dialog-actions">
        <button type="button" className="btn" onClick={onClose}>
          Close
        </button>
        {suggested && run ? (
          <button
            type="button"
            className="btn btn-primary"
            onClick={() => {
              onClose();
              run();
            }}
          >
            {suggested.label}
          </button>
        ) : null}
      </div>
    </DialogShell>
  );
}
