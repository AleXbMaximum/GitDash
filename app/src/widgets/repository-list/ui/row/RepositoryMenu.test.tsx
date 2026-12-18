import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { PushAccessMenu } from "@/client/generated/host/commands";
import { row } from "@/test-support/clientFixture";
import { listControllers, listed, repositoryRequests } from "@/test-support/repositoryListFixture";
import { RepositoryMenu } from "@/widgets/repository-list/ui/row/RepositoryMenu";

const render = (pushAccess: PushAccessMenu) =>
  renderToStaticMarkup(
    <RepositoryMenu
      item={listed(row({ pushAccess }))}
      controllers={listControllers()}
      requests={repositoryRequests()}
    />,
  );

describe("the Push access entry", () => {
  it("opens onto the remote whose access it records", () => {
    const html = render({ title: "Push access to upstream", unavailable: null, choices: [] });

    expect(html).toContain('aria-haspopup="menu"');
    expect(html).toContain('<span class="menu-label">Push access to upstream</span>');
  });

  it("is offered disabled, with the reason, when there is no remote to record it for", () => {
    const html = render({ title: "Push access", unavailable: "Set an upstream", choices: [] });
    const entry = html.match(
      /<button[^>]*>(?:(?!<\/button>).)*>Push access<(?:(?!<\/button>).)*<\/button>/,
    )?.[0];

    expect(entry).toContain("disabled");
    expect(entry).toContain("Set an upstream");
    expect(entry).not.toContain('aria-haspopup="menu"');
  });
});
