import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import type { StateExit } from "@/client/generated/host/commands";
import { StateExitAction } from "@/widgets/repository-list/ui/row/RowActions";

const exit: StateExit = {
  kind: "resolve",
  title: "Resolve history",
  solution: "Merge or Rebase, then Push",
  state: "Local and remote history diverged",
  help: "Pull cannot fast-forward 21 local and 1 remote commits",
  ahead: "21",
  behind: "1",
};

it("keeps the way out visible and the reasons one hover away, enabled or not", () => {
  for (const enabled of [true, false]) {
    const html = renderToStaticMarkup(
      <StateExitAction exit={exit} enabled={enabled} onClick={() => {}} />,
    );
    expect(html).toContain("Resolve history");
    expect(html).toContain("↑21");
    expect(html).toContain("↓1");
    expect(html).toContain("Merge or Rebase, then Push");
    // The reasons ride the hover and the accessible name rather than lines of their own, which
    // would make this row taller than its neighbours.
    expect(html).toContain(`title="${exit.help}"`);
    expect(html).toContain(`aria-label="${exit.help}"`);
    expect(html.includes('disabled=""')).toBe(!enabled);
  }
});

it("draws no counts where the state has none", () => {
  const html = renderToStaticMarkup(
    <StateExitAction
      exit={{ ...exit, kind: "trust", ahead: null, behind: null }}
      enabled
      onClick={() => {}}
    />,
  );
  expect(html).not.toContain("↑");
  expect(html).not.toContain("↓");
});
