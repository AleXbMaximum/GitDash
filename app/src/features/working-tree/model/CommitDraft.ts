/**
 * The commit message being typed: a draft of this page's, which Rust never sees until Commit.
 *
 * It outlives the commit box, which is not drawn beneath Stash and Work trees. It empties when
 * Details opens another repository, and when Rust reports a commit made from Details succeeded.
 */
export class CommitDraft {
  private text = "";
  private seen = false;
  private details: number | null = null;
  private committed = 0;

  constructor(private readonly changed: () => void) {}

  /** The draft for this opening of Details, after the commits Rust has reported. */
  read(details: number | null, committed: number): string {
    // The first reading only learns where things stand: nothing happened to this draft yet.
    if (this.seen && (details !== this.details || committed !== this.committed)) this.text = "";
    this.seen = true;
    this.details = details;
    this.committed = committed;
    return this.text;
  }

  set(text: string): void {
    this.text = text;
    this.changed();
  }
}
