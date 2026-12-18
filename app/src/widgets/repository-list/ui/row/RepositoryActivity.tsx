// The invariant two-line operation area shared by every repository row.
//
// Status and last-commit age scan together above the operation message. Keeping the complete
// slot mounted when no receipt exists prevents clean, changed, skipped and child rows from
// assigning different horizontal positions to the same information.

import { Cloud } from "lucide-react";
import type { Receipt, ReceiptAct, Row } from "@/client/generated/host/commands";
import { ResultLabel, ResultStatusMark } from "@/entities/operation/ui/ResultLabel";
import { LastCommitTime } from "@/widgets/repository-list/ui/row/RowIndicators";

export function RepositoryActivity({
  row,
  result,
  acts,
}: {
  row: Row;
  result?: Receipt;
  acts?: Partial<Record<ReceiptAct, () => void>>;
}) {
  return (
    <div className="row-activity">
      <div className="row-activity-status">
        <span className="row-status-slot">
          {result ? <ResultStatusMark result={result} /> : null}
        </span>
        <LastCommitTime commit={row.lastCommit} />
      </div>
      <div className="row-result">
        {result ? (
          /* The status mark is already in the line above. The message keeps the receipt's
             title and optional reading dialog without repeating that mark. */
          <ResultLabel result={result} showStatus={false} acts={acts} />
        ) : row.remoteAge ? (
          <span className="row-remote-age" title={row.remoteAge.help}>
            <Cloud size={10} aria-hidden="true" />
            <span aria-hidden="true">{row.remoteAge.text}</span>
            <span className="sr-only">{row.remoteAge.help}</span>
          </span>
        ) : null}
      </div>
    </div>
  );
}
