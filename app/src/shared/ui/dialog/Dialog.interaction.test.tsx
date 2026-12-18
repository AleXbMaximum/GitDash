/**
 * @vitest-environment happy-dom
 */

import { act, StrictMode, useState } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  ConfirmDialog,
  DialogShell,
  PromptDialog,
  useDialogKeyboardOwnership,
} from "@/shared/ui/dialog/Dialog";
import { toAct, toClose } from "@/test-support/countdowns";

(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean })
  .IS_REACT_ACT_ENVIRONMENT = true;

const roots: Root[] = [];

function mount(node: React.ReactNode): HTMLElement {
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  roots.push(root);
  act(() => {
    root.render(node);
  });
  return host;
}

function actionButton(host: HTMLElement): HTMLButtonElement {
  const button = Array.from(host.querySelectorAll("button")).find(
    (candidate) => candidate.textContent?.includes("Push") === true,
  );
  if (!button) throw new Error("Push action was not rendered");
  return button;
}

/** happy-dom dispatches key events but does not synthesize the browser's button click. */
function keyboardActivate(
  button: HTMLButtonElement,
  init: KeyboardEventInit = {},
  legacyKeyCode?: number,
): boolean {
  const event = new KeyboardEvent("keydown", {
    key: "Enter",
    bubbles: true,
    cancelable: true,
    ...init,
  });
  if (legacyKeyCode !== undefined) {
    Object.defineProperty(event, "keyCode", { value: legacyKeyCode });
  }
  let accepted = true;
  act(() => {
    accepted = button.dispatchEvent(event);
    if (accepted) button.click();
  });
  return accepted;
}

afterEach(() => {
  while (roots.length > 0) {
    const root = roots.pop();
    if (root) {
      act(() => {
        root.unmount();
      });
    }
  }
  document.body.replaceChildren();
  vi.useRealTimers();
});

describe("dialog action ownership", () => {
  it("dismisses without starting an action when Cancel is pressed", () => {
    const events: string[] = [];
    const host = mount(
      <ConfirmDialog
        title="Push review"
        message="One exact plan"
        actions={[{ label: "Push exact plan", onConfirm: () => events.push("confirm") }]}
        onDismiss={() => events.push("dismiss")}
      />,
    );
    const cancel = Array.from(host.querySelectorAll("button")).find(
      (button) => button.textContent === "Cancel",
    );
    if (!cancel) throw new Error("Cancel action was not rendered");

    act(() => cancel.click());

    expect(events).toEqual(["dismiss"]);
  });

  it("starts the confirmed action before dismissing its reviewed surface", () => {
    const events: string[] = [];
    const host = mount(
      <ConfirmDialog
        title="Push review"
        message="One exact plan"
        actions={[{ label: "Push exact plan", onConfirm: () => events.push("confirm") }]}
        onDismiss={() => events.push("dismiss")}
      />,
    );

    act(() => actionButton(host).click());

    expect(events).toEqual(["confirm", "dismiss"]);
  });

  it("can advance to the next review state without dismissing its owner", () => {
    const events: string[] = [];
    const host = mount(
      <ConfirmDialog
        title="Authentication review"
        message="One host-owned plan"
        actions={[
          {
            label: "Push configuration forward",
            dismissOnConfirm: false,
            onConfirm: () => events.push("confirm"),
          },
        ]}
        onDismiss={() => events.push("dismiss")}
      />,
    );

    act(() => actionButton(host).click());

    expect(events).toEqual(["confirm"]);
  });

  it("keeps one inert focus target trapped while a non-cancellable action is verified", () => {
    const onDismiss = vi.fn();
    const host = mount(
      <ConfirmDialog
        title="Configuring"
        message="Waiting for verification"
        actions={[]}
        dismissDisabled
        dismissLabel="Configuring…"
        onDismiss={onDismiss}
      />,
    );

    const dismiss = host.querySelector<HTMLButtonElement>("button");
    if (!dismiss) throw new Error("Held dismiss control was not rendered");
    expect(dismiss.disabled).toBe(false);
    expect(dismiss.getAttribute("aria-disabled")).toBe("true");
    expect(dismiss).toBe(document.activeElement);

    act(() => dismiss.click());
    expect(onDismiss).not.toHaveBeenCalled();

    keyboardActivate(dismiss);
    expect(onDismiss).not.toHaveBeenCalled();

    for (const shiftKey of [false, true]) {
      const tab = new KeyboardEvent("keydown", {
        key: "Tab",
        shiftKey,
        bubbles: true,
        cancelable: true,
      });
      let accepted = true;
      act(() => {
        accepted = dismiss.dispatchEvent(tab);
      });
      expect(accepted).toBe(false);
      expect(dismiss).toBe(document.activeElement);
    }

    act(() => {
      document.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }),
      );
    });

    expect(onDismiss).not.toHaveBeenCalled();
    expect(host.querySelector('[role="alertdialog"]')).not.toBeNull();
    expect(dismiss).toBe(document.activeElement);
  });

  it("keeps the reviewed surface open when action startup throws synchronously", () => {
    const onDismiss = vi.fn();
    const start = vi.fn(() => {
      throw new Error("startup failed");
    });
    const host = mount(
      <ConfirmDialog
        title="Push review"
        message="One exact plan"
        actions={[
          {
            label: "Push exact plan",
            onConfirm: start,
          },
        ]}
        onDismiss={onDismiss}
      />,
    );

    const reported = vi.spyOn(console, "error").mockImplementation(() => {});
    try {
      act(() => actionButton(host).click());
    } finally {
      reported.mockRestore();
    }
    expect(start).toHaveBeenCalledOnce();
    expect(onDismiss).not.toHaveBeenCalled();
    expect(host.querySelector('[role="alertdialog"]')).not.toBeNull();
  });

  it("starts async work before dismissing without waiting for it to settle", async () => {
    const events: string[] = [];
    let finish!: () => void;
    const pending = new Promise<void>((resolve) => {
      finish = resolve;
    });
    const host = mount(
      <ConfirmDialog
        title="Push review"
        message="One exact plan"
        actions={[
          {
            label: "Push exact plan",
            onConfirm: () => {
              events.push("async:start");
              void pending.then(() => events.push("async:finish"));
            },
          },
        ]}
        onDismiss={() => events.push("dismiss")}
      />,
    );

    act(() => actionButton(host).click());
    expect(events).toEqual(["async:start", "dismiss"]);

    finish();
    await pending;
    await Promise.resolve();
    expect(events).toEqual(["async:start", "dismiss", "async:finish"]);
  });
});

describe("countdown confirmation interaction", () => {
  it("pushes immediately on plain Enter and cannot fire again at the timer boundary", () => {
    vi.useFakeTimers();
    const onDismiss = vi.fn();
    const onConfirm = vi.fn();

    function Harness() {
      const [open, setOpen] = useState(true);
      return open ? (
        <ConfirmDialog
          title="Push review"
          message="One exact plan"
          actions={[{ label: "Push exact plan", onConfirm }]}
          countdown={toAct(3)}
          onDismiss={() => {
            onDismiss();
            setOpen(false);
          }}
        />
      ) : null;
    }

    const host = mount(<Harness />);
    const button = actionButton(host);
    expect(button).toBe(document.activeElement);
    const accepted = keyboardActivate(button);

    expect(accepted).toBe(false);
    expect(onDismiss).toHaveBeenCalledTimes(1);
    expect(onConfirm).toHaveBeenCalledTimes(1);
    expect(host.querySelector('[role="alertdialog"]')).toBeNull();

    act(() => vi.advanceTimersByTime(5_000));
    expect(onConfirm).toHaveBeenCalledTimes(1);
  });

  it("applies a complete three-second countdown exactly once", () => {
    vi.useFakeTimers();
    const onDismiss = vi.fn();
    const onConfirm = vi.fn();
    const host = mount(
      <ConfirmDialog
        title="Push review"
        message="One exact plan"
        actions={[{ label: "Push exact plan", onConfirm }]}
        countdown={toAct(3)}
        onDismiss={onDismiss}
      />,
    );

    for (const left of [2, 1]) {
      act(() => vi.advanceTimersByTime(1_000));
      expect(host.textContent).toContain(`Starts on its own in ${left}s`);
      expect(onConfirm).not.toHaveBeenCalled();
    }
    act(() => vi.advanceTimersByTime(1_000));
    expect(onDismiss).toHaveBeenCalledTimes(1);
    expect(onConfirm).toHaveBeenCalledTimes(1);

    act(() => vi.advanceTimersByTime(5_000));
    expect(onDismiss).toHaveBeenCalledTimes(1);
    expect(onConfirm).toHaveBeenCalledTimes(1);
  });

  it("still owns Enter when focus escaped to a control behind the modal", () => {
    const underneath = document.createElement("button");
    const underneathAction = vi.fn();
    underneath.textContent = "Push underneath";
    underneath.addEventListener("click", underneathAction);
    document.body.append(underneath);

    const onDismiss = vi.fn();
    const onConfirm = vi.fn();
    function Harness() {
      const [open, setOpen] = useState(true);
      return open ? (
        <ConfirmDialog
          title="Push review"
          message="One exact plan"
          actions={[{ label: "Push exact plan", onConfirm }]}
          onDismiss={() => {
            onDismiss();
            setOpen(false);
          }}
        />
      ) : null;
    }

    mount(<Harness />);
    act(() => underneath.focus());
    expect(keyboardActivate(underneath)).toBe(false);
    expect(underneathAction).not.toHaveBeenCalled();
    expect(onDismiss).toHaveBeenCalledTimes(1);
    expect(onConfirm).toHaveBeenCalledTimes(1);
  });

  it("cancels on Escape without ever pushing", () => {
    vi.useFakeTimers();
    const onDismiss = vi.fn();
    const onConfirm = vi.fn();

    function Harness() {
      const [open, setOpen] = useState(true);
      return open ? (
        <ConfirmDialog
          title="Push review"
          message="One exact plan"
          actions={[{ label: "Push exact plan", onConfirm }]}
          countdown={toAct(3)}
          onDismiss={() => {
            onDismiss();
            setOpen(false);
          }}
        />
      ) : null;
    }

    const host = mount(<Harness />);
    act(() => {
      document.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }),
      );
      vi.advanceTimersByTime(5_000);
    });

    expect(onDismiss).toHaveBeenCalledTimes(1);
    expect(onConfirm).not.toHaveBeenCalled();
    expect(host.querySelector('[role="alertdialog"]')).toBeNull();
  });

  it("keeps the action under the pointer until its click confirms", () => {
    const onDismiss = vi.fn();
    const onConfirm = vi.fn();

    function Harness() {
      const [open, setOpen] = useState(true);
      return open ? (
        <ConfirmDialog
          title="Push review"
          message="One exact plan"
          actions={[{ label: "Push exact plan", onConfirm }]}
          countdown={toAct(3)}
          onDismiss={() => {
            onDismiss();
            setOpen(false);
          }}
        />
      ) : null;
    }

    const host = mount(<Harness />);
    const button = actionButton(host);
    expect(host.textContent).toContain("Starts on its own in 3s");

    act(() => {
      button.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true }));
    });

    // Pointer engagement must not reflow a centred dialog before the browser completes the
    // click, or the action can move out from under the pointer.
    expect(host.textContent).toContain("Starts on its own in 3s");

    act(() => {
      button.dispatchEvent(new MouseEvent("click", { bubbles: true }));
    });

    expect(onDismiss).toHaveBeenCalledTimes(1);
    expect(onConfirm).toHaveBeenCalledTimes(1);
    expect(host.querySelector('[role="alertdialog"]')).toBeNull();
  });

  it("submits only once when the timer, Enter and a click meet at zero", () => {
    const onDismiss = vi.fn();
    const onConfirm = vi.fn();
    const host = mount(
      <ConfirmDialog
        title="Push review"
        message="One exact plan"
        actions={[{ label: "Push exact plan", onConfirm }]}
        countdown={toAct(0)}
        onDismiss={onDismiss}
      />,
    );

    expect(onDismiss).toHaveBeenCalledTimes(1);
    expect(onConfirm).toHaveBeenCalledTimes(1);

    expect(keyboardActivate(actionButton(host))).toBe(false);
    act(() => {
      actionButton(host).dispatchEvent(new MouseEvent("click", { bubbles: true }));
    });

    expect(onDismiss).toHaveBeenCalledTimes(1);
    expect(onConfirm).toHaveBeenCalledTimes(1);
  });

  it("stops the timer as soon as a person presses Cancel", () => {
    vi.useFakeTimers();
    const onDismiss = vi.fn();
    const onConfirm = vi.fn();
    const host = mount(
      <ConfirmDialog
        title="Push review"
        message="One exact plan"
        actions={[{ label: "Push exact plan", onConfirm }]}
        countdown={toAct(1)}
        onDismiss={onDismiss}
      />,
    );
    const cancel = Array.from(host.querySelectorAll("button")).find(
      (button) => button.textContent === "Cancel",
    );
    if (!cancel) throw new Error("Cancel action was not rendered");

    act(() => {
      cancel.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true }));
      vi.advanceTimersByTime(2_000);
    });

    expect(onConfirm).not.toHaveBeenCalled();
    expect(host.textContent).toContain("Starts on its own in 1s");

    act(() => {
      cancel.dispatchEvent(new MouseEvent("click", { bubbles: true }));
    });
    expect(onDismiss).toHaveBeenCalledTimes(1);
    expect(onConfirm).not.toHaveBeenCalled();
  });
});

describe("countdown hold without a press", () => {
  // Reading a long plan by scrolling it, switching to another app, and hiding the window with
  // the global hotkey reach none of the key or pointer events, yet each means the plan should
  // wait for a person rather than apply while nobody is looking at it.
  it("holds when it opens while the document is already hidden", () => {
    // Press Sync, hide the window while the plan is fetched: the plan lands with nobody there.
    vi.useFakeTimers();
    Object.defineProperty(document, "hidden", { configurable: true, value: true });
    const onConfirm = vi.fn();
    try {
      mount(
        <ConfirmDialog
          title="Push review"
          message="One exact plan"
          actions={[{ label: "Push exact plan", onConfirm }]}
          countdown={toAct(3)}
          onDismiss={() => {}}
        />,
      );
      for (let second = 0; second < 5; second++) act(() => vi.advanceTimersByTime(1_000));
    } finally {
      delete (document as { hidden?: boolean }).hidden;
    }

    expect(onConfirm).not.toHaveBeenCalled();
  });

  it.each([
    ["a wheel or trackpad scroll in the dialog", (panel: Element) =>
      panel.dispatchEvent(new WheelEvent("wheel", { bubbles: true, deltaY: 40 }))],
    ["the window losing focus", () => window.dispatchEvent(new FocusEvent("blur"))],
    ["the document being hidden", () => {
      Object.defineProperty(document, "hidden", { configurable: true, value: true });
      document.dispatchEvent(new Event("visibilitychange"));
    }],
  ] as const)("holds on %s", (_label, hold) => {
    vi.useFakeTimers();
    const onConfirm = vi.fn();
    const host = mount(
      <ConfirmDialog
        title="Push review"
        message="One exact plan"
        actions={[{ label: "Push exact plan", onConfirm }]}
        countdown={toAct(3)}
        onDismiss={() => {}}
      />,
    );
    const panel = host.querySelector('[role="alertdialog"]');
    if (!panel) throw new Error("the confirmation was not rendered");

    try {
      act(() => hold(panel));
      for (let second = 0; second < 5; second++) act(() => vi.advanceTimersByTime(1_000));
    } finally {
      delete (document as { hidden?: boolean }).hidden;
    }

    expect(onConfirm).not.toHaveBeenCalled();
    expect(host.textContent).not.toContain("Starts on its own");
  });
});

describe("automatic report dismissal", () => {
  it("closes an actionless report exactly once when its countdown finishes", () => {
    vi.useFakeTimers();
    const onDismiss = vi.fn();

    function Harness() {
      const [open, setOpen] = useState(true);
      return open ? (
        <ConfirmDialog
          title="All clear"
          message="Nothing needs attention."
          actions={[]}
          dismissLabel="Close"
          countdown={toClose(3)}
          onDismiss={() => {
            onDismiss();
            setOpen(false);
          }}
        />
      ) : null;
    }

    const host = mount(
      <StrictMode>
        <Harness />
      </StrictMode>,
    );
    expect(host.textContent).toContain("Closes automatically in 3s");

    for (const left of [2, 1]) {
      act(() => vi.advanceTimersByTime(1_000));
      expect(host.textContent).toContain(`Closes automatically in ${left}s`);
      expect(onDismiss).not.toHaveBeenCalled();
    }
    act(() => vi.advanceTimersByTime(999));
    expect(onDismiss).not.toHaveBeenCalled();

    act(() => vi.advanceTimersByTime(1));
    expect(onDismiss).toHaveBeenCalledTimes(1);
    expect(host.querySelector('[role="alertdialog"]')).toBeNull();

    act(() => vi.advanceTimersByTime(5_000));
    expect(onDismiss).toHaveBeenCalledTimes(1);
  });

  it("lets manual Close win the timer boundary without dismissing twice", () => {
    vi.useFakeTimers();
    const onDismiss = vi.fn();
    const host = mount(
      <ConfirmDialog
        title="All clear"
        message="Nothing needs attention."
        actions={[]}
        dismissLabel="Close"
        countdown={toClose(1)}
        onDismiss={onDismiss}
      />,
    );
    const close = Array.from(host.querySelectorAll("button")).find(
      (button) => button.textContent === "Close",
    );
    if (!close) throw new Error("Close action was not rendered");

    act(() => {
      close.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true }));
      vi.advanceTimersByTime(2_000);
      close.dispatchEvent(new MouseEvent("click", { bubbles: true }));
    });

    expect(onDismiss).toHaveBeenCalledTimes(1);
  });

  it("keeps the report open after the reader interacts with it", () => {
    vi.useFakeTimers();
    const onDismiss = vi.fn();
    const host = mount(
      <ConfirmDialog
        title="All clear"
        message="Nothing needs attention."
        actions={[]}
        dismissLabel="Close"
        countdown={toClose(1)}
        onDismiss={onDismiss}
      />,
    );

    act(() => {
      document.dispatchEvent(new KeyboardEvent("keydown", { key: "x", bubbles: true }));
      vi.advanceTimersByTime(5_000);
    });

    expect(onDismiss).not.toHaveBeenCalled();
    expect(host.textContent).not.toContain("Closes automatically");
    expect(host.querySelector('[role="alertdialog"]')).not.toBeNull();
  });

  it("does not restart when an unrelated application render replaces the callback", () => {
    vi.useFakeTimers();
    const onDismiss = vi.fn();
    let renderAgain: () => void = () => {};

    function Harness() {
      const [, setRevision] = useState(0);
      const [open, setOpen] = useState(true);
      renderAgain = () => setRevision((revision) => revision + 1);
      return open ? (
        <ConfirmDialog
          title="All clear"
          message="Nothing needs attention."
          actions={[]}
          countdown={toClose(3)}
          onDismiss={() => {
            onDismiss();
            setOpen(false);
          }}
        />
      ) : null;
    }

    mount(<Harness />);
    act(() => vi.advanceTimersByTime(1_000));
    act(() => renderAgain());
    act(() => vi.advanceTimersByTime(1_000));
    act(() => renderAgain());
    act(() => vi.advanceTimersByTime(1_000));

    expect(onDismiss).toHaveBeenCalledTimes(1);
  });

  it("starts from the full duration when an existing report becomes eligible", () => {
    vi.useFakeTimers();
    const onDismiss = vi.fn();
    let enable: () => void = () => {};

    function Harness() {
      const [eligible, setEligible] = useState(false);
      enable = () => setEligible(true);
      return (
        <ConfirmDialog
          title="All clear"
          message="Nothing needs attention."
          actions={[]}
          countdown={eligible ? toClose(3) : null}
          countdownIdentity="same-report"
          onDismiss={onDismiss}
        />
      );
    }

    const host = mount(
      <StrictMode>
        <Harness />
      </StrictMode>,
    );
    expect(host.textContent).not.toContain("Closes automatically");

    act(() => enable());
    expect(host.textContent).toContain("Closes automatically in 3s");
    expect(onDismiss).not.toHaveBeenCalled();

    for (let second = 0; second < 2; second += 1) {
      act(() => vi.advanceTimersByTime(1_000));
      expect(onDismiss).not.toHaveBeenCalled();
    }
    act(() => vi.advanceTimersByTime(1_000));
    expect(onDismiss).toHaveBeenCalledTimes(1);
  });

  it("resets progress and one-shot dismissal for a same-duration replacement report", () => {
    vi.useFakeTimers();
    const onDismiss = vi.fn();
    let replace: () => void = () => {};

    function Harness() {
      const [identity, setIdentity] = useState(1);
      replace = () => setIdentity((current) => current + 1);
      return (
        <ConfirmDialog
          title="All clear"
          message={`Report ${identity}`}
          actions={[]}
          countdown={toClose(3)}
          countdownIdentity={identity}
          onDismiss={onDismiss}
        />
      );
    }

    const host = mount(
      <StrictMode>
        <Harness />
      </StrictMode>,
    );
    act(() => vi.advanceTimersByTime(1_000));
    expect(host.textContent).toContain("Closes automatically in 2s");

    act(() => replace());
    expect(host.textContent).toContain("Report 2");
    expect(host.textContent).toContain("Closes automatically in 3s");

    for (let second = 0; second < 2; second += 1) {
      act(() => vi.advanceTimersByTime(1_000));
      expect(onDismiss).not.toHaveBeenCalled();
    }
    act(() => vi.advanceTimersByTime(1_000));
    expect(onDismiss).toHaveBeenCalledTimes(1);

    act(() => replace());
    expect(host.textContent).toContain("Report 3");
    expect(host.textContent).toContain("Closes automatically in 3s");
    for (let second = 0; second < 3; second += 1) {
      act(() => vi.advanceTimersByTime(1_000));
    }
    expect(onDismiss).toHaveBeenCalledTimes(2);
  });

  it("holds a covered report instead of closing it behind the top dialog", () => {
    vi.useFakeTimers();
    const outerDismiss = vi.fn();
    const innerDismiss = vi.fn();

    function Harness() {
      const [innerOpen, setInnerOpen] = useState(true);
      return (
        <>
          <ConfirmDialog
            title="Outer all clear"
            message="Outer"
            actions={[]}
            countdown={toClose(1)}
            onDismiss={outerDismiss}
          />
          {innerOpen ? (
            <ConfirmDialog
              title="Inner review"
              message="Inner"
              actions={[]}
              onDismiss={() => {
                innerDismiss();
                setInnerOpen(false);
              }}
            />
          ) : null}
        </>
      );
    }

    mount(<Harness />);
    act(() => vi.advanceTimersByTime(2_000));
    expect(outerDismiss).not.toHaveBeenCalled();

    act(() => {
      document.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }),
      );
    });
    expect(innerDismiss).toHaveBeenCalledTimes(1);

    act(() => vi.advanceTimersByTime(5_000));
    expect(outerDismiss).not.toHaveBeenCalled();
  });
});

describe("dialog keyboard ownership", () => {
  it.each([
    ["Meta+Enter", { metaKey: true }, undefined],
    ["Ctrl+Enter", { ctrlKey: true }, undefined],
    ["Alt+Enter", { altKey: true }, undefined],
    ["Shift+Enter", { shiftKey: true }, undefined],
    ["repeated Enter", { repeat: true }, undefined],
    ["composing Enter", { isComposing: true }, undefined],
    ["legacy IME Enter", {}, 229],
  ] as const)("blocks %s and holds its countdown", (_label, init, legacyKeyCode) => {
    vi.useFakeTimers();
    const onDismiss = vi.fn();
    const onConfirm = vi.fn();
    const host = mount(
      <ConfirmDialog
        title="Push review"
        message="One exact plan"
        actions={[{ label: "Push exact plan", onConfirm }]}
        countdown={toAct(1)}
        onDismiss={onDismiss}
      />,
    );
    const button = actionButton(host);

    expect(keyboardActivate(button, init, legacyKeyCode)).toBe(false);

    act(() => vi.advanceTimersByTime(2_000));
    expect(onDismiss).not.toHaveBeenCalled();
    expect(onConfirm).not.toHaveBeenCalled();

    expect(keyboardActivate(button)).toBe(false);
    expect(onDismiss).toHaveBeenCalledTimes(1);
    expect(onConfirm).toHaveBeenCalledTimes(1);
  });

  it.each(["peer choices", "danger only", "no actions"] as const)(
    "blocks escaped Enter when the top dialog has %s",
    (variant) => {
      const underneath = document.createElement("button");
      const underneathAction = vi.fn();
      const dialogAction = vi.fn();
      underneath.textContent = "Underlying action";
      underneath.addEventListener("click", underneathAction);
      document.body.append(underneath);

      const actions =
        variant === "peer choices"
          ? [
              { label: "Merge", onConfirm: dialogAction },
              { label: "Rebase", onConfirm: dialogAction },
            ]
          : variant === "danger only"
            ? [{ label: "Delete", danger: true as const, onConfirm: dialogAction }]
            : [];
      const host = mount(
        <ConfirmDialog
          title="Top review"
          message="Nothing implicit"
          actions={actions}
          autoFocusAction={variant !== "peer choices"}
          onDismiss={vi.fn()}
        />,
      );

      act(() => underneath.focus());
      expect(keyboardActivate(underneath)).toBe(false);
      expect(underneathAction).not.toHaveBeenCalled();
      expect(dialogAction).not.toHaveBeenCalled();
      expect(host.querySelector('[role="alertdialog"]')).not.toBeNull();
    },
  );

  it("confirms only the top-most nested dialog on each Enter", () => {
    const outerDismiss = vi.fn();
    const outerConfirm = vi.fn();
    const innerDismiss = vi.fn();
    const innerConfirm = vi.fn();

    function Harness() {
      const [outerOpen, setOuterOpen] = useState(true);
      const [innerOpen, setInnerOpen] = useState(true);
      return (
        <>
          {outerOpen ? (
            <ConfirmDialog
              title="Outer dialog"
              message="Outer"
              actions={[{ label: "Push outer", onConfirm: outerConfirm }]}
              onDismiss={() => {
                outerDismiss();
                setOuterOpen(false);
              }}
            />
          ) : null}
          {innerOpen ? (
            <ConfirmDialog
              title="Inner dialog"
              message="Inner"
              actions={[{ label: "Push inner", onConfirm: innerConfirm }]}
              onDismiss={() => {
                innerDismiss();
                setInnerOpen(false);
              }}
            />
          ) : null}
        </>
      );
    }

    const host = mount(<Harness />);
    expect(keyboardActivate(actionButton(host))).toBe(false);
    expect(innerDismiss).toHaveBeenCalledTimes(1);
    expect(innerConfirm).toHaveBeenCalledTimes(1);
    expect(outerDismiss).not.toHaveBeenCalled();
    expect(outerConfirm).not.toHaveBeenCalled();

    expect(keyboardActivate(actionButton(host))).toBe(false);
    expect(outerDismiss).toHaveBeenCalledTimes(1);
    expect(outerConfirm).toHaveBeenCalledTimes(1);
  });

  it("keeps Enter on a deliberately focused non-default action", () => {
    const onDismiss = vi.fn();
    const defaultAction = vi.fn();
    const chosenAction = vi.fn();
    const host = mount(
      <ConfirmDialog
        title="Reset branch?"
        message="Choose how"
        actions={[
          { label: "Soft reset", onConfirm: defaultAction },
          { label: "Mixed reset", onConfirm: chosenAction },
        ]}
        onDismiss={onDismiss}
      />,
    );
    const mixed = Array.from(host.querySelectorAll("button")).find(
      (button) => button.textContent === "Mixed reset",
    );
    if (!mixed) throw new Error("Mixed reset action was not rendered");

    act(() => mixed.focus());
    expect(keyboardActivate(mixed)).toBe(true);
    expect(onDismiss).toHaveBeenCalledTimes(1);
    expect(defaultAction).not.toHaveBeenCalled();
    expect(chosenAction).toHaveBeenCalledTimes(1);
  });

  it("holds a covered dialog's countdown instead of firing behind it", () => {
    vi.useFakeTimers();
    const outerDismiss = vi.fn();
    const outerConfirm = vi.fn();
    const innerDismiss = vi.fn();

    function Harness() {
      const [outerOpen, setOuterOpen] = useState(true);
      const [innerOpen, setInnerOpen] = useState(true);
      return (
        <>
          {outerOpen ? (
            <ConfirmDialog
              title="Outer push"
              message="Outer"
              actions={[{ label: "Push outer", onConfirm: outerConfirm }]}
              countdown={toAct(1)}
              onDismiss={() => {
                outerDismiss();
                setOuterOpen(false);
              }}
            />
          ) : null}
          {innerOpen ? (
            <ConfirmDialog
              title="Inner review"
              message="Inner"
              actions={[]}
              onDismiss={() => {
                innerDismiss();
                setInnerOpen(false);
              }}
            />
          ) : null}
        </>
      );
    }

    const host = mount(<Harness />);
    expect(outerConfirm).not.toHaveBeenCalled();

    const coveredOuterAction = actionButton(host);
    act(() => coveredOuterAction.focus());
    expect(keyboardActivate(coveredOuterAction)).toBe(false);
    expect(innerDismiss).not.toHaveBeenCalled();
    expect(outerConfirm).not.toHaveBeenCalled();

    act(() => vi.advanceTimersByTime(2_000));
    expect(outerConfirm).not.toHaveBeenCalled();

    act(() => {
      document.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }),
      );
    });
    expect(innerDismiss).toHaveBeenCalledTimes(1);
    expect(outerConfirm).not.toHaveBeenCalled();

    act(() => vi.advanceTimersByTime(5_000));
    expect(outerDismiss).not.toHaveBeenCalled();
    expect(outerConfirm).not.toHaveBeenCalled();
  });

  it("dismisses only the top-most nested dialog on each Escape", () => {
    const outerDismiss = vi.fn();
    const innerDismiss = vi.fn();

    function Harness() {
      const [outerOpen, setOuterOpen] = useState(true);
      const [innerOpen, setInnerOpen] = useState(true);
      return (
        <>
          {outerOpen ? (
            <ConfirmDialog
              title="Outer dialog"
              message="Outer"
              actions={[]}
              onDismiss={() => {
                outerDismiss();
                setOuterOpen(false);
              }}
            />
          ) : null}
          {innerOpen ? (
            <ConfirmDialog
              title="Inner dialog"
              message="Inner"
              actions={[]}
              onDismiss={() => {
                innerDismiss();
                setInnerOpen(false);
              }}
            />
          ) : null}
        </>
      );
    }

    const host = mount(<Harness />);
    act(() => {
      document.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }),
      );
    });

    expect(innerDismiss).toHaveBeenCalledTimes(1);
    expect(outerDismiss).not.toHaveBeenCalled();
    expect(host.textContent).toContain("Outer dialog");
    expect(host.textContent).not.toContain("Inner dialog");

    act(() => {
      document.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }),
      );
    });
    expect(outerDismiss).toHaveBeenCalledTimes(1);
  });

  it("leaves initial focus on Cancel when the only action is dangerous", () => {
    const onDismiss = vi.fn();
    const onConfirm = vi.fn();
    mount(
      <ConfirmDialog
        title="Delete branch"
        message="This cannot be undone"
        actions={[{ label: "Delete", danger: true, onConfirm }]}
        onDismiss={onDismiss}
      />,
    );

    const focused = document.activeElement as HTMLButtonElement;
    expect(focused.textContent).toBe("Cancel");

    act(() => {
      focused.click();
    });
    expect(onDismiss).toHaveBeenCalledTimes(1);
    expect(onConfirm).not.toHaveBeenCalled();
  });

  it("names the prompt's field after the dialog's visible title", () => {
    const host = mount(
      <PromptDialog defaultChoice={0}
        title="New branch"
        message="Choose a name"
        fields={[{ placeholder: "branch-name", required: true }]}
        actions={[{ label: "Create", onConfirm: vi.fn() }]}
        onDismiss={vi.fn()}
      />,
    );
    const input = host.querySelector("input");
    const labelId = input?.getAttribute("aria-labelledby");
    expect(labelId).toBeTruthy();
    expect(host.ownerDocument.getElementById(labelId!)?.textContent).toBe("New branch");
  });

  it("does not submit a prompt while Enter is completing an IME composition", () => {
    const onDismiss = vi.fn();
    const onConfirm = vi.fn();
    const host = mount(
      <PromptDialog defaultChoice={0}
        title="New branch"
        message="Choose a name"
        fields={[{ placeholder: "branch-name", initial: "feature/input", required: true }]}
        actions={[{ label: "Create", onConfirm: (values) => onConfirm(values[0]) }]}
        onDismiss={onDismiss}
      />,
    );
    const input = host.querySelector("input");
    if (!input) throw new Error("Prompt input was not rendered");

    const composingEscape = new KeyboardEvent("keydown", {
      key: "Escape",
      bubbles: true,
      cancelable: true,
    });
    Object.defineProperty(composingEscape, "isComposing", { value: true });
    act(() => {
      input.dispatchEvent(composingEscape);
    });
    expect(onDismiss).not.toHaveBeenCalled();

    const composingEnter = new KeyboardEvent("keydown", {
      key: "Enter",
      bubbles: true,
      cancelable: true,
    });
    Object.defineProperty(composingEnter, "isComposing", { value: true });
    act(() => {
      input.dispatchEvent(composingEnter);
    });
    expect(onDismiss).not.toHaveBeenCalled();
    expect(onConfirm).not.toHaveBeenCalled();

    act(() => {
      input.dispatchEvent(
        new KeyboardEvent("keydown", {
          key: "Enter",
          metaKey: true,
          bubbles: true,
          cancelable: true,
        }),
      );
      input.dispatchEvent(
        new KeyboardEvent("keydown", {
          key: "Enter",
          repeat: true,
          bubbles: true,
          cancelable: true,
        }),
      );
    });
    expect(onDismiss).not.toHaveBeenCalled();
    expect(onConfirm).not.toHaveBeenCalled();

    act(() => {
      input.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }),
      );
    });
    expect(onDismiss).toHaveBeenCalledTimes(1);
    expect(onConfirm).toHaveBeenCalledWith("feature/input");
    expect(onConfirm.mock.invocationCallOrder[0]!).toBeLessThan(
      onDismiss.mock.invocationCallOrder[0]!,
    );
  });
});

describe("dialog focus lifecycle", () => {
  it("restores a confirmation opener captured before action autofocus", () => {
    const opener = document.createElement("button");
    opener.textContent = "Open confirmation";
    document.body.append(opener);
    opener.focus();

    function Harness() {
      const [open, setOpen] = useState(true);
      return open ? (
        <ConfirmDialog
          title="Push review"
          message="One exact plan"
          actions={[{ label: "Push exact plan", onConfirm: vi.fn() }]}
          onDismiss={() => setOpen(false)}
        />
      ) : null;
    }

    mount(<Harness />);
    expect(actionButton(document.body)).toBe(document.activeElement);
    act(() => {
      document.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }),
      );
    });
    expect(document.activeElement).toBe(opener);
  });

  it("restores a prompt opener captured before input autofocus", () => {
    const opener = document.createElement("button");
    opener.textContent = "Open prompt";
    document.body.append(opener);
    opener.focus();

    function Harness() {
      const [open, setOpen] = useState(true);
      return open ? (
        <PromptDialog defaultChoice={0}
          title="New branch"
          message="Choose a name"
          fields={[{ placeholder: "branch-name", required: true }]}
          actions={[{ label: "Create", onConfirm: vi.fn() }]}
          onDismiss={() => setOpen(false)}
        />
      ) : null;
    }

    const host = mount(<Harness />);
    expect(document.activeElement).toBe(host.querySelector("input"));
    const cancel = Array.from(host.querySelectorAll("button")).find(
      (button) => button.textContent === "Cancel",
    );
    if (!cancel) throw new Error("Prompt cancel action was not rendered");
    act(() => cancel.click());
    expect(document.activeElement).toBe(opener);
  });

  it("restores each nested dialog owner before returning to the external opener", () => {
    const opener = document.createElement("button");
    opener.textContent = "Open outer";
    document.body.append(opener);
    opener.focus();

    function OuterDialog({ close }: { close: () => void }) {
      const [innerOpen, setInnerOpen] = useState(false);
      useDialogKeyboardOwnership(close);
      return (
        <DialogShell title="Outer dialog" onDismiss={close}>
          <button type="button" onClick={() => setInnerOpen(true)}>
            Open inner
          </button>
          {innerOpen ? (
            <PromptDialog defaultChoice={0}
              title="Inner dialog"
              message="Choose a name"
              fields={[{ placeholder: "name", required: true }]}
              actions={[{ label: "Create", onConfirm: vi.fn() }]}
              onDismiss={() => setInnerOpen(false)}
            />
          ) : null}
        </DialogShell>
      );
    }

    function Harness() {
      const [open, setOpen] = useState(true);
      return open ? <OuterDialog close={() => setOpen(false)} /> : null;
    }

    const host = mount(<Harness />);
    const openInner = Array.from(host.querySelectorAll("button")).find(
      (button) => button.textContent === "Open inner",
    );
    if (!openInner) throw new Error("Nested dialog trigger was not rendered");
    expect(document.activeElement).toBe(openInner);

    act(() => openInner.click());
    expect(document.activeElement).toBe(host.querySelector("input"));

    act(() => {
      document.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }),
      );
    });
    expect(document.activeElement).toBe(openInner);

    act(() => {
      document.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }),
      );
    });
    expect(document.activeElement).toBe(opener);
  });
});
