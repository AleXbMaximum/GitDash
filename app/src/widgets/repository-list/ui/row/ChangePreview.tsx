import { AlignLeft, File, TriangleAlert } from "lucide-react";
import type { ReactNode } from "react";
import type {
  ChangeCard,
  ChangeCategory,
  ChangedFile,
  DiffPreviewView,
} from "@/client/generated/host/commands";
import { DiffBody } from "@/entities/change/ui/DiffBody";
import { Badge } from "@/shared/ui/feedback/Feedback";

/** The file-count disclosure: the files a scan names behind its counts. */
export function ChangesPreview({ card }: { card: ChangeCard }) {
  return (
    <div className="change-preview">
      <PreviewTitle icon={<File size={13} />} title="Changes" count={card.count} />
      <div className="change-preview-scroll">
        {card.groups.map(({ category, title, total, files, more }) => (
          <section className="change-preview-group" key={category}>
            <div className="change-preview-group-title">
              <span>{title}</span>
              <span>{total}</span>
            </div>
            {files.map((file) => (
              <ChangeRow key={file.path} category={category} file={file} />
            ))}
            {more ? <div className="change-preview-more">{more}</div> : null}
          </section>
        ))}
      </div>
      {card.warning ? (
        <div className="change-preview-footer change-preview-error">{card.warning}</div>
      ) : null}
      {card.note ? <div className="change-preview-footer">{card.note}</div> : null}
    </div>
  );
}

/** Patch bodies arrive only after the line-count disclosure opens. */
export function ContentDiffPreview({ preview }: { preview: DiffPreviewView | undefined }) {
  if (preview === undefined || preview.phase === "loading") {
    return (
      <div className="change-preview">
        <PreviewTitle icon={<AlignLeft size={13} />} title="Content diff" loading />
        {preview !== undefined ? (
          <div className="change-preview-message">{preview.reading}</div>
        ) : null}
      </div>
    );
  }
  if (preview.phase === "error") {
    return (
      <div className="change-preview">
        <PreviewTitle icon={<TriangleAlert size={13} />} title="Content diff" />
        <div className="change-preview-message change-preview-error">{preview.message}</div>
      </div>
    );
  }

  return (
    <div className="change-preview">
      <PreviewTitle icon={<AlignLeft size={13} />} title="Content diff" count={preview.count} />
      <div className="change-preview-scroll">
        {preview.files.length === 0 ? (
          <div className="change-preview-message">{preview.none}</div>
        ) : (
          preview.files.map((file) => (
            <section
              className="change-preview-diff-file"
              key={`${file.staged ? "staged" : "work"}:${file.title}`}
            >
              <div className="change-preview-diff-header">
                <span className="change-preview-diff-name" title={file.title}>
                  {file.title}
                </span>
                {file.staged ? (
                  <Badge text="staged" color="green" title={file.words.stagedHelp ?? undefined} />
                ) : null}
                {file.words.churn ? (
                  <span className="change-preview-churn">{file.words.churn}</span>
                ) : null}
              </div>
              <DiffBody text={file.text} words={file.words} />
            </section>
          ))
        )}
      </div>
      {preview.footer ? <div className="change-preview-footer">{preview.footer}</div> : null}
    </div>
  );
}

function PreviewTitle({
  icon,
  title,
  count,
  loading = false,
}: {
  icon: ReactNode;
  title: string;
  count?: number;
  loading?: boolean;
}) {
  return (
    <div className="change-preview-title">
      {icon}
      <span>{title}</span>
      {count !== undefined ? <span className="change-preview-count">{count}</span> : null}
      {loading ? <span className="spin change-preview-loading">◌</span> : null}
    </div>
  );
}

function ChangeRow({ category, file }: { category: ChangeCategory; file: ChangedFile }) {
  return (
    <div className="change change-preview-file-row">
      <span className={`change-code change-${category}`}>{file.letter}</span>
      <span className="change-file">
        <span className="change-name" title={file.path}>
          {file.path}
        </span>
        <span className="change-label">{file.label}</span>
      </span>
    </div>
  );
}
