import { useEffect, useRef, useState } from "react";
import type {
  CloneTransport,
  PublishField,
  PublishProjectView,
  RepositoryVisibility,
} from "@/client/generated/host/commands";
import type { ClientView } from "@/entities/client/model/ClientView";
import { PhraseText } from "@/entities/client/ui/PhraseText";
import { DialogShell, useDialogKeyboardOwnership } from "@/shared/ui/dialog/Dialog";

/** The Publish local project wizard. Its draft is Rust's and outlives this dialog. */
export function PublishProjectDialog({
  client,
  onDismiss,
}: {
  client: ClientView;
  onDismiss: () => void;
}) {
  const view = client.publishProject;
  const close = () => {
    if (!view.busy) onDismiss();
  };
  useDialogKeyboardOwnership(close);
  const { target, configure } = view;

  return (
    <DialogShell
      title={view.title}
      className="publish-project-dialog"
      dismissOnBackdrop={!view.busy}
      onDismiss={close}
    >
      <div className="publish-project-body">
        {target ? (
          <dl className="publish-project-summary">
            <div>
              <dt>Path</dt>
              <dd title={target.path}>{target.path}</dd>
            </div>
            <div>
              <dt>Branch</dt>
              <dd>{target.branch}</dd>
            </div>
            <div>
              <dt>HEAD</dt>
              <dd>
                <code>{target.headOid}</code>
              </dd>
            </div>
            <div>
              <dt>Remote name</dt>
              <dd>
                <code>{view.remoteName}</code>
              </dd>
            </div>
          </dl>
        ) : view.chooser ? (
          <label className="publish-project-field">
            <span>Local repository</span>
            <select
              autoFocus
              value=""
              onChange={(event) =>
                client.send({ kind: "choosePublishRepository", path: event.target.value })
              }
            >
              <option value="" disabled>
                {view.chooser.placeholder}
              </option>
              {view.chooser.choices.map((choice) => (
                <option key={choice.path} value={choice.path}>
                  {choice.label}
                </option>
              ))}
            </select>
          </label>
        ) : null}

        {view.chooser?.empty ? <p className="publish-project-note">{view.chooser.empty}</p> : null}

        {configure ? (
          <>
            <fieldset className="publish-project-method">
              <legend>Remote destination</legend>
              <label>
                <input
                  type="radio"
                  name="publish-project-destination"
                  checked={configure.destination === "providedRemoteUrl"}
                  disabled={view.busy}
                  onChange={() =>
                    client.send({ kind: "setPublishDestination", destination: "providedRemoteUrl" })
                  }
                />
                Empty remote URL
              </label>
              <label>
                <input
                  type="radio"
                  name="publish-project-destination"
                  checked={configure.destination === "githubCli"}
                  disabled={view.busy}
                  onChange={() =>
                    client.send({ kind: "setPublishDestination", destination: "githubCli" })
                  }
                />
                <PhraseText phrase={configure.githubChoice} />
              </label>
            </fieldset>

            {configure.destination === "providedRemoteUrl" ? (
              <label className="publish-project-field">
                <span>{configure.remoteUrl.label}</span>
                <TextField
                  client={client}
                  field="remoteUrl"
                  value={configure.remoteUrl.value}
                  autoFocus
                  disabled={view.busy}
                  placeholder={configure.remoteUrl.placeholder}
                />
                <small>{configure.remoteUrl.help}</small>
              </label>
            ) : (
              <GitHubFields client={client} view={view} />
            )}
          </>
        ) : null}

        {view.progress ? (
          <div className="publish-project-progress" role="status">
            <span className="spin">◌</span>
            {view.progress}
          </div>
        ) : null}

        {view.hosted ? (
          <div className="publish-project-receipt">
            <strong>{view.hosted.heading}</strong>
            <span>{view.hosted.location}</span>
            <code>{view.hosted.remoteUrl}</code>
            <span>{view.hosted.visibility}</span>
          </div>
        ) : null}

        {view.issue ? (
          <div className="publish-project-error" role="alert">
            <strong>{view.issue.heading}</strong> {view.issue.message}
            {view.issue.inspect ? (
              <>
                <br />
                Inspect: <code>{view.issue.inspect}</code>
              </>
            ) : null}
            <br />
            {view.issue.advice}
          </div>
        ) : null}
        {view.error ? (
          <p className="publish-project-error" role="alert">
            {view.error}
          </p>
        ) : null}
        {view.warning ? <p className="publish-project-note">{view.warning}</p> : null}

        {view.success ? (
          <p className="publish-project-success" role="status">
            {view.success}
          </p>
        ) : null}
      </div>

      <div className="dialog-actions">
        <button type="button" className="btn" disabled={view.busy} onClick={close}>
          {view.dismiss}
        </button>
        {view.actions.map(({ act, label, primary, enabled }) => (
          <button
            key={act}
            type="button"
            className={primary ? "btn btn-primary" : "btn"}
            disabled={!enabled}
            onClick={() => client.send({ kind: "pressPublishAction", act })}
          >
            {label}
          </button>
        ))}
      </div>
    </DialogShell>
  );
}

function GitHubFields({ client, view }: { client: ClientView; view: PublishProjectView }) {
  const github = view.configure!.github;
  const { busy } = view;
  return (
    <div className="publish-project-grid">
      <label className="publish-project-field">
        <span>GitHub host</span>
        <TextField client={client} field="host" value={github.host} disabled={busy} />
      </label>
      <label className="publish-project-field">
        <span>Owner or organization</span>
        <TextField client={client} field="owner" value={github.owner} disabled={busy} />
      </label>
      <label className="publish-project-field">
        <span>Repository name</span>
        <TextField client={client} field="name" value={github.name} disabled={busy} />
      </label>
      <label className="publish-project-field publish-project-field-wide">
        <span>Description (optional)</span>
        <TextField client={client} field="description" value={github.description} disabled={busy} />
      </label>
      <label className="publish-project-field">
        <span>Visibility</span>
        <select
          disabled={busy}
          value={github.visibility}
          onChange={(event) =>
            client.send({
              kind: "setPublishVisibility",
              visibility: event.target.value as RepositoryVisibility,
            })
          }
        >
          <option value="private">Private</option>
          <option value="public">Public</option>
        </select>
      </label>
      <label className="publish-project-field">
        <span>Clone transport</span>
        <select
          disabled={busy}
          value={github.transport}
          onChange={(event) =>
            client.send({
              kind: "setPublishTransport",
              transport: event.target.value as CloneTransport,
            })
          }
        >
          <option value="ssh">SSH</option>
          <option value="https">HTTPS</option>
        </select>
      </label>
      <div className="publish-project-provider publish-project-field-wide">
        <button
          type="button"
          className="btn btn-small"
          disabled={!github.check.enabled}
          onClick={() => client.send({ kind: "checkPublishAccount" })}
        >
          {github.check.label}
        </button>
        {github.probe ? (
          <span className={github.probe.ok ? "publish-project-ok" : "publish-project-error"}>
            {github.probe.text}
          </span>
        ) : null}
      </div>
      <p className="publish-project-note publish-project-field-wide">
        <PhraseText phrase={github.note} />
      </p>
    </div>
  );
}

/**
 * A line typed into the draft. What is typed shows at once; Rust's copy arrives a moment later,
 * and only one that was not typed here (a check of the account that fills in the owner) replaces
 * the text.
 */
function TextField({
  client,
  field,
  value,
  autoFocus,
  disabled,
  placeholder,
}: {
  client: ClientView;
  field: PublishField;
  value: string;
  autoFocus?: boolean;
  disabled: boolean;
  placeholder?: string;
}) {
  const [text, setText] = useState(value);
  const unanswered = useRef<string[]>([]);

  useEffect(() => {
    const answered = unanswered.current.indexOf(value);
    unanswered.current.splice(0, answered + 1);
    if (answered < 0) setText(value);
  }, [value]);

  return (
    <input
      autoFocus={autoFocus}
      disabled={disabled}
      placeholder={placeholder}
      value={text}
      onChange={(event) => {
        const next = event.target.value;
        unanswered.current.push(next);
        setText(next);
        client.send({ kind: "setPublishText", field, value: next });
      }}
    />
  );
}
