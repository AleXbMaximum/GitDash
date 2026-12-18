import type { Shown } from "@/client/generated/host/commands";

export function Transcript({ block }: { block: Shown }) {
  switch (block.kind) {
    case "you":
      return <div className="agent-you">{block.text}</div>;
    case "agent":
      return <div className="agent-said">{block.text}</div>;
    case "thinking":
      return <div className="agent-thought">{block.text}</div>;
    case "tool":
      return (
        <div className="agent-step">
          <span className="agent-step-tool" title={block.name}>
            {block.verb}
          </span>
          <span className="agent-step-target" title={block.target}>
            {block.target}
          </span>
          <span className="spacer" />
          <span className={`agent-step-state agent-step-${block.state}`}>{block.stateWord}</span>
        </div>
      );
    case "note":
      return <div className="agent-note">{block.text}</div>;
    case "error":
      return <div className="agent-error">{block.text}</div>;
    case "foot":
      return <div className="agent-foot">{block.text}</div>;
  }
}
