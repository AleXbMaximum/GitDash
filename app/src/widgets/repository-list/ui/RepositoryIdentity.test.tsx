import {
  Children,
  isValidElement,
  type ReactElement,
  type ReactNode,
} from "react";
import { describe, expect, it, vi } from "vitest";
import type { Place } from "@/client/generated/host/commands";
import { badge, drawnClient, row } from "@/test-support/clientFixture";
import {
  listControllers,
  listed,
  repositoryRequests,
} from "@/test-support/repositoryListFixture";
import {
  RepositoryIdentity,
  type RepositoryPresentation,
} from "@/widgets/repository-list/ui/RepositoryIdentity";
import { RepositoryBadge } from "@/widgets/repository-list/ui/row/RowIndicators";

type ContainerProps = {
  children?: ReactNode;
};

type ItemProps = {
  className?: string;
  type?: string;
  title?: string;
  "aria-label"?: string;
  "aria-pressed"?: boolean;
  onClick?: (event: { stopPropagation(): void }) => void;
  children?: ReactNode;
};

function elementChildren(
  element: ReactElement<ContainerProps>,
): ReactElement<ItemProps>[] {
  return Children.toArray(element.props.children).filter(
    (child): child is ReactElement<ItemProps> => isValidElement<ItemProps>(child),
  );
}

const PATH = "/code/project";

function renderIdentity({
  presentation,
  skipped = false,
  placed = {},
  locationAccessory,
  locationReplacement,
}: {
  presentation: RepositoryPresentation;
  skipped?: boolean;
  placed?: Partial<Place>;
  locationAccessory?: ReactNode;
  locationReplacement?: ReactNode;
}) {
  const client = drawnClient();
  const root = RepositoryIdentity({
    item: listed(
      row({
        rel: "project",
        canUpdate: !skipped,
        badges: [badge("unpushedBranches", "2"), badge("readOnly", "read-only")],
      }),
      placed,
    ),
    controllers: listControllers({ client }),
    requests: repositoryRequests(),
    presentation,
    className: presentation === "row" ? "row-details" : "repository-card-details",
    locationAccessory,
    locationReplacement,
  }) as ReactElement<ContainerProps>;
  const heading = elementChildren(root)[0];
  if (!heading) throw new Error("Missing repository identity heading");
  const pin = elementChildren(heading).find(
    (child) => child.props.className === "mini repository-pin",
  );
  if (!pin) throw new Error("Missing repository pin toggle");
  return { client, root, heading, pin };
}

const headingClasses: Record<RepositoryPresentation, string> = {
  row: "row-line",
  card: "repository-card-line repository-card-heading",
};

describe("repository pin toggle", () => {
  it.each([
    ["row", false, false],
    ["row", true, true],
    ["card", false, true],
    ["card", true, false],
  ] as const)("says what it does in a %s (skipped: %s, pinned: %s)", (presentation, skipped, pinned) => {
    const { heading, pin } = renderIdentity({
      presentation,
      skipped,
      placed: { pinned, pinHelp: "Pin help" },
    });
    expect(heading.props.className).toBe(headingClasses[presentation]);
    expect(pin.props).toMatchObject({
      type: "button",
      title: "Pin help",
      "aria-label": "Pin help",
      "aria-pressed": pinned,
    });
  });

  it("changes only the pin and leaves the batch selection alone", () => {
    const { client, pin } = renderIdentity({ presentation: "card" });
    const stopPropagation = vi.fn();
    pin.props.onClick?.({ stopPropagation });

    expect(stopPropagation).toHaveBeenCalledOnce();
    expect(client.sent).toEqual([{ kind: "pin", path: PATH, on: true }]);
  });

  it("places the Card pin last so keyboard order matches its trailing visual position", () => {
    const { heading } = renderIdentity({ presentation: "card" });
    expect(elementChildren(heading).at(-1)?.props.className).toBe("mini repository-pin");
  });
});

describe("repository badges", () => {
  it("shows work on other branches only where the repository leads its family", () => {
    const kinds = (placed: Partial<Place>) =>
      elementChildren(renderIdentity({ presentation: "row", placed }).heading)
        .filter((child) => child.type === RepositoryBadge)
        .map((child) => (child.props as unknown as { badge: { kind: string } }).badge.kind);
    expect(kinds({ leads: true })).toEqual(["unpushedBranches", "readOnly"]);
    expect(kinds({ leads: false })).toEqual(["readOnly"]);
  });
});

describe("repository location content", () => {
  it("keeps the Row location structure unchanged when no Card replacement is supplied", () => {
    const { root } = renderIdentity({ presentation: "row" });
    const location = elementChildren(root)[1];
    if (!location) throw new Error("Missing repository location");

    expect(elementChildren(location).map((child) => child.props.className)).toEqual([
      "mini",
      "row-path",
    ]);
  });

  it("keeps Reveal mounted while a Card replacement suppresses path and its accessory", () => {
    const { root } = renderIdentity({
      presentation: "card",
      locationAccessory: <span className="test-location-accessory">age</span>,
      locationReplacement: <span className="test-location-replacement">receipt</span>,
    });
    const location = elementChildren(root)[1];
    if (!location) throw new Error("Missing repository location");

    expect(location.props.className).toBe(
      "repository-card-line repository-card-location",
    );
    expect(elementChildren(location).map((child) => child.props.className)).toEqual([
      "mini",
      "test-location-replacement",
    ]);
  });
});
