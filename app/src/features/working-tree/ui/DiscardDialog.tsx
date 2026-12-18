import type { DiscardDialog as DiscardDialogView } from "@/client/generated/host/commands";
import { DiscardRecoveryDetails } from "@/features/working-tree/ui/DiscardRecoveryDetails";
import {
  ConfirmDialog,
  DialogShell,
  useDialogKeyboardOwnership,
} from "@/shared/ui/dialog/Dialog";

/** A discard, Undo or Forget dialog as Rust words it. Actions are answered by their place. */
export function DiscardDialog({
  view,
  ready,
  onAnswer,
  onDismiss,
}: {
  view: DiscardDialogView;
  /** Nothing else is running, so an action may start. */
  ready: boolean;
  onAnswer: (choice: number) => void;
  onDismiss: () => void;
}) {
  if (view.progress) return <DiscardProgressDialog view={view} />;
  return (
    <ConfirmDialog
      title={view.title}
      message={<DiscardBody view={view} />}
      actions={view.actions.map(({ label, danger }, choice) => ({
        label,
        danger,
        disabled: !ready,
        onConfirm: () => onAnswer(choice),
      }))}
      dismissLabel={view.dismiss}
      // A destructive confirmation never takes focus from Cancel, and Undo keeps the same rhythm,
      // so neither starts from a reflexive Enter.
      autoFocusAction={false}
      onDismiss={onDismiss}
    />
  );
}

/** The work runs whatever the dialog does, so it cannot be closed. */
function DiscardProgressDialog({ view }: { view: DiscardDialogView }) {
  const holdOpen = () => {};
  useDialogKeyboardOwnership(holdOpen);
  return (
    <DialogShell title={view.title} onDismiss={holdOpen} dismissOnBackdrop={false}>
      <div className="discard-progress" role="status" tabIndex={0}>
        <span className="spin" aria-hidden="true">
          ◌
        </span>
        <span>{view.message}</span>
      </div>
    </DialogShell>
  );
}

function DiscardBody({ view }: { view: DiscardDialogView }) {
  return (
    <div className="discard-operation">
      {view.message !== null ? <p>{view.message}</p> : null}
      {view.recovery ? <DiscardRecoveryDetails recovery={view.recovery} /> : null}
      {view.summary !== null ? <p className="discard-operation-summary">{view.summary}</p> : null}
      {view.paths.length > 0 ? (
        <ul className="discard-operation-paths" aria-label={view.pathsLabel}>
          {view.paths.map((line, index) => (
            <li key={`${index}:${line.path}`}>
              <code>{line.path}</code>
              <span>{line.disposition}</span>
            </li>
          ))}
        </ul>
      ) : null}
      {view.safety !== null ? <p className="discard-operation-safety">{view.safety}</p> : null}
      {view.recoveryId !== null ? (
        <p>
          Recovery: <code>{view.recoveryId}</code>
        </p>
      ) : null}
      {view.warnings.map((warning, index) => (
        <p className="discard-operation-warning" key={index}>
          {warning}
        </p>
      ))}
    </div>
  );
}
