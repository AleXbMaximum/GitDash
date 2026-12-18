import { Children, isValidElement, type ReactElement, type ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { Place, Receipt, Row } from "@/client/generated/host/commands";
import { badge, drawnClient, receipt, row, transfer, verb } from "@/test-support/clientFixture";
import {
  listControllers,
  listed,
  repositoryRequests,
} from "@/test-support/repositoryListFixture";
import { BatchCheckbox } from "@/widgets/repository-list/ui/BatchCheckbox";
import { RepositoryCard } from "@/widgets/repository-list/ui/card/RepositoryCard";
import { SkippedRepositoryCard } from "@/widgets/repository-list/ui/card/SkippedRepositoryCard";
import { RepositoryRow } from "@/widgets/repository-list/ui/row/RepositoryRow";
import { SkippedRepositoryRow } from "@/widgets/repository-list/ui/row/SkippedRepositoryRow";

const PROJECT = row({ rel: "project" });

const pushed = receipt({ path: PROJECT.path, rel: PROJECT.rel });

function props({
  row: shown,
  place,
  result,
}: {
  row?: Partial<Row>;
  place?: Partial<Place>;
  result?: Receipt;
} = {}) {
  const client = drawnClient();
  return {
    client,
    shared: {
      item: listed(row({ rel: "project", ...shown }), place),
      controllers: listControllers({ client, result }),
      requests: repositoryRequests(),
    },
  };
}

type ItemProps = {
  className?: string;
  children?: ReactNode;
  onClick?: unknown;
  onChange?: (checked: boolean) => void;
  keyboardTarget?: { "data-repository-path"?: string };
};

const directChildren = (root: ReactElement<ItemProps>): ReactElement<ItemProps>[] =>
  Children.toArray(root.props.children).filter((node): node is ReactElement<ItemProps> =>
    isValidElement<ItemProps>(node),
  );

const labels = (html: string): string[] =>
  [...html.matchAll(/<span class="action-label">([^<]+)<\/span>/g)].map((match) => match[1]!);

describe("repository card batch selection", () => {
  it("uses its checkbox as the only selection trigger and keeps the card itself inert", () => {
    const { client, shared } = props({ place: { selected: true } });
    const root = RepositoryCard(shared) as ReactElement<ItemProps>;
    const [checkbox, details] = directChildren(root);

    expect(root.props.className).toBe("repository-card");
    expect(root.props.onClick).toBeUndefined();
    expect(details?.props.onClick).toBeUndefined();
    expect(checkbox?.type).toBe(BatchCheckbox);
    expect(checkbox?.props).toMatchObject({
      checked: true,
      label: "Include project in batch operations",
    });

    checkbox?.props.onChange?.(false);
    expect(client.sent).toEqual([{ kind: "select", path: PROJECT.path, on: false }]);
  });

  it("forwards the repository path as a keyboard target without adding card activation", () => {
    const root = RepositoryCard({
      ...props().shared,
      keyboardTarget: { tabIndex: 0, "data-repository-path": PROJECT.path },
    }) as ReactElement<ItemProps>;

    expect(root.props.keyboardTarget?.["data-repository-path"]).toBe(PROJECT.path);
    expect(root.props.onClick).toBeUndefined();
  });

  it("exposes every root state without changing the clean direct card skeleton", () => {
    const root = RepositoryCard(
      props({ result: pushed, place: { child: true } }).shared,
    ) as ReactElement<ItemProps>;
    const clean = RepositoryCard(props().shared) as ReactElement<ItemProps>;

    expect(root.props.className).toBe(
      "repository-card repository-card-has-result repository-card-child repository-card-batch-excluded",
    );
    const skeleton = [
      "repository-card-check",
      "repository-card-details",
      "repository-card-footer",
    ];
    expect(directChildren(root).map((child) => child.props.className)).toEqual(skeleton);
    expect(directChildren(clean).map((child) => child.props.className)).toEqual(skeleton);
    expect(
      directChildren(directChildren(root)[2]!).map((child) => child.props.className),
    ).toEqual(["repository-card-change-summary", "repository-card-actions"]);
  });
});

describe("repository card activity", () => {
  const draw = (result?: Receipt) =>
    renderToStaticMarkup(<RepositoryCard {...props({ result }).shared} />);

  it("puts commit age on the path line without reserving an empty activity surface", () => {
    const card = draw();
    const location = card.indexOf("repository-card-location");
    const time = card.indexOf('<time class="row-time', location);

    expect(location).toBeGreaterThan(-1);
    expect(time).toBeGreaterThan(location);
    expect(time).toBeLessThan(card.indexOf('class="repository-card-footer"'));
    expect(card.match(/<time class="row-time/g)).toHaveLength(1);
    expect(card).toContain('class="repository-card-path"');
    expect(card).not.toContain('class="row-activity"');
    expect(card).not.toContain('class="repository-card-receipt"');
  });

  it("replaces path and time with one compact receipt while keeping Reveal mounted", () => {
    const card = draw(pushed);
    const order = [
      "repository-card-location",
      'class="mini" title',
      'class="repository-card-receipt"',
      'class="repository-card-footer"',
    ].map((part) => card.indexOf(part));

    expect(order).not.toContain(-1);
    expect(order).toEqual([...order].sort((a, b) => a - b));
    expect(card).toContain('class="result-status-mark result-ok"');
    expect(card).toContain(pushed.message);
    expect(card.match(/class="result-glyph"/g)).toHaveLength(1);
    expect(card).not.toContain('class="repository-card-path"');
    expect(card).not.toContain('<time class="row-time');
  });
});

describe("row and card action parity", () => {
  it("offers the same actions and the same marks", () => {
    const { shared } = props({
      row: {
        badges: [badge("readOnly", "read-only")],
        actions: {
          exit: null,
          transfer: transfer({ push: verb("Press to push anyway", { count: 2 }) }),
          detailsHelp: "Details help",
          fetchAllRemotesHelp: "Fetch all remotes help",
        },
      },
    });
    for (const html of [
      renderToStaticMarkup(<RepositoryRow {...shared} />),
      renderToStaticMarkup(<RepositoryCard {...shared} />),
    ]) {
      expect(labels(html)).toEqual(["Sync", "Push", "Pull", "Details"]);
      expect(html).toContain("Press to push anyway");
      expect(html).toContain("read-only");
    }
  });

  it("offers the same single skipped remediation and never a batch checkbox", () => {
    const { shared } = props({
      row: {
        canUpdate: false,
        skip: "No upstream",
        actions: {
          exit: {
            kind: "publishBranch",
            title: "Publish branch",
            solution: "Push it once",
            state: "Not published",
            help: "Publish help",
            ahead: null,
            behind: null,
          },
          transfer: null,
          detailsHelp: "Details help",
          fetchAllRemotesHelp: "Fetch all remotes help",
        },
      },
    });
    const card = renderToStaticMarkup(<SkippedRepositoryCard {...shared} />);

    for (const html of [renderToStaticMarkup(<SkippedRepositoryRow {...shared} />), card]) {
      expect(html).toContain("Publish branch");
      expect(labels(html)).toEqual(["Details"]);
      expect(html).not.toContain('type="checkbox"');
    }
    expect(card).toContain('class="repository-card repository-card-skipped"');
    expect(card).toContain('<time class="row-time');
    expect(card).not.toContain('class="repository-card-receipt"');
  });
});
