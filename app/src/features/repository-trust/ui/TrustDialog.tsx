import type { TrustQuestion } from "@/client/generated/host/commands";
import { PhraseText } from "@/entities/client/ui/PhraseText";
import { ConfirmDialog } from "@/shared/ui/dialog/Dialog";

export function TrustDialog({
  question,
  ready,
  onTrust,
  onDismiss,
}: {
  question: TrustQuestion;
  ready: boolean;
  onTrust: () => void;
  onDismiss: () => void;
}) {
  const { title, refusal, grant, error, action, dismiss } = question;
  return (
    <ConfirmDialog
      title={title}
      message={
        <div className="trust-plan">
          <p>
            <PhraseText phrase={refusal} />
          </p>
          {grant ? (
            <>
              <p>
                <PhraseText phrase={grant.reach} />
              </p>
              <pre className="trust-command">{grant.command}</pre>
              <p className="trust-undo">
                <PhraseText phrase={grant.undo} />
              </p>
            </>
          ) : (
            <p className="trust-error">{error}</p>
          )}
        </div>
      }
      actions={action ? [{ label: action, disabled: !ready, onConfirm: onTrust }] : []}
      dismissLabel={dismiss}
      onDismiss={onDismiss}
    />
  );
}
