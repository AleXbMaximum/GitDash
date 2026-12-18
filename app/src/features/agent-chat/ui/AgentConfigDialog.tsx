// Where a direct endpoint gets its address, its model and its key.
//
// What the fields hold is this dialog's own until Save or List models sends it; everything else
// it shows, the model list and the endpoint's answer included, comes from the Rust client.
//
// **The key leaves and does not come back.** The field is a password field, it is cleared the
// moment it is sent, and the client keeps only whether one is stored. So the placeholder says
// which of those two states it is in rather than showing a masked value.

import { useEffect, useRef, useState } from "react";
import type { AgentConfig, Intent } from "@/client/generated/host/commands";
import { DialogShell, useDialogKeyboardOwnership } from "@/shared/ui/dialog/Dialog";

export function AgentConfigDialog({
  config,
  send,
}: {
  config: AgentConfig;
  send: (intent: Intent) => void;
}) {
  const { provider, address } = config;
  const [baseUrl, setBaseUrl] = useState(address.kind === "editable" ? address.value : "");
  const [model, setModel] = useState(config.model);
  const [key, setKey] = useState("");
  const first = useRef<HTMLInputElement>(null);
  const close = () => send({ kind: "closeAgentConfig" });
  useDialogKeyboardOwnership(close);

  useEffect(() => {
    first.current?.focus();
  }, []);

  // An untouched key field is not an instruction to clear the key — only an emptied one is,
  // and the two are told apart by whether anything was typed at all.
  const typed = () => {
    const sent = key === "" ? null : key;
    setKey("");
    return { provider, baseUrl, model, key: sent };
  };

  return (
    // The backdrop deliberately does not close this one: it holds a password field, and a
    // stray click on the scrim should not throw away a key half-typed.
    <DialogShell title={config.title} onDismiss={close} dismissOnBackdrop={false}>
      {address.kind === "editable" ? (
        <label className="dialog-field">
          <span className="dialog-field-name">Address</span>
          <input
            ref={first}
            type="text"
            className="dialog-input"
            placeholder={address.placeholder}
            value={baseUrl}
            onChange={(e) => setBaseUrl(e.target.value)}
          />
        </label>
      ) : address.kind === "fixed" ? (
        <div className="dialog-field">
          <span className="dialog-field-name">Address</span>
          <span className="dialog-field-fixed">{address.origin}</span>
        </div>
      ) : null}

      <label className="dialog-field">
        <span className="dialog-field-name">Model</span>
        <input
          ref={address.kind === "editable" ? undefined : first}
          type="text"
          className="dialog-input"
          list={`${provider}-models`}
          placeholder={config.modelPlaceholder}
          value={model}
          onChange={(e) => setModel(e.target.value)}
        />
        <datalist id={`${provider}-models`}>
          {config.models.map((m) => (
            <option key={m} value={m} />
          ))}
        </datalist>
      </label>

      <label className="dialog-field">
        <span className="dialog-field-name">API key</span>
        <input
          type="password"
          className="dialog-input"
          autoComplete="off"
          placeholder={config.keyPlaceholder}
          value={key}
          onChange={(e) => setKey(e.target.value)}
        />
      </label>

      <div className="dialog-message">{config.message}</div>

      <div className="dialog-actions">
        <button type="button" className="btn" onClick={close}>
          Cancel
        </button>
        <button
          type="button"
          className="btn"
          disabled={config.listing}
          onClick={() => send({ kind: "listAgentModels", ...typed() })}
        >
          {config.listLabel}
        </button>
        <button
          type="button"
          className="btn btn-primary"
          onClick={() => send({ kind: "saveAgentConfig", ...typed() })}
        >
          Save
        </button>
      </div>
    </DialogShell>
  );
}
