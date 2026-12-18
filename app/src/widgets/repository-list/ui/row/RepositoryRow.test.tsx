import { Children, isValidElement, type ReactElement, type ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { Place, Receipt, Row } from "@/client/generated/host/commands";
import { drawnClient, receipt, row, transfer, verb } from "@/test-support/clientFixture";
import {
  changeSummary,
  listControllers,
  listed,
  repositoryRequests,
} from "@/test-support/repositoryListFixture";
import { BatchCheckbox } from "@/widgets/repository-list/ui/BatchCheckbox";
import { RepositoryActions } from "@/widgets/repository-list/ui/RepositoryActions";
import { RepositoryActivity } from "@/widgets/repository-list/ui/row/RepositoryActivity";
import { RepositoryRow } from "@/widgets/repository-list/ui/row/RepositoryRow";
import { SkippedRepositoryRow } from "@/widgets/repository-list/ui/row/SkippedRepositoryRow";

const PROJECT = row({ rel: "project" });

const pushed = receipt({ path: PROJECT.path, rel: PROJECT.rel });

interface Shown {
  row?: Partial<Row>;
  place?: Partial<Place>;
  result?: Receipt;
}

function props({ row: shown, place, result }: Shown = {}) {
  const client = drawnClient();
  return {
    client,
    item: listed(row({ rel: "project", ...shown }), place),
    controllers: listControllers({ client, result }),
    requests: repositoryRequests(),
  };
}

const draw = (shown?: Shown) => {
  const { item, controllers, requests } = props(shown);
  return renderToStaticMarkup(
    <RepositoryRow item={item} controllers={controllers} requests={requests} />,
  );
};

type RowProps = {
  className?: string;
  children?: ReactNode;
  onClick?: unknown;
  onChange?: (checked: boolean) => void;
};

const directChildren = (root: ReactElement<RowProps>): ReactElement<RowProps>[] =>
  Children.toArray(root.props.children).filter((node): node is ReactElement<RowProps> =>
    isValidElement<RowProps>(node),
  );

const button = (html: string, label: string) =>
  html.match(new RegExp(`<button[^>]*>(?:(?!</button>).)*>${label}</span></button>`))?.[0] ?? "";

describe("repository row batch selection", () => {
  it("uses the checkbox as the only selection trigger", () => {
    const { client, ...shared } = props({ place: { selected: true } });
    const root = RepositoryRow(shared) as ReactElement<RowProps>;
    const [checkbox, details] = directChildren(root);

    expect(root.props.className).toBe("row");
    expect(checkbox?.type).toBe(BatchCheckbox);
    expect(checkbox?.props).toMatchObject({
      checked: true,
      label: "Include project in batch operations",
    });
    expect(root.props.onClick).toBeUndefined();
    expect(details?.props.onClick).toBeUndefined();

    checkbox?.props.onChange?.(false);
    expect(client.sent).toEqual([{ kind: "select", path: PROJECT.path, on: false }]);
  });

  it("keeps a real labelled checkbox inside a 24px target without an accent-filled box", () => {
    const html = renderToStaticMarkup(
      <BatchCheckbox
        className="row-check"
        checked
        label="Include project in batch operations"
        onChange={() => {}}
      />,
    );

    expect(html.startsWith('<label class="batch-check row-check">')).toBe(true);
    expect(html).toContain('type="checkbox"');
    expect(html).toContain('checked=""');
    expect(html).toContain('aria-label="Include project in batch operations"');
    expect(html).toContain('<span class="batch-check-mark" aria-hidden="true"></span></label>');
  });

  it("marks an unchecked repository as excluded from the batch scope", () => {
    expect(draw()).toContain('class="row row-batch-excluded"');
  });
});

describe("repository row actions", () => {
  it("draws only the one exit where the state leaves the verbs impossible", () => {
    const html = draw({
      row: {
        actions: {
          exit: {
            kind: "resolve",
            title: "Resolve history",
            solution: "Merge or Rebase, then Push",
            state: "Diverged",
            help: "Pull cannot fast-forward",
            ahead: "21",
            behind: "1",
          },
          transfer: null,
          detailsHelp: "Details help",
          fetchAllRemotesHelp: "Fetch all remotes help",
        },
      },
    });

    expect(html).toContain('class="state-exit"');
    expect(html).toContain("Resolve history");
    for (const label of ["Sync", "Push", "Pull"]) expect(button(html, label)).toBe("");
    expect(button(html, "Details")).not.toBe("");
  });

  it("draws quiet verbs quietly and still lets them be pressed", () => {
    const shown = transfer({
      sync: verb("Sync help", { quiet: true }),
      push: verb("Push help", { quiet: true, available: false }),
      pull: verb("Pull help", { count: 2 }),
    });
    const html = draw({
      row: {
        actions: {
          exit: null,
          transfer: shown,
          detailsHelp: "Details help",
          fetchAllRemotesHelp: "Fetch all remotes help",
        },
      },
    });

    expect(button(html, "Sync")).toContain("action-quiet");
    expect(button(html, "Sync")).not.toContain("disabled");
    expect(button(html, "Push")).toContain("disabled");
    // The tint says there are commits, so it goes with the count.
    expect(button(html, "Pull")).toContain("action action-orange");
    expect(button(html, "Pull")).toContain('class="count-behind">2<');
    expect(button(html, "Pull")).not.toContain("action-quiet");
    expect(button(html, "Details")).not.toContain("action-quiet");
  });
});

describe("repository row identity", () => {
  it("omits the owner chip when the surrounding group already names it", () => {
    const account = { owner: "github.com/owner", label: "owner", help: "Account help", palette: 0 };
    expect(draw({ row: { account } })).toContain("chip-owner");
    expect(draw({ row: { account }, place: { showsAccount: false } })).not.toContain("chip-owner");
  });

  it("keeps one skeleton: identity, activity, actions, then Changes at the far right", () => {
    const skeleton = (shown?: Shown) => {
      const { client: _client, ...shared } = props(shown);
      return directChildren(RepositoryRow(shared) as ReactElement<RowProps>).map((child) =>
        child.type === RepositoryActivity ? "row-activity" : child.props.className,
      );
    };
    const columns = [
      "row-check",
      "row-details",
      "row-activity",
      "row-actions",
      "change-summary-slot",
    ];
    expect(skeleton()).toEqual(columns);
    expect(skeleton({ row: { changes: changeSummary() }, result: pushed })).toEqual(columns);

    const { client: _client, ...shared } = props({ row: { canUpdate: false } });
    const skipped = directChildren(SkippedRepositoryRow(shared) as ReactElement<RowProps>);
    expect(skipped.slice(2).map((child) => child.type)).toEqual([
      RepositoryActivity,
      RepositoryActions,
      "div",
    ]);
  });

  it("puts status and commit time above a message-only receipt", () => {
    const html = draw({ result: pushed });
    const order = [
      'class="row-activity"',
      'class="row-status-slot"',
      'class="result-status-mark result-ok"',
      '<time class="row-time',
      'class="row-result"',
      pushed.message,
    ].map((part) => html.indexOf(part));

    expect(order).not.toContain(-1);
    expect(order).toEqual([...order].sort((a, b) => a - b));
    expect(html.match(/class="result-glyph"/g)).toHaveLength(1);
  });

  it("marks an old remote picture under the commit age, and a receipt replaces it", () => {
    const remoteAge = { text: "3d", help: "Remote checked 3d ago" };
    const html = draw({ row: { remoteAge } });
    // The mark never changes the row's tracks: only a receipt does.
    expect(html).toContain('class="row row-batch-excluded"');
    expect(html).toMatch(
      /<span class="row-remote-age" title="Remote checked 3d ago"><svg[^>]*>.*?<\/svg><span aria-hidden="true">3d<\/span><span class="sr-only">Remote checked 3d ago<\/span><\/span>/,
    );

    const replaced = draw({ row: { remoteAge }, result: pushed });
    expect(replaced).toContain("row-has-result");
    expect(replaced).not.toContain("row-remote-age");
  });

  it("keeps empty status and message lines mounted when there is no receipt", () => {
    const html = draw();
    expect(html).toContain('<span class="row-status-slot"></span>');
    expect(html).toContain('<div class="row-result"></div>');
  });

  it("gives the exact commit time to machines and the sentence to people", () => {
    const unix = 1_700_000_000;
    const html = draw({
      row: { lastCommit: { unix, text: "2y ago", help: "Last commit in 2023", stale: true } },
    });
    expect(html).toContain(
      `<time class="row-time row-time-stale" dateTime="${new Date(unix * 1000).toISOString()}" ` +
        'aria-label="Last commit in 2023" title="Last commit in 2023">2y ago</time>',
    );
  });
});
