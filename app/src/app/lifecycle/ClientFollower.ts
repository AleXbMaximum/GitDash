import type { Change } from "@/client/generated/host/commands";

/** What the window itself has to hear about. */
export interface ClientFollowers {
  /** How many repositories have something new. */
  badgeChanged(count: number): void;
  shortcutWanted(on: boolean): void;
}

/** Turns patches into the events the window reacts to. */
export class ClientFollower {
  constructor(private readonly followers: ClientFollowers) {}

  patched(changes: readonly Change[]): void {
    for (const change of changes) {
      switch (change.kind) {
        case "remoteChecks":
          this.followers.badgeChanged(change.view.badge);
          break;
        case "window":
          this.followers.shortcutWanted(change.view.shortcut.on);
          break;
      }
    }
  }
}
