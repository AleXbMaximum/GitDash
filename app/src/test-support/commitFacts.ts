import type { CommitFacts, Confirm } from "@/client/generated/host/commands";

const confirm = (over: Partial<Confirm> = {}): Confirm => ({
  title: "Amend abcdef0 on main?",
  message: "The last commit is replaced.",
  label: "Amend",
  danger: false,
  ...over,
});

/** As Rust words the commit box for a repository with a tip and something to commit. */
export function commitFacts(over: Partial<CommitFacts> = {}): CommitFacts {
  return {
    blocked: null,
    messageFirst: "Write a commit message",
    readyHelp:
      "Commit staged changes on main if there are any; otherwise stage and commit all changes",
    readyNote: "New files are included only when nothing is staged.",
    moreHelp: "More ways to commit",
    allHelp: "git add -A first, then commit — every change, including New files",
    amendHelp: "Replace the last commit instead of adding a new one",
    signoffHelp: "Append a Signed-off-by trailer to every commit made here",
    undoHelp: "Move the branch back one commit; its changes return to the index",
    amend: { keepsMessage: confirm(), replacesMessage: confirm({ message: "New message." }) },
    undo: {
      parent: "1234567890",
      confirm: confirm({ title: "Undo last commit on main?", label: "Undo commit" }),
    },
    ...over,
  };
}
