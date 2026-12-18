import { useRef } from "react";
import type { PlanView } from "@/client/generated/host/commands";
import type { ClientView } from "@/entities/client/model/ClientView";
import { GitLogDialog } from "@/features/git-log/ui/GitLogDialog";
import { PlanSummary } from "@/features/remote-sync/ui/PlanSummary";
import { PublishProjectDialog } from "@/features/repository-publishing/ui/PublishProjectDialog";
import { TrustDialog } from "@/features/repository-trust/ui/TrustDialog";
import { DiscardDialog } from "@/features/working-tree/ui/DiscardDialog";
import type { DashboardControllers } from "@/pages/repository-dashboard/model/DashboardControllers";
import { ConfirmDialog, PromptDialog } from "@/shared/ui/dialog/Dialog";

/** The one dialog that is open, if any, whoever wrote it. */
export function DashboardDialogs({ controllers }: { controllers: DashboardControllers }) {
  const { client } = controllers;
  const current = client.dialog;
  const dismiss = () => {
    if (current) client.send({ kind: "closeDialog", number: current.number, attempt: current.attempt });
  };

  return (
    <>
      <RustDialog key={client.dialog?.number} client={client} />

      {client.dialog?.content.kind === "publishProject" ? (
        <PublishProjectDialog client={client} onDismiss={dismiss} />
      ) : null}

    </>
  );
}

/** A dialog Rust wrote. It says the words; what an answer does is Rust's too. */
function RustDialog({ client }: { client: ClientView }) {
  // The opening that was answered. One that had to wait stays open, and is answered again.
  const answered = useRef<string | null>(null);
  const { dialog } = client;
  if (!dialog || dialog.content.kind === "publishProject") return null;
  const { number, attempt, content, countdown, ready } = dialog;
  const opening = `${number}/${attempt}`;

  const answer = (texts: string[], choice: number) => {
    answered.current = opening;
    client.send({ kind: "answerDialog", number, attempt, texts, choice });
  };
  // A dialog also reports its own closing after it was answered, and the answer has closed it.
  const dismiss = () => {
    if (answered.current !== opening) client.send({ kind: "closeDialog", number, attempt });
  };

  if (content.kind === "gitLog") {
    return (
      <GitLogDialog
        words={content.words}
        entries={client.engineLog}
        tracing={client.gitTracing}
        send={(intent) => client.send(intent)}
        onDismiss={dismiss}
      />
    );
  }
  if (content.kind === "trust") {
    return (
      <TrustDialog
        question={content.question}
        ready={ready}
        onTrust={() => answer([], 0)}
        onDismiss={dismiss}
      />
    );
  }
  if (content.kind === "prompt") {
    const { title, message, fields, actions } = content.prompt;
    return (
      <PromptDialog
        defaultChoice={dialog.defaultChoice}
        key={number}
        title={title}
        message={message}
        fields={fields}
        actions={actions.map((action, choice) => ({
          ...action,
          onConfirm: (values) => answer(values, choice),
        }))}
        disabled={!ready}
        onDismiss={dismiss}
      />
    );
  }
  if (content.kind === "discard") {
    return (
      <DiscardDialog
        view={content.dialog}
        ready={ready}
        onAnswer={(choice) => answer([], choice)}
        onDismiss={dismiss}
      />
    );
  }
  const asked = content.kind === "plan" ? confirmationOf(content.plan) : content.confirmation;
  return (
    <ConfirmDialog
      className={content.kind === "plan" ? "dialog-plan" : undefined}
      title={asked.title}
      message={asked.message}
      actions={asked.actions.map(({ label, danger }, choice) => ({
        label,
        danger,
        disabled: !ready,
        onConfirm: () => answer([], choice),
      }))}
      dismissLabel={asked.dismiss}
      defaultChoice={dialog.defaultChoice}
      countdown={countdown}
      countdownIdentity={opening}
      onDismiss={dismiss}
    />
  );
}

const confirmationOf = (plan: PlanView) => ({
  title: plan.title,
  message: <PlanSummary plan={plan} />,
  actions: plan.action === null ? [] : [{ label: plan.action, danger: false }],
  noDefault: false,
  dismiss: plan.dismiss,
});
