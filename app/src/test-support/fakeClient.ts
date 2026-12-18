// A stand-in for the Rust client, for tests that draw a whole page.
//
// It records what was sent and shows what a test tells it to: one open dialog, and everything
// shown before the answer that produced it. The rules themselves are tested where they live, in
// `shared/client/src`.

import type {
  CatalogView,
  Change,
  Countdown,
  DetailsView,
  DialogContent,
  DialogKind,
  DialogView,
  Intent,
  ListingView,
  OperationsView,
  Patch,
  Row,
  Settled,
} from "@/client/generated/host/commands";
import {
  catalogView,
  detailsView,
  group,
  IDLE,
  listingView,
  place,
  publishProjectView,
  remoteChecksView,
  windowView,
} from "@/test-support/clientFixture";

export class FakeClient {
  /** What was asked for, in order. */
  readonly sent: Intent[] = [];

  private view: OperationsView = IDLE;
  private revision = 0;
  private rows: Row[] = [];
  private catalog = catalogView();
  private listing = listingView();
  private details: DetailsView | null = null;
  private openings = 0;
  private dialog: DialogView | null = null;
  private lastDialog = 0;
  private deliver: (patch: Patch) => void = () => {};

  /** Forget every repository and dialog, and show exactly this. */
  reset(view: Partial<OperationsView> = {}, rows: readonly Row[] = []): void {
    this.sent.length = 0;
    this.view = { ...IDLE, ...view };
    this.rows = [...rows];
    this.catalog = catalogView({ found: rows.length });
    this.listing = listingView();
    this.details = null;
    this.dialog = null;
    this.sendAll();
  }

  /** Replace the repositories there are. */
  list(rows: readonly Row[]): void {
    const removed = this.rows.filter(({ path }) => !rows.some((row) => row.path === path));
    this.rows = [...rows];
    this.listing = this.listed();
    this.send(false, [
      this.repositoriesChange(removed.map(({ path }) => path)),
      this.placesChange(removed.map(({ path }) => path)),
      { kind: "listing", view: this.listing },
    ]);
  }

  showCatalog(view: Partial<CatalogView>): void {
    this.catalog = { ...this.catalog, ...view };
    this.send(false, [{ kind: "catalog", view: this.catalog }]);
  }

  showListing(view: Partial<ListingView>): void {
    this.listing = { ...this.listing, ...view };
    this.send(false, [{ kind: "listing", view: this.listing }]);
  }

  setAutoStash(autoStash: boolean): void {
    this.showListing({ batch: { ...this.listing.batch, autoStash } });
  }

  showWindow(visible: boolean): void {
    this.send(false, [{ kind: "window", view: windowView({ visible }) }]);
  }

  /** Open Details on a listed repository, or close it. */
  open(path: string | null, view: Partial<DetailsView> = {}): void {
    if (path === null) {
      this.details = null;
    } else {
      this.openings += 1;
      this.details = detailsView(path, { number: this.openings, ...view });
    }
    this.send(false, [{ kind: "details", view: this.details }]);
  }

  /** Change what Details shows, if it is open. */
  showDetails(view: Partial<DetailsView>): void {
    if (this.details === null) return;
    this.details = { ...this.details, ...view };
    this.send(false, [{ kind: "details", view: this.details }]);
  }

  /** What Details shows. */
  get openDetails(): DetailsView | null {
    return this.details;
  }

  /** Open a dialog that Rust wrote, or close the one that is open. */
  showDialog(
    kind: DialogKind | null,
    content?: DialogContent,
    countdown: Countdown | null = null,
    ready = true,
  ): void {
    this.lastDialog += 1;
    this.dialog =
      kind === null || content === undefined
        ? null
        : { number: this.lastDialog, attempt: 0, kind, content, countdown, ready,
            defaultChoice: ready && ((content.kind === "plan" && content.plan.action !== null) ||
              (content.kind === "confirm" && !content.confirmation.noDefault &&
                content.confirmation.actions[0]?.danger === false)) ? 0 : null };
    this.send(false, [{ kind: "dialog", view: this.dialog }]);
  }

  /** Change the dialog that is open. */
  changeDialog(view: Partial<DialogView>): void {
    if (this.dialog === null) return;
    this.dialog = { ...this.dialog, ...view };
    this.send(false, [{ kind: "dialog", view: this.dialog }]);
  }

  readonly doors = {
    attach: async (onPatch: (patch: Patch) => void): Promise<Settled<null>> => {
      this.deliver = onPatch;
      this.reset();
      return this.settled(null);
    },

    send: async (intent: Intent): Promise<void> => {
      this.sent.push(intent);
      switch (intent.kind) {
        case "cancelOperation":
          if (this.view.workflow !== null) this.show({ workflowStopping: true });
          return;
        case "closeDialog":
          if (this.dialog?.number === intent.number) this.showDialog(null);
          return;
        case "openDetails":
          this.open(intent.path);
          return;
        case "closeDetails":
          this.open(null);
          return;
        case "showStash":
          this.showDetails({ stash: intent.sha });
          return;
        case "openTerminal":
          this.showDetails({ dock: { open: true, tab: "term", height: 240 } });
      }
    },
  };

  /** Change what is shown and leave the receipts as they are. */
  show(view: Partial<OperationsView>): void {
    const next = { ...this.view, ...view };
    const free =
      next.workflow === null && !next.transaction && next.run === null && !this.catalog.scanning;
    this.view = { ...next, free: view.free ?? free };
    this.send(false, [{ kind: "operations", view: this.view }]);
  }

  private listed(): ListingView {
    const paths = this.rows.map(({ path }) => path);
    return { ...this.listing, groups: [group("code", paths)] };
  }

  private repositoriesChange(removed: string[] = []): Change {
    return { kind: "repositories", changed: this.rows, removed };
  }

  private placesChange(removed: string[] = []): Change {
    return { kind: "places", changed: this.rows.map(({ path }) => place(path)), removed };
  }

  private sendAll(): void {
    this.listing = this.listed();
    this.send(true, [
      { kind: "catalog", view: this.catalog },
      this.repositoriesChange(),
      this.placesChange(),
      { kind: "listing", view: this.listing },
      { kind: "openChanges", list: null },
      { kind: "openDiffs", files: null },
      { kind: "details", view: null },
      { kind: "dialog", view: null },
      { kind: "signIn", view: null },
      { kind: "window", view: windowView() },
      { kind: "remoteChecks", view: remoteChecksView() },
      { kind: "operations", view: this.view },
      { kind: "publishProject", view: publishProjectView() },
      { kind: "agent", view: { pane: null, config: null, chatWith: [] } },
      { kind: "terminal", view: null },
    ]);
  }

  private send(complete: boolean, changes: Change[]): void {
    this.revision += 1;
    this.deliver({ revision: this.revision, complete, changes });
  }

  private settled<T>(value: T): Settled<T> {
    return { revision: this.revision, value };
  }
}
