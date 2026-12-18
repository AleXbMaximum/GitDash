// Modal focus and dismissal are centralized because every feature layer makes the same
// accessibility and nested-dialog promises.

import { useEffect, useId, useRef, useState } from "react";
import {
  COMMAND_SCOPE_PRIORITY,
  DISMISS_COMMAND,
  dispatchCommand,
  useCommandScope,
} from "@/shared/ui/command-scope/CommandScope";

/** Own the frontmost dialog's dismissal and optional default keyboard action. */
export function useDialogKeyboardOwnership(
  onDismiss: () => void,
  defaultConfirm?: { ownerId: string; run?: () => void },
) {
  const scope = useCommandScope([{ id: DISMISS_COMMAND, run: onDismiss }], {
    blocksUnhandled: true,
    priority: COMMAND_SCOPE_PRIORITY.overlay,
  });
  const latestScope = useRef(scope);
  const latestDefaultConfirm = useRef(defaultConfirm);
  latestScope.current = scope;
  latestDefaultConfirm.current = defaultConfirm;

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!latestScope.current.isTop()) return;
      if (e.key === "Escape" && isPlainCompletedKey(e)) {
        e.preventDefault();
        e.stopImmediatePropagation();
        dispatchCommand(DISMISS_COMMAND);
        return;
      }
      const confirm = latestDefaultConfirm.current;
      if (e.key !== "Enter" || !confirm) return;
      const claim = defaultConfirmClaim(e.target, confirm.ownerId);
      if (claim === "other-control") return;

      // Own native button activation even for an invalid Enter. Otherwise the WebView may still
      // synthesize a click after we reject a modified, repeated or composing keydown.
      e.preventDefault();
      if (!isPlainCompletedKey(e)) {
        // An escaped target may have its own keydown handler as well as a native click. Stop it
        // at the modal boundary while still allowing this document's countdown listener to
        // observe the key and hold.
        if (claim === "outside") e.stopPropagation();
        return;
      }
      e.stopImmediatePropagation();
      confirm.run?.();
    };
    document.addEventListener("keydown", onKey, true);
    return () => document.removeEventListener("keydown", onKey, true);
  }, []);

  return scope;
}

/** Preserve the ordinary meaning of Enter after someone deliberately focuses another control.
 * The marked default button is handled explicitly; focus outside this dialog also confirms
 * instead of activating an obscured control underneath the modal.
 */
function defaultConfirmClaim(
  target: EventTarget | null,
  ownerId: string,
): "default" | "outside" | "other-control" {
  if (!(target instanceof Element)) return "outside";
  const owner = target.closest("[data-dialog-keyboard-owner]");
  if (owner?.getAttribute("data-dialog-keyboard-owner") !== ownerId) return "outside";
  const interactive = target.closest(
    'button, a[href], input, textarea, select, [contenteditable]:not([contenteditable="false"]), [tabindex]:not([tabindex="-1"])',
  );
  if (interactive === null || interactive.hasAttribute("data-dialog-default-action")) {
    return "default";
  }
  return "other-control";
}

function isPlainCompletedKey(event: KeyboardEvent): boolean {
  return (
    !event.metaKey &&
    !event.ctrlKey &&
    !event.altKey &&
    !event.shiftKey &&
    !event.repeat &&
    !event.isComposing &&
    event.keyCode !== 229
  );
}

/// Keep Tab inside this layer, and hand focus back when it goes.
///
/// Without it Tab walks straight out of the dialog and into the repository list underneath —
/// which is still focusable, still operable by keyboard, and completely invisible behind the
/// scrim. That is the difference between a modal and something merely drawn on top, and it
/// is what `aria-modal` promises to anyone listening through a screen reader.
///
/// Returning focus to whatever opened the layer is the other half of the convention: dismiss
/// a dialog and the caret goes back where it came from, not to the top of the window.
export function useFocusTrap<T extends HTMLElement>() {
  const ref = useRef<T>(null);
  const returnFocusTarget = useRef<HTMLElement | null>(null);
  const capturedReturnFocus = useRef(false);
  if (!capturedReturnFocus.current && typeof document !== "undefined") {
    returnFocusTarget.current =
      document.activeElement instanceof HTMLElement ? document.activeElement : null;
    capturedReturnFocus.current = true;
  }

  useEffect(() => {
    const node = ref.current;
    if (!node) return;

    // Recomputed per keystroke rather than cached: the contents change as the operation runs
    // (buttons disable, the spinner appears), and a stale list would trap focus on something
    // that can no longer take it.
    const focusable = () =>
      Array.from(
        node.querySelectorAll<HTMLElement>(
          'button:not(:disabled), a[href], input:not(:disabled), textarea:not(:disabled), select:not(:disabled), [tabindex]:not([tabindex="-1"])',
        ),
      ).filter((el) => el.offsetParent !== null);

    // React's `autoFocus` runs during commit. Preserve that deliberate default when it is
    // inside the dialog; otherwise focus the safe first control (normally Cancel).
    if (!node.contains(document.activeElement)) focusable()[0]?.focus();

    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Tab") return;
      const items = focusable();
      const first = items[0];
      const last = items[items.length - 1];
      if (!first || !last) return;
      const active = document.activeElement;
      // Focus escaping the layer entirely is the case that matters most — it is how the list
      // underneath becomes reachable — so it is caught alongside the two wrap-around edges.
      if (!node.contains(active)) {
        e.preventDefault();
        (e.shiftKey ? last : first).focus();
      } else if (e.shiftKey && active === first) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && active === last) {
        e.preventDefault();
        first.focus();
      }
    };

    // Capture, for the same reason the Escape handler above uses it: this has to win over
    // anything the layer underneath has bound on document.
    document.addEventListener("keydown", onKey, true);
    return () => {
      document.removeEventListener("keydown", onKey, true);
      const target = returnFocusTarget.current;
      if (target && canRestoreFocus(target)) target.focus();
    };
  }, []);

  return ref;
}

function canRestoreFocus(target: HTMLElement): boolean {
  if (
    !target.isConnected ||
    target.matches(":disabled") ||
    target.closest("[hidden], [inert]") !== null ||
    !target.matches(
      'button, a[href], input, textarea, select, summary, [contenteditable]:not([contenteditable="false"]), [tabindex]',
    )
  ) {
    return false;
  }
  for (let node: HTMLElement | null = target; node; node = node.parentElement) {
    const style = getComputedStyle(node);
    if (style.display === "none" || style.visibility === "hidden") return false;
  }
  return true;
}

export interface ConfirmAction {
  label: string;
  onConfirm: () => void;
  danger?: boolean;
  disabled?: boolean;
  /** Keep this dialog owner mounted while the action advances to another review state. */
  dismissOnConfirm?: boolean;
}

/**
 * Counts a dialog callback down to zero without letting an unattended layer act from behind
 * another dialog.
 *
 * Any key, any completed click, any wheel scroll, and the window losing focus or being hidden
 * hold it for good: each means a person is reading, or nobody is. Waiting for `click` before
 * changing the layout is important: hiding a countdown on `pointerdown` can move this centred
 * dialog before the pointer comes back up and swallow the very button press the user just made.
 *
 * Both automatic confirmation and automatic dismissal use this clock. Their eligibility stays
 * separate below: one may press only a safe default action, while the other may close only a
 * report with no actions at all.
 */
function useHeldCountdown(
  seconds: number | undefined,
  onElapsed: (() => void) | undefined,
  isTop: () => boolean,
  identity: unknown,
): number | null {
  const effectiveSeconds = onElapsed === undefined ? undefined : seconds;
  const [left, setLeft] = useState(effectiveSeconds ?? 0);
  const [held, setHeld] = useState(false);
  // Pointer engagement must stop the timer immediately, but changing state on pointerdown
  // reflows the centred dialog before the browser has decided whether that press is a click.
  // The ref is the safety gate; `held` catches up only after a completed click.
  const heldImmediately = useRef(false);
  const configuration = useRef({ identity, seconds: effectiveSeconds });
  const configurationChanged =
    !Object.is(configuration.current.identity, identity) ||
    configuration.current.seconds !== effectiveSeconds;
  if (configurationChanged) {
    // Adjust during render so a newly eligible report cannot commit an elapsed effect against
    // the previous report's zero. React discards this render and retries with the reset state;
    // the derived values also cover the same-value case where no state update is needed.
    configuration.current = { identity, seconds: effectiveSeconds };
    heldImmediately.current = false;
    setLeft(effectiveSeconds ?? 0);
    setHeld(false);
  }
  const currentLeft = configurationChanged ? (effectiveSeconds ?? 0) : left;
  const currentHeld = configurationChanged ? false : held;
  const isTopNow = useRef(isTop);
  isTopNow.current = isTop;
  const latestOnElapsed = useRef(onElapsed);
  latestOnElapsed.current = onElapsed;
  const running = effectiveSeconds !== undefined && !currentHeld;

  useEffect(() => {
    if (!running) return;
    const stopNow = () => {
      if (!isTopNow.current()) return;
      heldImmediately.current = true;
    };
    const showHeld = () => {
      if (!isTopNow.current()) return;
      stopNow();
      setHeld(true);
    };
    // A plan can finish building after the window was hidden, so hidden-at-start holds too.
    const holdWhenHidden = () => {
      if (document.hidden) showHeld();
    };
    holdWhenHidden();
    // Capture, like the Escape and Tab handlers above, and on document rather than the panel.
    // Pointerdown stops the write synchronously through the ref without changing layout. Click
    // is already targeted, so it can safely reveal the held state before the button acts.
    document.addEventListener("keydown", showHeld, true);
    document.addEventListener("pointerdown", stopNow, true);
    document.addEventListener("pointercancel", showHeld, true);
    document.addEventListener("click", showHeld, true);
    document.addEventListener("wheel", showHeld, { capture: true, passive: true });
    document.addEventListener("visibilitychange", holdWhenHidden);
    window.addEventListener("blur", showHeld);
    return () => {
      document.removeEventListener("keydown", showHeld, true);
      document.removeEventListener("pointerdown", stopNow, true);
      document.removeEventListener("pointercancel", showHeld, true);
      document.removeEventListener("click", showHeld, true);
      document.removeEventListener("wheel", showHeld, true);
      document.removeEventListener("visibilitychange", holdWhenHidden);
      window.removeEventListener("blur", showHeld);
    };
  }, [running, identity]);

  useEffect(() => {
    if (!running) return;
    if (currentLeft > 0) {
      const tick = setTimeout(() => {
        if (heldImmediately.current) return;
        if (!isTopNow.current()) {
          heldImmediately.current = true;
          setHeld(true);
          return;
        }
        setLeft((n) => n - 1);
      }, 1000);
      return () => clearTimeout(tick);
    }
    if (heldImmediately.current) return;
    if (!isTopNow.current()) {
      heldImmediately.current = true;
      setHeld(true);
      return;
    }
    latestOnElapsed.current?.();
  }, [running, currentLeft, identity]);

  return running ? currentLeft : null;
}

/**
 * The scrim, the framed panel and the title every dialog in this app puts around its content.
 *
 * `describedById` names an id rendered inside `children`: `aria-describedby` sits on the panel
 * but has to point at the description, and only the caller knows which element that is.
 */
export function DialogShell({
  title,
  role = "dialog",
  onDismiss,
  dismissOnBackdrop = true,
  describedById,
  keyboardOwnerId,
  className,
  children,
}: {
  title: React.ReactNode;
  role?: "dialog" | "alertdialog";
  onDismiss: () => void;
  /// Whether a click on the backdrop closes it. False where the dialog holds something a
  /// stray click should not discard.
  dismissOnBackdrop?: boolean;
  describedById?: string;
  /// Identifies the confirmation that owns document-level Enter when focus escaped its frame.
  keyboardOwnerId?: string;
  /// An extra class on the panel, for a dialog whose contents need different room — a
  /// transcript wants width and its own scroll. It is added to `.dialog` rather than
  /// replacing it, so the shell's frame, focus trap and aria contract come along.
  className?: string;
  children: React.ReactNode;
}) {
  const labelId = useId();
  const trap = useFocusTrap<HTMLDivElement>();

  return (
    // stopPropagation is mandatory: these dialogs are nested **inside** the detail popup's
    // scrim, and without it a click on Cancel would close the detail popup too.
    <div
      className="scrim"
      onMouseDown={(e) => {
        e.stopPropagation();
        if (dismissOnBackdrop) onDismiss();
      }}
    >
      <div
        ref={trap}
        className={className ? `dialog ${className}` : "dialog"}
        role={role}
        aria-modal="true"
        aria-labelledby={labelId}
        aria-describedby={describedById}
        data-dialog-keyboard-owner={keyboardOwnerId}
        onMouseDown={(e) => e.stopPropagation()}
      >
        <h2 id={labelId} className="dialog-title">
          {title}
        </h2>
        {children}
      </div>
    </div>
  );
}

/** The end of a dialog that nobody touches. */
export interface DialogCountdown {
  seconds: number;
  /**
   * `act` presses the safe default action. It rides on the same index Enter lands on, so a danger
   * button and a dialog of peer choices can never be the one that fires. `close` closes a report,
   * and is ignored whenever there are actions: a question, blocker or recovery receipt must not
   * disappear merely because a caller passed the wrong countdown.
   */
  then: "act" | "close";
  /** Said meanwhile, with `{left}` for the seconds that are left. */
  text: string;
}

/**
 * A confirmation or compact result dialog. A confirmation's title is a question and its body
 * says what pressing the button will do; an actionless result instead has one dismiss button.
 *
 * A string body renders as pre-wrap, because those explanations carry repository lists one per
 * line and squashing them into a paragraph is the same as not writing them. A composed body
 * lays itself out instead — a plan with a row per repository has structure that no amount of
 * line breaking in a single string can express.
 */
export function ConfirmDialog({
  title,
  message,
  actions,
  dismissLabel = "Cancel",
  autoFocusAction = true,
  defaultChoice,
  countdown = null,
  countdownIdentity,
  dismissDisabled = false,
  className,
  onDismiss,
}: {
  title: string;
  message: React.ReactNode;
  actions: ConfirmAction[];
  /// What the button that closes without acting says. "Cancel" is right whenever there is
  /// something to call off; a dialog that only reports what has already happened has nothing
  /// to cancel, and offering the word suggests the thing could still be taken back.
  dismissLabel?: string;
  /** Leave initial focus on the dismiss button when the actions are peer policies rather than
   *  one operation with a safe default. */
  autoFocusAction?: boolean;
  defaultChoice?: number | null;
  /// What happens on its own if nobody touches the dialog.
  countdown?: DialogCountdown | null;
  /// Stable identity of the reviewed plan or report. A replacement resets countdown progress,
  /// input holds, and the one-shot gates even when it uses the same duration and component.
  countdownIdentity?: unknown;
  /** Hold the modal in place while a non-cancellable host mutation is being verified. */
  dismissDisabled?: boolean;
  /// An extra class on the panel, for a body that needs different room.
  className?: string;
  onDismiss: () => void;
}) {
  const descriptionId = useId();
  const keyboardOwnerId = useId();

  // Which safe action Enter lands on. Danger is never an initial default, including when it
  // is the dialog's only action: in that case Cancel keeps focus so a reflexive Enter cannot
  // delete, reset, or discard anything.
  const choice = defaultChoice === undefined
    ? (autoFocusAction ? actions.findIndex((action) => !action.disabled && !action.danger) : -1)
    : (defaultChoice ?? -1);
  const selected = actions[choice];
  const focusIndex = selected && !selected.danger && !selected.disabled ? choice : -1;
  const cancel = useRef<HTMLButtonElement>(null);
  const focusCancelForDanger =
    autoFocusAction && actions.length === 1 && actions[0]?.danger === true;
  const focusCancel = focusCancelForDanger || dismissDisabled;
  useEffect(() => {
    if (focusCancel) cancel.current?.focus();
  }, [focusCancel]);

  // Every way out shares one gate. Besides ordinary double-clicks, this covers the boundary
  // where a person closes an all-clear report just as its dismissal timer reaches zero.
  const dismissed = useRef(false);
  const pressed = useRef(false);
  const currentIdentity = useRef(countdownIdentity);
  if (!Object.is(currentIdentity.current, countdownIdentity)) {
    currentIdentity.current = countdownIdentity;
    dismissed.current = false;
    pressed.current = false;
  }
  const latestOnDismiss = useRef(onDismiss);
  latestOnDismiss.current = onDismiss;
  const dismiss = () => {
    if (dismissDisabled || dismissed.current) return;
    dismissed.current = true;
    try {
      latestOnDismiss.current();
    } catch (error) {
      dismissed.current = false;
      throw error;
    }
  };

  // Manual clicks and the zero-second confirmation timer share one action gate, too.
  const press = (action: ConfirmAction) => {
    if (pressed.current) return;
    pressed.current = true;
    try {
      // Start the action while its reviewed inputs are still mounted. Async work begins
      // synchronously; dismissal follows only after that hand-off succeeds.
      action.onConfirm();
    } catch (error) {
      pressed.current = false;
      throw error;
    }
    if (action.dismissOnConfirm !== false) dismiss();
  };
  // Riding the focused index gives the countdown its safety rules for free: only an enabled,
  // non-danger default can fire. Peer-policy callers opt out of autofocus, and danger actions
  // never receive either an implicit Enter or a countdown.
  const focused = focusIndex >= 0 ? actions[focusIndex] : undefined;
  const autoAction = focused?.danger === true ? undefined : focused;
  const keyboardOwnership = useDialogKeyboardOwnership(
    dismiss,
    {
      ownerId: keyboardOwnerId,
      run: autoAction ? () => press(autoAction) : undefined,
    },
  );
  const actsIn = useHeldCountdown(
    countdown?.then === "act" ? countdown.seconds : undefined,
    autoAction ? () => press(autoAction) : undefined,
    keyboardOwnership.isTop,
    countdownIdentity,
  );
  const closesIn = useHeldCountdown(
    countdown?.then === "close" ? countdown.seconds : undefined,
    actions.length === 0 ? dismiss : undefined,
    keyboardOwnership.isTop,
    countdownIdentity,
  );
  const left = actsIn ?? closesIn;

  return (
    <DialogShell
      title={title}
      role="alertdialog"
      onDismiss={dismiss}
      describedById={descriptionId}
      keyboardOwnerId={keyboardOwnerId}
      className={className}
    >
      <div
        id={descriptionId}
        className={typeof message === "string" ? "dialog-message" : "dialog-body"}
      >
        {message}
      </div>
      {countdown === null || left === null ? null : (
        <div className="dialog-countdown" role="status">
          {countdown.text.replace("{left}", String(left))}
        </div>
      )}
      <div className="dialog-actions">
        <button
          ref={cancel}
          type="button"
          className="btn"
          aria-disabled={dismissDisabled || undefined}
          onClick={dismiss}
        >
          {dismissLabel}
        </button>
        {actions.map((a, i) => (
          <button
            key={a.label}
            type="button"
            className={`btn ${a.danger ? "btn-danger" : "btn-primary"}`}
            disabled={a.disabled}
            autoFocus={i === focusIndex}
            data-dialog-default-action={i === focusIndex ? "true" : undefined}
            onClick={() => press(a)}
          >
            {a.label}
            {actsIn === null || a !== autoAction ? null : (
              <span className="btn-countdown">{actsIn}</span>
            )}
          </button>
        ))}
      </div>
    </DialogShell>
  );
}

export interface PromptField {
  /** What a screen reader calls it; without one, the dialog's title names it. */
  label?: string | null;
  placeholder: string;
  initial?: string;
  /** No action can be taken while it is empty. */
  required?: boolean;
}

export interface PromptAction {
  label: string;
  /** Said on hover. */
  hint?: string | null;
  disabled?: boolean;
  onConfirm: (values: string[]) => void;
}

/**
 * A dialog that asks for a name or a few lines — a new branch, a tag, a workspace. Same shell
 * as ConfirmDialog. The actions follow Cancel in order and the last is the default: Enter in any
 * field presses it, and every action stays disabled while a required field is empty.
 */
export function PromptDialog({
  defaultChoice,
  title,
  message,
  fields,
  actions,
  disabled = false,
  onDismiss,
}: {
  title: string;
  message: string;
  defaultChoice: number | null;
  fields: readonly PromptField[];
  actions: readonly PromptAction[];
  disabled?: boolean;
  onDismiss: () => void;
}) {
  const [values, setValues] = useState(() => fields.map((field) => field.initial ?? ""));
  const titleId = useId();
  useDialogKeyboardOwnership(onDismiss);

  const missing = fields.some((field, at) => field.required && values[at]!.trim() === "");
  const blocked = (action: PromptAction) => disabled || missing || action.disabled === true;
  const submit = (action: PromptAction | undefined) => {
    if (!action || blocked(action)) return;
    action.onConfirm(values.map((value) => value.trim()));
    onDismiss();
  };
  const primary = defaultChoice === null ? undefined : actions[defaultChoice];

  return (
    <DialogShell title={<span id={titleId}>{title}</span>} onDismiss={onDismiss}>
      <div className="dialog-message">{message}</div>
      {fields.map((field, at) => (
        <input
          key={at}
          className="dialog-input"
          autoFocus={at === 0}
          aria-labelledby={field.label ? undefined : titleId}
          aria-label={field.label ?? undefined}
          placeholder={field.placeholder}
          value={values[at]}
          disabled={disabled}
          onChange={(e) => {
            const next = [...values];
            next[at] = e.target.value;
            setValues(next);
          }}
          onKeyDown={(e) => {
            // Enter confirms a completed composition, never the key event that is still asking
            // the IME to accept a candidate. keyCode 229 covers older WebViews that omit the
            // standard composing flag.
            if (
              e.key === "Enter" &&
              !e.metaKey &&
              !e.ctrlKey &&
              !e.altKey &&
              !e.shiftKey &&
              !e.repeat &&
              !e.nativeEvent.isComposing &&
              e.nativeEvent.keyCode !== 229
            ) {
              e.preventDefault();
              submit(primary);
            }
          }}
        />
      ))}
      <div className="dialog-actions">
        <button type="button" className="btn" onClick={onDismiss}>
          Cancel
        </button>
        {actions.map((action) => (
          <button
            key={action.label}
            type="button"
            className={action === primary ? "btn btn-primary" : "btn"}
            disabled={blocked(action)}
            title={action.hint ?? undefined}
            onClick={() => submit(action)}
          >
            {action.label}
          </button>
        ))}
      </div>
    </DialogShell>
  );
}
