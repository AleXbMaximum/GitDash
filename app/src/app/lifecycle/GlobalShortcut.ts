import * as hostWindow from "@/client/host/window";

export interface GlobalShortcutRuntime {
  /** The shortcut has just hidden the window or brought it back. */
  toggled(visible: boolean): void;
  /** How registering went: null when it worked. */
  report(error: string | null): void;
}

/** Keeps the shortcut that works from any app registered for as long as the user wants it. */
export class GlobalShortcut {
  private wanted: boolean | null = null;
  // One after another: an unregister that overtakes a later register would leave nothing.
  private last: Promise<void> = Promise.resolve();

  constructor(private readonly runtime: GlobalShortcutRuntime) {}

  follow(wanted: boolean): void {
    if (wanted === this.wanted) return;
    this.wanted = wanted;
    this.last = this.last.then(() => (wanted === this.wanted ? this.apply(wanted) : undefined));
  }

  private async apply(wanted: boolean): Promise<void> {
    try {
      // A registration outlives the page that made it, but its callback died with that page.
      await hostWindow.unregisterHotkey();
      if (!wanted) return;
      await hostWindow.registerHotkey((visible) => this.runtime.toggled(visible));
      this.runtime.report(null);
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      // Rust words the report as "could not be registered", which is untrue of taking it away.
      if (wanted) this.runtime.report(message);
      else console.error("The global shortcut could not be taken away:", message);
    }
  }
}
