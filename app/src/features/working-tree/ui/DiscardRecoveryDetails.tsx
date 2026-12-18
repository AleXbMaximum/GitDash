import type { RecoveryView } from "@/client/generated/host/commands";

export function DiscardRecoveryDetails({ recovery }: { recovery: RecoveryView }) {
  const created = recovery.createdAtMs === null ? null : new Date(recovery.createdAtMs);
  const validCreatedAt = created !== null && !Number.isNaN(created.getTime());
  return (
    <div className="discard-recovery-details">
      <div className="discard-recovery-metadata">
        <span>
          Recovery <code>{recovery.recoveryId}</code>
        </span>
        <span>
          Created{" "}
          <time dateTime={validCreatedAt ? created.toISOString() : undefined}>
            {validCreatedAt ? created.toLocaleString() : recovery.createdUnknown}
          </time>
        </span>
        <span>
          HEAD{" "}
          {recovery.head ? (
            <code title={recovery.head}>{recovery.headShort}</code>
          ) : (
            recovery.headMissing
          )}
        </span>
        <span
          className={recovery.sealed ? "discard-recovery-sealed" : "discard-recovery-unsealed"}
        >
          {recovery.seal}
        </span>
      </div>
      <ul className="discard-recovery-paths" aria-label="Discard recovery paths">
        {recovery.paths.map((path) => (
          <li key={path}>
            <code>{path}</code>
          </li>
        ))}
      </ul>
    </div>
  );
}
