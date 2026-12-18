import type { PlanView } from "@/client/generated/host/commands";
import { ResultLabel } from "@/entities/operation/ui/ResultLabel";

/** What a fetched Push or Sync plan looks like, as the body of its confirmation. */
export function PlanSummary({ plan }: { plan: PlanView }) {
  return (
    <>
      {plan.note ? <p className="plan-note">{plan.note}</p> : null}
      {/* Only the repositories scroll. The footnote below stays put, so a plan too long to
          fit ends at a boundary that looks like one rather than at whichever heading the cut
          happened to land on. */}
      <div className="plan-scroll">
        {plan.sections.map(({ heading, writes, entries }) => (
          <section
            key={heading ?? ""}
            className={`plan-section plan-section-${writes ? "write" : "blocked"}`}
          >
            {heading === null ? null : (
              <h3 className="plan-section-title">
                {heading}
                <span className="plan-count">{entries.length}</span>
              </h3>
            )}
            <ul className="plan-list">
              {entries.map(({ path, name, fact, detail, receipt }) => (
                <li key={path} className="plan-row">
                  <span className="plan-row-head">
                    <span className="plan-row-name">{name}</span>
                    <span className="plan-row-fact">{fact}</span>
                  </span>
                  <span className="plan-row-detail">
                    {receipt ? <ResultLabel result={receipt} /> : detail}
                  </span>
                </li>
              ))}
            </ul>
          </section>
        ))}
      </div>
      <p className="plan-foot">{plan.footnote}</p>
    </>
  );
}
