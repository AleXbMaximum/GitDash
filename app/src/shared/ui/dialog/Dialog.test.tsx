// The safety locks on dialogs that act or dismiss on a countdown.
//
// A countdown is opt-in, but the opt-in is a value on a shared component, and the component
// decides *which* button it lands on. Closing by itself is separately limited to reports with no
// actions. These say what either one may do when a caller passes the wrong countdown.

import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { ConfirmDialog, type ConfirmAction } from "@/shared/ui/dialog/Dialog";
import { toAct, toClose } from "@/test-support/countdowns";

const markup = (actions: ConfirmAction[], over: { autoFocusAction?: boolean } = {}) =>
  renderToStaticMarkup(
    <ConfirmDialog
      title="Do it?"
      message="Something is about to happen."
      actions={actions}
      countdown={toAct(3)}
      autoFocusAction={over.autoFocusAction}
      onDismiss={() => {}}
    />,
  );

const go = (over: Partial<ConfirmAction> = {}): ConfirmAction => ({
  label: "Go",
  onConfirm: () => {},
  ...over,
});

describe("a confirmation that presses its own button", () => {
  it("counts down on the one safe action", () => {
    expect(markup([go()])).toContain("Starts on its own in 3s");
  });

  it("never counts down on a destructive one", () => {
    // A destructive action never becomes the implicit Enter target or an automatic press.
    expect(markup([go({ danger: true })])).not.toContain("Starts on its own");
  });

  it("never counts down where the actions are peer choices", () => {
    // Merge or Rebase: there is no safe default to fire, which is why these dialogs leave
    // focus on Cancel in the first place.
    expect(markup([go({ label: "Merge" }), go({ label: "Rebase" })], { autoFocusAction: false })).not.toContain(
      "Starts on its own",
    );
  });

  it("never counts down towards a disabled action", () => {
    expect(markup([go({ disabled: true })])).not.toContain("Starts on its own");
  });

  it("leaves a dialog that was given no countdown alone", () => {
    const html = renderToStaticMarkup(
      <ConfirmDialog title="Do it?" message="x" actions={[go()]} onDismiss={() => {}} />,
    );
    expect(html).not.toContain("Starts on its own");
  });
});

describe("an actionless report that dismisses itself", () => {
  it("shows its own closing countdown", () => {
    const html = renderToStaticMarkup(
      <ConfirmDialog
        title="All clear"
        message="Nothing needs attention."
        actions={[]}
        countdown={toClose(3)}
        dismissLabel="Close"
        onDismiss={() => {}}
      />,
    );

    expect(html).toContain("Closes automatically in 3s");
    expect(html).not.toContain("Starts on its own");
  });

  it("ignores auto-dismiss on a dialog that still offers an action", () => {
    const html = renderToStaticMarkup(
      <ConfirmDialog
        title="A decision remains"
        message="Choose whether to continue."
        actions={[go()]}
        countdown={toClose(3)}
        onDismiss={() => {}}
      />,
    );

    expect(html).not.toContain("Closes automatically");
  });
});

describe("a held confirmation", () => {
  it("disables dismissal while a non-cancellable mutation is being verified", () => {
    const html = renderToStaticMarkup(
      <ConfirmDialog
        title="Configuring…"
        message="Waiting for the host."
        actions={[]}
        dismissDisabled
        dismissLabel="Configuring…"
        onDismiss={() => {}}
      />,
    );

    expect(html).toContain('aria-disabled="true"');
    expect(html).not.toContain(' disabled=""');
    expect(html).toContain("Configuring…");
  });
});
