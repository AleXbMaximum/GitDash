import { useState } from "react";
import type { ClientView } from "@/entities/client/model/ClientView";
import { PhraseText } from "@/entities/client/ui/PhraseText";
import { DialogShell, useDialogKeyboardOwnership } from "@/shared/ui/dialog/Dialog";

/**
 * Sign one account in to GitDash's own credential store, as Rust describes it.
 *
 * A pasted token lives in this component only while it is typed. Sending it clears the field
 * either way, so a rejected token does not stay in the WebView for the life of the dialog.
 */
export function CredentialSignInDialog({ client }: { client: ClientView }) {
  const view = client.signIn!;
  const [token, setToken] = useState("");
  const [clientId, setClientId] = useState<string | null>(null);
  const close = () => client.send({ kind: "closeSignIn" });
  useDialogKeyboardOwnership(close);

  const submitToken = () => {
    if (!token.trim()) return;
    client.send({ kind: "saveToken", token });
    setToken("");
  };
  const registration = view.registration;
  // Until the user edits it, the field shows the identifier Rust has configured.
  const shownClientId = clientId ?? registration?.initial ?? "";
  const saveClientId = () => {
    if (!shownClientId.trim()) return;
    client.send({ kind: "saveClientRegistration", registration: shownClientId });
  };

  return (
    <DialogShell
      title={view.title}
      onDismiss={close}
      dismissOnBackdrop={view.dismissOnBackdrop}
      className="dialog-credential-sign-in"
    >
      {view.done !== null ? (
        <>
          <p>{view.done}</p>
          <div className="dialog-actions">
            <button type="button" className="primary" onClick={close}>
              Close
            </button>
          </div>
        </>
      ) : (
        <>
          <p className="dialog-lede">{view.lede}</p>

          {view.waiting ? (
            <section className="credential-device-code">
              <p>
                {view.waiting.prompt}{" "}
                <button
                  type="button"
                  className="linklike"
                  onClick={() => client.send({ kind: "openVerificationPage" })}
                >
                  {view.waiting.verificationUri}
                </button>
              </p>
              <p className="credential-user-code">{view.waiting.userCode}</p>
              <p className="dialog-note">{view.waiting.note}</p>
            </section>
          ) : view.browser ? (
            <div className="dialog-actions">
              <button
                type="button"
                className="primary"
                disabled={!view.browser.enabled}
                onClick={() => client.send({ kind: "startBrowserSignIn" })}
              >
                {view.browser.label}
              </button>
            </div>
          ) : null}

          {registration ? (
            <section className="credential-token-entry">
              <label htmlFor="credential-client">{registration.label}</label>
              <p className="dialog-note">
                <button
                  type="button"
                  className="linklike"
                  onClick={() => client.send({ kind: "openRegistrationPage" })}
                >
                  {registration.register}
                </button>{" "}
                <PhraseText phrase={registration.note} />
              </p>
              <input
                id="credential-client"
                type="text"
                autoComplete="off"
                spellCheck={false}
                value={shownClientId}
                placeholder={registration.placeholder}
                disabled={registration.saving}
                onChange={(event) => setClientId(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === "Enter") {
                    event.preventDefault();
                    saveClientId();
                  }
                }}
              />
              <button
                type="button"
                disabled={!shownClientId.trim() || registration.saving}
                onClick={saveClientId}
              >
                {registration.save}
              </button>
            </section>
          ) : null}

          {view.token ? (
            <section className="credential-token-entry">
              <label htmlFor="credential-token">{view.token.label}</label>
              {view.token.create ? (
                <button
                  type="button"
                  className="primary"
                  onClick={() => client.send({ kind: "openTokenPage" })}
                >
                  {view.token.create}
                </button>
              ) : null}
              <input
                id="credential-token"
                type="password"
                autoComplete="off"
                spellCheck={false}
                value={token}
                placeholder={view.token.placeholder}
                disabled={view.token.verifying}
                onChange={(event) => setToken(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === "Enter") {
                    event.preventDefault();
                    submitToken();
                  }
                }}
              />
              <p className="dialog-note">
                <PhraseText phrase={view.token.note} />
              </p>
            </section>
          ) : null}

          {view.error !== null ? (
            <p className="dialog-error" role="alert">
              {view.error}
            </p>
          ) : null}

          <div className="dialog-actions">
            <button type="button" onClick={close}>
              Cancel
            </button>
            {view.token ? (
              <button
                type="button"
                className="primary"
                disabled={!token.trim() || view.token.verifying}
                onClick={submitToken}
              >
                {view.token.save}
              </button>
            ) : null}
          </div>
        </>
      )}
    </DialogShell>
  );
}
