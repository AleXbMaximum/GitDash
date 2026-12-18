import type { DiffPaneWords, DiffWords } from "@/client/generated/host/commands";

/** As Rust words a diff that has text to show (`gitdash_rules::change::diff::diff_words`). */
export const diffWords = (over: Partial<DiffWords> = {}): DiffWords => ({
  note: null,
  churn: "",
  cut: null,
  stagedHelp: null,
  ...over,
});

export const paneWords: DiffPaneWords = {
  failed: "Couldn't read the diff",
  noReason: "No reason was reported — try again.",
  clean: "The working tree is clean",
};
