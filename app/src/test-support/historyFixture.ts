import type { DrawnRow, HistoryView, RefBadge } from "@/client/generated/host/commands";
import type { CommitGraph } from "@/entities/client/model/ClientView";

export const badge = (name: string, kind: RefBadge["kind"], current = false): RefBadge => ({
  name,
  label: name.startsWith("tag: ") ? name.slice(5) : name,
  kind,
  current,
});

export function drawnRow(index: number, over: Partial<DrawnRow> = {}): DrawnRow {
  const sha = `${index}`.padStart(40, "0");
  return {
    sha,
    short: sha.slice(0, 7),
    subject: `commit ${index}`,
    author: "GitDash Test",
    time: "",
    timeHint: "",
    head: index === 0,
    lane: { lane: 0, color: 0 },
    through: [],
    froms: [],
    tos: [],
    refs: [],
    moreRefs: [],
    moreHint: "",
    ...over,
  };
}

export function commitGraph(rows: DrawnRow[]): CommitGraph {
  return {
    opening: 1,
    rows,
    lanes: 2,
    pinned: null,
    words: {
      whole: "",
      partial: "",
      pinned: "",
      empty: "No commits yet",
      reading: "",
      loadAllHint: "",
    },
  };
}

export function historyView(expanded: string | null, loading = false): HistoryView {
  return {
    opening: 1,
    expanded,
    commit: null,
    loading,
    loadingWords: "Loading commit…",
    unreadable: "Couldn't read this commit",
    menu: null,
    recovery: null,
  };
}
