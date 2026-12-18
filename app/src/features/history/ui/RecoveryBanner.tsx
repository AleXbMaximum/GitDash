// The banner above the detail sheet when a merge, rebase, cherry-pick, revert or `git am`
// is stopped part-way through, as Rust wrote it.
//
// A stopped operation persists beyond the receipt that first reported it, so the current
// sequencer state must remain visible whenever the repository is reopened.

import { AlertTriangle } from "lucide-react";
import type { DetailsAct, Recovery } from "@/client/generated/host/commands";

export function RecoveryBanner({
  recovery,
  act,
}: {
  recovery: Recovery | null;
  act: (act: DetailsAct) => void;
}) {
  if (recovery === null) return null;
  return (
    <div className="recovery">
      <AlertTriangle size={14} className="recovery-icon" />
      <span className="recovery-text">
        <b>{recovery.headline}</b> {recovery.detail}
      </span>
      <span className="spacer" />
      {recovery.buttons.map((button) => (
        <button
          key={button.step}
          type="button"
          className={`btn btn-pill${button.primary ? " btn-primary" : ""}${
            button.danger ? " btn-danger" : ""
          }`}
          disabled={!button.enabled}
          title={button.title}
          onClick={() => act({ kind: "askResume", step: button.step })}
        >
          {button.label}
        </button>
      ))}
    </div>
  );
}
