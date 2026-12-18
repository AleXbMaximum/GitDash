/**
 * What is typed into each repository's Agent tab and not sent yet. It stays when the tab is
 * switched away from; it is drawing state, so Rust never sees it until it is sent.
 */
export class AgentDrafts {
  private readonly drafts = new Map<string, string>();

  constructor(private readonly changed: () => void) {}

  draft(path: string): string {
    return this.drafts.get(path) ?? "";
  }

  setDraft(path: string, text: string): void {
    if (text === "") this.drafts.delete(path);
    else this.drafts.set(path, text);
    this.changed();
  }
}
