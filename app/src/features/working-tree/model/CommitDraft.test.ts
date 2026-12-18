import { describe, expect, it, vi } from "vitest";
import { CommitDraft } from "@/features/working-tree/model/CommitDraft";

describe("the commit draft", () => {
  it("empties only when a commit succeeds or Details opens another repository", () => {
    const changed = vi.fn();
    const draft = new CommitDraft(changed);
    const steps: Array<[string, number | null, number, string]> = [
      ["the first reading keeps what was typed", 1, 4, "fix: x"],
      ["a refresh or a refused commit keeps it", 1, 4, "fix: x"],
      ["a commit Rust reports empties it", 1, 5, ""],
      ["typing again", 1, 5, "next"],
      ["another repository in Details empties it", 2, 5, ""],
    ];
    for (const [name, details, committed, expected] of steps) {
      if (name === "the first reading keeps what was typed") {
        draft.set("fix: x");
      }
      if (name === "typing again") draft.set("next");
      expect(draft.read(details, committed), name).toBe(expected);
    }
    expect(changed).toHaveBeenCalledTimes(2);
  });
});
