import type { ClientView } from "@/entities/client/model/ClientView";

/**
 * The text being typed into the open file, ahead of what Rust last sent back.
 *
 * Rust keeps the whole buffer and is told of every change, but does not echo it: a body of up
 * to a megabyte would otherwise cross twice per keystroke. So the page draws its own draft, and
 * takes Rust's text whenever Rust replaces it (a new `revision`), including on attaching after a
 * reload, when the draft starts empty and Rust's copy holds what was typed.
 */
export class FileDraft {
  private revision = -1;
  private text = "";

  constructor(private readonly changed: () => void) {}

  read(client: ClientView): string {
    const { revision, text } = client.fileText;
    if (revision !== this.revision) {
      this.revision = revision;
      this.text = text ?? "";
    }
    return this.text;
  }

  edit(client: ClientView, text: string): void {
    this.text = text;
    client.send({ kind: "editFile", revision: this.revision, text });
    this.changed();
  }
}
