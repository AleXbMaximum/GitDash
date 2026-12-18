import type { ReactNode } from "react";
import type { AgentPane, Intent } from "@/client/generated/host/commands";
import { Menu, MenuDivider, MenuItem } from "@/shared/ui/menu/Menu";

/// The title bar is the same in every state, including the ones that cannot hold a
/// conversation — which agent this is, what it may do, and where it was found are exactly what
/// someone looking at "isn't installed" wants to see.
export function AgentShell({
  pane,
  send,
  children,
}: {
  pane: AgentPane;
  send: (intent: Intent) => void;
  children: ReactNode;
}) {
  const { path, picker, tiers, projectSettings, newConversation, version } = pane;
  return (
    <div className="pane">
      <div className="pane-title">
        <Menu
          className="pane-title-menu"
          title={picker.title}
          trigger={
            <>
              {pane.label}
              <span className="pane-title-caret">▾</span>
            </>
          }
          disabled={pane.streaming}
        >
          {picker.items.map((item) => (
            <MenuItem
              key={item.id}
              checked={item.checked}
              title={item.title ?? undefined}
              onClick={() => send({ kind: "setAgentProvider", path, provider: item.id })}
            >
              {item.label}
            </MenuItem>
          ))}
          <MenuDivider />
          {picker.configure !== null ? (
            <MenuItem onClick={() => send({ kind: "configureAgent", provider: pane.provider })}>
              {picker.configure}
            </MenuItem>
          ) : null}
          <MenuItem onClick={() => send({ kind: "addAgentEndpoint" })}>{picker.add}</MenuItem>
        </Menu>

        {tiers !== null ? (
          <div className="segmented" role="group" aria-label={tiers.label}>
            {tiers.choices.map((choice) => (
              <button
                key={choice.tier}
                type="button"
                className={choice.on ? "on" : ""}
                title={choice.help}
                // A tier that brings a shell asks first; Rust holds the grant until it is answered.
                onClick={() => send({ kind: "setAgentTier", path, tier: choice.tier })}
              >
                {choice.name}
              </button>
            ))}
          </div>
        ) : null}

        <span className="spacer" />

        {projectSettings !== null ? (
          <button
            type="button"
            className="link"
            title={projectSettings.title}
            onClick={() => send({ kind: "setAgentProjectSettings", path, on: !projectSettings.on })}
          >
            {projectSettings.label}
          </button>
        ) : null}

        <button
          type="button"
          className="link"
          disabled={!newConversation.enabled}
          title={newConversation.title}
          onClick={() => send({ kind: "newAgentConversation", path })}
        >
          New
        </button>
        {version !== null ? (
          <span className="pane-suffix" title={version.title}>
            {version.text}
          </span>
        ) : null}
      </div>
      {children}
    </div>
  );
}
