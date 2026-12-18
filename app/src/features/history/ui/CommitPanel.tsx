import { Folder } from "lucide-react";
import type { CommitView, HistoryView } from "@/client/generated/host/commands";

export function CommitPanel({ id, view }: { id: string; view: HistoryView | null }) {
  const detail = view?.commit ?? null;

  if (view === null || view.loading) {
    return (
      <div id={id} className="graph-panel graph-panel-note">
        <span className="spin">◌</span> {view?.loadingWords}
      </div>
    );
  }
  if (!detail) {
    return (
      <div id={id} className="graph-panel graph-panel-note">
        {view.unreadable}
      </div>
    );
  }

  return (
    <div id={id} className="graph-panel">
      <div className="graph-meta">
        <span className="graph-meta-key">Commit</span>
        <span className="graph-meta-mono">{detail.sha}</span>
        {detail.parents ? (
          <>
            <span className="graph-meta-key">Parents</span>
            <span className="graph-meta-mono">{detail.parents}</span>
          </>
        ) : null}
        <span className="graph-meta-key">Author</span>
        <span>{detail.author}</span>
        <span className="graph-meta-key">Date</span>
        <span>{detail.date}</span>
      </div>

      <div className="graph-message">{detail.message}</div>

      <div className="graph-files-title">
        <span className="pane-title-text">Files</span>
        <span className="pane-count">{detail.files.length}</span>
        {detail.churn ? <span className="pane-churn">{detail.churn}</span> : null}
      </div>
      <FileTree commit={detail} />
    </div>
  );
}

/// The same tree the change list draws, read-only and with churn instead of buttons
function FileTree({ commit }: { commit: CommitView }) {
  return commit.tree.map((line, index) => {
    const indent = { paddingLeft: 12 + line.depth * 14 };
    if (line.file === null) {
      return (
        <div key={index} className="change change-dir" style={indent}>
          <Folder size={12} className="change-dir-icon" />
          <span className="change-dir-name">{line.name}</span>
        </div>
      );
    }
    const file = commit.files[line.file]!;
    return (
      <div key={index} className="change graph-file" style={indent}>
        <span className={`change-code change-${file.tone}`}>{file.status}</span>
        <span className="change-file">
          <span className="change-name" title={file.file}>
            {line.name}
          </span>
          <span className="change-label">{file.label}</span>
        </span>
        <span className="graph-churn">{file.churn}</span>
      </div>
    );
  });
}
