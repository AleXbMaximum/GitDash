/**
 * @vitest-environment happy-dom
 */

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { GroupView, Place } from "@/client/generated/host/commands";
import { drawnClient, group, listingView, place, row } from "@/test-support/clientFixture";
import { listControllers, repositoryRequests } from "@/test-support/repositoryListFixture";
import { listRootClassName, RepositoryList } from "@/widgets/repository-list/ui/RepositoryList";

(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT =
  true;

const A = row({ rel: "a" });
const B = row({ rel: "b" });

let root: Root | null = null;

afterEach(() => {
  if (root) act(() => root?.unmount());
  root = null;
  document.body.replaceChildren();
});

/** The list over a client whose groups and places a test can replace, as a patch would. */
function draw() {
  const places = new Map<string, Place>();
  const client = drawnClient({
    rows: [A, B],
    listing: listingView({ groups: [group("code", [A.path, B.path])] }),
  });
  client.place = (path) => places.get(path) ?? place(path);
  const host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  const controllers = listControllers({ client });
  const render = () =>
    act(() =>
      root?.render(
        <RepositoryList
          controllers={{ ...controllers }}
          requests={repositoryRequests()}
          onAddFolder={() => {}}
        />,
      ),
    );
  render();
  const item = (path: string) =>
    host.querySelector<HTMLElement>(`[data-repository-path="${path}"]`)!;
  return { client, controllers, places, host, render, item };
}

const press = (target: HTMLElement, key: string) =>
  act(() => {
    target.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
  });

describe("the repository list", () => {
  it("marks the list root compact only for List rows", () => {
    expect(listRootClassName({ layout: "list", density: "compact" })).toBe(
      "content content-list content-list-compact",
    );
    expect(listRootClassName({ layout: "list", density: "standard" })).toBe("content content-list");
    expect(listRootClassName({ layout: "cards", density: "compact" })).toBe("content content-list");
  });

  it("moves with the arrows, opens with Enter and selects with Space", () => {
    const { client, item } = draw();
    act(() => item(A.path).focus());
    press(item(A.path), "ArrowDown");
    expect(document.activeElement).toBe(item(B.path));

    press(item(B.path), "Enter");
    press(item(B.path), " ");
    expect(client.sent).toEqual([
      { kind: "openDetails", path: B.path },
      { kind: "select", path: B.path, on: true },
    ]);
  });

  it.each(["list", "cards"] as const)("keeps an extra pin out of batch selection in %s", (layout) => {
    const { client, places, render, item } = draw();
    client.listing.layout = layout;
    places.set(A.path, place(A.path, { pinned: true, outsideStatusHelp: "Outside status filters" }));
    render();
    const target = item(A.path);
    const check = target.querySelector<HTMLInputElement>('input[type="checkbox"]')!;
    expect(check.disabled).toBe(true);
    expect(check.getAttribute("aria-label")).toBe("Outside status filters");
    press(target, " ");
    press(target, "Enter");
    expect(client.sent).toEqual([{ kind: "openDetails", path: A.path }]);
  });

  it("moves the Cards cursor through the grid as it was laid out", () => {
    const { client, host, render, item } = draw();
    client.listing = listingView({ ...client.listing, layout: "cards" });
    render();
    const grid = host.querySelector<HTMLElement>('.repository-items-cards[role="list"]')!;
    expect(grid.closest("section")?.querySelector("h2")?.id).toBe(
      grid.getAttribute("aria-labelledby"),
    );
    const cards = [A, B].map(({ path }) => item(path));
    expect(cards.map((card) => [card.getAttribute("role"), card.tabIndex])).toEqual([
      ["listitem", 0],
      ["listitem", -1],
    ]);
    cards.forEach((card, column) =>
      vi.spyOn(card, "getBoundingClientRect").mockReturnValue({
        left: column * 388,
        right: column * 388 + 380,
        top: 0,
        bottom: 88,
      } as DOMRect),
    );

    act(() => cards[0]!.focus());
    press(cards[0]!, "ArrowRight");
    expect(document.activeElement).toBe(cards[1]);
    press(cards[1]!, "Enter");
    expect(client.sent).toEqual([{ kind: "openDetails", path: B.path }]);
  });

  it("draws a repository that cannot update in its own place, without a selection", () => {
    const { client, places, render, item } = draw();
    const blocked = row({ rel: "b", canUpdate: false, skip: "No upstream" });
    client.row = (path) => (path === B.path ? blocked : A);
    places.set(B.path, place(B.path, { child: true }));
    render();

    expect(item(A.path).className).toBe("row row-batch-excluded");
    expect(item(B.path).className).toBe("row row-skipped row-child");
    press(item(B.path), " ");
    expect(client.sent, "there is nothing to select").toEqual([]);
  });

  it("keeps the keyboard on a Pin control whose press moved its repository", () => {
    const { client, places, host, render, item } = draw();
    const pin = () => item(B.path).querySelector<HTMLButtonElement>(".repository-pin")!;
    const before = pin();
    act(() => before.focus());
    act(() => before.click());
    expect(client.sent).toEqual([{ kind: "pin", path: B.path, on: true }]);

    places.set(B.path, place(B.path, { pinned: true }));
    client.listing = listingView({
      groups: [
        group("Pinned", [B.path], { id: "pinned", kind: "pinned" }),
        group("code", [A.path]),
      ],
    });
    render();

    expect(host.contains(before), "the row was drawn anew in another group").toBe(false);
    expect(document.activeElement).toBe(pin());
  });

  it("says why there is no list and offers the one way out", () => {
    const { client, host, render } = draw();
    client.listing = listingView({
      empty: { kind: "emptyWorkspace", title: "Nothing in Mine", message: "Its folder is gone." },
    });
    render();
    expect(host.textContent).toContain("Nothing in Mine");
    expect(host.textContent).toContain("Its folder is gone.");
    act(() => host.querySelector("button")?.click());
    expect(client.sent).toEqual([{ kind: "showWorkspace", id: "" }]);
  });
});

describe("a group's header", () => {
  const header = (over: Partial<GroupView>) => {
    const drawn = draw();
    drawn.client.listing = listingView({ groups: [group("owner", [A.path], over)] });
    drawn.render();
    return drawn;
  };

  it("puts the batch checkbox before a title that is read out with its scope", () => {
    const { client, host } = header({ scope: "owner account", selection: "some" });
    const box = host.querySelector<HTMLInputElement>(".group-check")!;
    const title = host.querySelector(".group-title")!;
    expect(box.compareDocumentPosition(title) & Node.DOCUMENT_POSITION_FOLLOWING).not.toBe(0);
    expect([title.textContent, title.getAttribute("aria-label")]).toEqual([
      "owner",
      "owner account",
    ]);
    expect(box.getAttribute("aria-label")).toBe("Select every repository in owner");
    expect(box.indeterminate).toBe(true);

    act(() => box.click());
    expect(client.sent).toEqual([{ kind: "selectGroup", id: "folder:owner", on: true }]);
  });

  it("cannot be selected when nothing in it can", () => {
    const { host } = header({ selection: "unavailable" });
    expect(host.querySelector<HTMLInputElement>(".group-check")?.disabled).toBe(true);
  });

  it("offers to sign in only where Rust says the account is signed out", () => {
    const signedOut = {
      account: "github.com/owner",
      signIn: { kind: "signedOut" as const, label: "Sign in…", help: "No credential" },
    };
    const signedIn = {
      account: "github.com/owner",
      signIn: {
        kind: "signedIn" as const,
        signOut: "Sign out of owner",
        scope: "github.com/owner",
      },
    };
    const signIn = (over: Partial<GroupView>) => {
      const { client, host } = header(over);
      const button = host.querySelector<HTMLButtonElement>(".group-sign-in");
      act(() => button?.click());
      act(() => root?.unmount());
      return client.sent;
    };
    expect(signIn(signedOut)).toEqual([{ kind: "signIn", account: "github.com/owner" }]);
    expect(signIn(signedIn)).toEqual([]);
    expect(signIn({}), "a folder is not an account").toEqual([]);
  });
});
