// WebView-native menus share one keyboard contract: the top-most open layer owns Escape,
// focus moves among direct items with arrows, and closing returns focus to its trigger.

import {
  createContext,
  useContext,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type HTMLAttributes,
  type KeyboardEvent as ReactKeyboardEvent,
  type MouseEvent as ReactMouseEvent,
  type ReactNode,
} from "react";
import { Check, ChevronRight } from "lucide-react";
import {
  COMMAND_SCOPE_PRIORITY,
  DISMISS_COMMAND,
  dispatchCommand,
  useCommandScope,
} from "@/shared/ui/command-scope/CommandScope";

interface MenuContext {
  close: () => void;
  focusFirst: () => void;
}

const MenuCtx = createContext<MenuContext>({ close: () => {}, focusFirst: () => {} });
const MENU_ITEM_SELECTOR = '[role="menuitem"], [role="menuitemcheckbox"]';

function isPlainMenuKey(
  event: {
    metaKey: boolean;
    ctrlKey: boolean;
    altKey: boolean;
    shiftKey: boolean;
    repeat: boolean;
    nativeEvent: KeyboardEvent;
  },
  allowRepeat = false,
): boolean {
  return (
    !event.metaKey &&
    !event.ctrlKey &&
    !event.altKey &&
    !event.shiftKey &&
    (allowRepeat || !event.repeat) &&
    !event.nativeEvent.isComposing &&
    event.nativeEvent.keyCode !== 229
  );
}

function isMenuTab(event: ReactKeyboardEvent<HTMLElement>): boolean {
  return (
    event.key === "Tab" &&
    !event.metaKey &&
    !event.ctrlKey &&
    !event.altKey &&
    !event.repeat &&
    !event.nativeEvent.isComposing &&
    event.nativeEvent.keyCode !== 229
  );
}

function directMenuItems(panel: HTMLElement): HTMLElement[] {
  return Array.from(panel.querySelectorAll<HTMLElement>(MENU_ITEM_SELECTOR)).filter(
    (candidate) =>
      candidate.closest('[role="menu"]') === panel &&
      !candidate.matches(":disabled") &&
      candidate.getAttribute("aria-disabled") !== "true",
  );
}

function focusMenuEdge(panel: HTMLElement | null, edge: "first" | "last"): void {
  if (!panel) return;
  const items = directMenuItems(panel);
  (edge === "first" ? items[0] : items[items.length - 1])?.focus();
}

function handleMenuKeyDown(event: ReactKeyboardEvent<HTMLDivElement>): void {
  const panel = event.currentTarget;
  const target = event.target as HTMLElement;
  // A fixed submenu remains a DOM child of its parent panel. Its own handler must win;
  // otherwise one ArrowDown would move focus once in each open layer.
  if (target.closest('[role="menu"]') !== panel) return;

  const items = directMenuItems(panel);
  const current = items.indexOf(document.activeElement as HTMLElement);
  let next: HTMLElement | undefined;

  switch (event.key) {
    case "ArrowDown":
      if (!isPlainMenuKey(event, true)) return;
      next = items[current < 0 ? 0 : (current + 1) % items.length];
      break;
    case "ArrowUp":
      if (!isPlainMenuKey(event, true)) return;
      next = items[current < 0 ? items.length - 1 : (current - 1 + items.length) % items.length];
      break;
    case "Home":
      if (!isPlainMenuKey(event, true)) return;
      next = items[0];
      break;
    case "End":
      if (!isPlainMenuKey(event, true)) return;
      next = items[items.length - 1];
      break;
    case "Enter":
    case " ": {
      if (!isPlainMenuKey(event)) return;
      const item = target.closest<HTMLElement>(MENU_ITEM_SELECTOR);
      if (!item || item.matches(":disabled") || item.getAttribute("aria-disabled") === "true") {
        return;
      }
      event.preventDefault();
      event.stopPropagation();
      item.click();
      return;
    }
    default:
      return;
  }

  if (!next) return;
  event.preventDefault();
  event.stopPropagation();
  next.focus();
}

/** Register one open overlay and keep its standalone Escape behavior. */
function useMenuDismiss(active: boolean, onDismiss: () => void): void {
  const scope = useCommandScope([{ id: DISMISS_COMMAND, run: onDismiss }], {
    active,
    blocksUnhandled: true,
    priority: COMMAND_SCOPE_PRIORITY.overlay,
  });

  useEffect(() => {
    if (!active) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (
        event.key !== "Escape" ||
        event.metaKey ||
        event.ctrlKey ||
        event.altKey ||
        event.shiftKey ||
        event.repeat ||
        event.isComposing ||
        event.keyCode === 229 ||
        !scope.isTop()
      ) {
        return;
      }
      event.preventDefault();
      event.stopImmediatePropagation();
      dispatchCommand(DISMISS_COMMAND);
    };
    document.addEventListener("keydown", onKeyDown, true);
    return () => document.removeEventListener("keydown", onKeyDown, true);
  }, [active, scope]);
}

export function MenuItem({
  children,
  onClick,
  disabled,
  checked,
  title,
  danger,
  keepOpen,
}: {
  children: ReactNode;
  onClick?: (event: ReactMouseEvent<HTMLButtonElement>) => void;
  disabled?: boolean;
  checked?: boolean;
  title?: string;
  danger?: boolean;
  /** Leave the menu up after this one is chosen. */
  keepOpen?: boolean;
}) {
  const { close } = useContext(MenuCtx);
  const checkable = checked !== undefined;
  return (
    <button
      type="button"
      role={checkable ? "menuitemcheckbox" : "menuitem"}
      aria-checked={checkable ? checked : undefined}
      aria-disabled={disabled || undefined}
      tabIndex={-1}
      className={`menu-item${danger ? " menu-item-danger" : ""}`}
      disabled={disabled}
      title={title}
      onClick={(event) => {
        if (!keepOpen) close();
        onClick?.(event);
      }}
    >
      <span className="menu-check">{checked ? <Check size={12} /> : null}</span>
      <span className="menu-label">{children}</span>
    </button>
  );
}

/**
 * For items that arrive after the menu opened: the opening focused an empty panel, so the first
 * item takes the focus once, when they are there.
 */
export function useFocusFirstItemOnArrival(arrived: boolean): void {
  const { focusFirst } = useContext(MenuCtx);
  const done = useRef(false);
  useLayoutEffect(() => {
    if (!arrived || done.current) return;
    done.current = true;
    focusFirst();
  });
}

export function MenuDivider() {
  return <div className="menu-divider" role="separator" />;
}

export function MenuSection({ title, children }: { title: string; children: ReactNode }) {
  return (
    <>
      <div className="menu-section" role="presentation">
        {title}
      </div>
      {children}
    </>
  );
}

/** A hoverable submenu that also follows the ARIA menu keyboard model. */
export function SubMenu({ label, children }: { label: string; children: ReactNode }) {
  const [open, setOpen] = useState(false);
  const [pos, setPos] = useState<{ top: number; left: number } | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const container = useRef<HTMLDivElement>(null);
  const item = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const pendingFocus = useRef(false);
  const panelId = useId();

  const clearTimer = () => {
    if (timer.current !== null) {
      clearTimeout(timer.current);
      timer.current = null;
    }
  };

  const openForKeyboard = () => {
    clearTimer();
    pendingFocus.current = true;
    if (open) focusMenuEdge(panel.current, "first");
    else setOpen(true);
  };

  const closeAndRestore = () => {
    clearTimer();
    setOpen(false);
    item.current?.focus();
  };

  const schedule = (next: boolean) => {
    clearTimer();
    timer.current = setTimeout(() => {
      timer.current = null;
      if (next) {
        setOpen(true);
      } else if (!container.current?.contains(document.activeElement)) {
        setOpen(false);
      }
    }, next ? 60 : 160);
  };

  useEffect(() => () => clearTimer(), []);
  useMenuDismiss(open, closeAndRestore);

  useLayoutEffect(() => {
    if (!open || !item.current) return;
    const rect = item.current.getBoundingClientRect();
    const width = panel.current?.offsetWidth ?? 180;
    const height = panel.current?.offsetHeight ?? 200;
    const right = rect.right + 2;
    const left = right + width > window.innerWidth - 4 ? rect.left - width - 2 : right;
    setPos({
      top: Math.min(Math.max(4, rect.top - 4), Math.max(4, window.innerHeight - height - 4)),
      left: Math.max(4, left),
    });
    if (pendingFocus.current) {
      pendingFocus.current = false;
      focusMenuEdge(panel.current, "first");
    }
  }, [open]);

  return (
    <div
      ref={container}
      className="submenu"
      role="none"
      onMouseEnter={() => schedule(true)}
      onMouseLeave={() => schedule(false)}
      onBlurCapture={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setOpen(false);
      }}
    >
      <button
        ref={item}
        type="button"
        role="menuitem"
        tabIndex={-1}
        className="menu-item"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={open ? panelId : undefined}
        onClick={openForKeyboard}
        onKeyDown={(event) => {
          const navigation =
            event.key === "ArrowRight" && isPlainMenuKey(event, true);
          const activation =
            (event.key === "Enter" || event.key === " ") && isPlainMenuKey(event);
          if (navigation || activation) {
            event.preventDefault();
            event.stopPropagation();
            openForKeyboard();
          } else if (event.key === "ArrowLeft" && open && isPlainMenuKey(event, true)) {
            event.preventDefault();
            event.stopPropagation();
            closeAndRestore();
          }
        }}
      >
        <span className="menu-check" />
        <span className="menu-label">{label}</span>
        <ChevronRight size={12} className="menu-arrow" />
      </button>
      {open ? (
        <div
          ref={panel}
          id={panelId}
          role="menu"
          aria-label={label}
          className="menu-panel submenu-panel"
          style={{ top: pos?.top ?? -9999, left: pos?.left ?? -9999 }}
          onKeyDown={(event) => {
            if (
              event.currentTarget === (event.target as HTMLElement).closest('[role="menu"]') &&
              event.key === "ArrowLeft" &&
              isPlainMenuKey(event, true)
            ) {
              event.preventDefault();
              event.stopPropagation();
              closeAndRestore();
              return;
            }
            handleMenuKeyDown(event);
          }}
        >
          {children}
        </div>
      ) : null}
    </div>
  );
}

/** A dropdown menu whose trigger and items form one focus-return boundary. */
export function Menu({
  trigger,
  children,
  disabled,
  title,
  align = "start",
  className,
}: {
  trigger: ReactNode;
  children: ReactNode;
  disabled?: boolean;
  title?: string;
  align?: "start" | "end";
  className?: string;
}) {
  const [open, setOpen] = useState(false);
  const [pos, setPos] = useState<{ top: number; left: number } | null>(null);
  const anchor = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const pendingFocus = useRef<"first" | "last">("first");
  const triggerId = useId();
  const panelId = useId();

  const openMenu = (edge: "first" | "last" = "first") => {
    pendingFocus.current = edge;
    if (open) focusMenuEdge(panel.current, edge);
    else setOpen(true);
  };

  const closeAndRestore = () => {
    setOpen(false);
    anchor.current?.focus();
  };

  useMenuDismiss(open, closeAndRestore);

  useLayoutEffect(() => {
    if (!open || !anchor.current) return;
    const rect = anchor.current.getBoundingClientRect();
    const width = panel.current?.offsetWidth ?? 200;
    const height = panel.current?.offsetHeight ?? 200;
    const left = align === "end" ? rect.right - width : rect.left;
    setPos({
      top: Math.min(rect.bottom + 4, Math.max(4, window.innerHeight - height - 4)),
      left: Math.max(4, Math.min(left, window.innerWidth - width - 4)),
    });
    focusMenuEdge(panel.current, pendingFocus.current);
  }, [open, align]);

  useEffect(() => {
    if (!open) return;
    const onDown = (event: MouseEvent) => {
      const target = event.target as Node;
      if (!panel.current?.contains(target) && !anchor.current?.contains(target)) setOpen(false);
    };
    document.addEventListener("mousedown", onDown);
    return () => document.removeEventListener("mousedown", onDown);
  }, [open]);

  return (
    <>
      <button
        ref={anchor}
        id={triggerId}
        type="button"
        className={className}
        title={title}
        disabled={disabled}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={open ? panelId : undefined}
        onClick={(event) => {
          event.stopPropagation();
          if (open) setOpen(false);
          else openMenu("first");
        }}
        onKeyDown={(event) => {
          const edge = event.key === "ArrowUp" ? "last" : "first";
          const navigation =
            (event.key === "ArrowDown" || event.key === "ArrowUp") &&
            isPlainMenuKey(event, true);
          const activation =
            (event.key === "Enter" || event.key === " ") && isPlainMenuKey(event);
          if (!navigation && !activation) return;
          event.preventDefault();
          event.stopPropagation();
          openMenu(edge);
        }}
      >
        {trigger}
      </button>
      {open ? (
        <MenuCtx.Provider
          value={{
            close: closeAndRestore,
            focusFirst: () => focusMenuEdge(panel.current, "first"),
          }}
        >
          <div
            ref={panel}
            id={panelId}
            role="menu"
            aria-labelledby={triggerId}
            className="menu-panel"
            style={{ top: pos?.top ?? -9999, left: pos?.left ?? -9999 }}
            onClick={(event) => event.stopPropagation()}
            onKeyDown={(event) => {
              // Do not trap Tab in a popup menu. Closing synchronously lets the browser carry
              // the same key to the next (or previous) control in document tab order.
              if (isMenuTab(event)) {
                setOpen(false);
                return;
              }
              handleMenuKeyDown(event);
            }}
          >
            {children}
          </div>
        </MenuCtx.Provider>
      ) : null}
    </>
  );
}

/** A pointer and keyboard context menu around an arbitrary target. */
export function ContextMenu({
  children,
  menu,
  className,
  openOnClick = false,
  targetProps,
}: {
  children: ReactNode;
  menu: ReactNode;
  className?: string;
  openOnClick?: boolean;
  /** Keyboard/focus attributes owned by the wrapped row. No tab stop is added by default. */
  targetProps?: HTMLAttributes<HTMLDivElement>;
}) {
  const [at, setAt] = useState<{ x: number; y: number } | null>(null);
  const [pos, setPos] = useState<{ top: number; left: number } | null>(null);
  const target = useRef<HTMLDivElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const returnFocus = useRef<HTMLElement | null>(null);
  const panelId = useId();

  const closeAndRestore = () => {
    setAt(null);
    returnFocus.current?.focus();
  };

  const openAt = (x: number, y: number, returnTo: HTMLElement | null) => {
    returnFocus.current = returnTo;
    setAt({ x, y });
  };

  useMenuDismiss(at !== null, closeAndRestore);

  useLayoutEffect(() => {
    if (!at) return;
    const width = panel.current?.offsetWidth ?? 200;
    const height = panel.current?.offsetHeight ?? 200;
    setPos({
      top: Math.min(at.y, Math.max(4, window.innerHeight - height - 4)),
      left: Math.min(at.x, Math.max(4, window.innerWidth - width - 4)),
    });
    focusMenuEdge(panel.current, "first");
  }, [at]);

  useEffect(() => {
    if (!at) return;
    const closeWithoutRestore = () => setAt(null);
    document.addEventListener("mousedown", closeWithoutRestore);
    return () => document.removeEventListener("mousedown", closeWithoutRestore);
  }, [at]);

  const {
    className: targetClassName,
    onClick: targetOnClick,
    onContextMenu: targetOnContextMenu,
    onKeyDown: targetOnKeyDown,
    ...restTargetProps
  } = targetProps ?? {};
  const mergedClassName = [className, targetClassName].filter(Boolean).join(" ") || undefined;

  return (
    <div
      {...restTargetProps}
      ref={target}
      className={mergedClassName}
      aria-haspopup={restTargetProps["aria-haspopup"] ?? "menu"}
      aria-expanded={at ? true : restTargetProps["aria-expanded"]}
      aria-controls={at ? panelId : restTargetProps["aria-controls"]}
      onClick={(event) => {
        targetOnClick?.(event);
        if (!openOnClick || event.defaultPrevented) return;
        event.preventDefault();
        event.stopPropagation();
        const active = document.activeElement;
        openAt(
          event.clientX,
          event.clientY,
          active instanceof HTMLElement ? active : event.currentTarget,
        );
      }}
      onContextMenu={(event) => {
        targetOnContextMenu?.(event);
        if (event.defaultPrevented) return;
        event.preventDefault();
        event.stopPropagation();
        const active = document.activeElement;
        openAt(
          event.clientX,
          event.clientY,
          active instanceof HTMLElement ? active : event.currentTarget,
        );
      }}
      onKeyDown={(event) => {
        targetOnKeyDown?.(event);
        if (event.defaultPrevented) return;
        // Key events from the rendered menu bubble through its target wrapper. They already
        // belong to that menu and must not reopen it as though the row itself were focused.
        if ((event.target as HTMLElement).closest('[role="menu"]')) return;
        const keyboardClick =
          openOnClick &&
          event.target === event.currentTarget &&
          (event.key === "Enter" || event.key === " ") &&
          isPlainMenuKey(event);
        if (keyboardClick) {
          event.preventDefault();
          event.stopPropagation();
          const rect = event.currentTarget.getBoundingClientRect();
          openAt(rect.left + 12, rect.top + 12, event.currentTarget);
          return;
        }
        const contextMenuKey =
          event.key === "ContextMenu" &&
          !event.metaKey &&
          !event.ctrlKey &&
          !event.altKey &&
          !event.shiftKey &&
          !event.repeat &&
          !event.nativeEvent.isComposing &&
          event.nativeEvent.keyCode !== 229;
        const shiftF10 =
          event.key === "F10" &&
          event.shiftKey &&
          !event.metaKey &&
          !event.ctrlKey &&
          !event.altKey &&
          !event.repeat &&
          !event.nativeEvent.isComposing &&
          event.nativeEvent.keyCode !== 229;
        if (!contextMenuKey && !shiftF10) return;
        event.preventDefault();
        event.stopPropagation();
        const rect = event.currentTarget.getBoundingClientRect();
        const active = document.activeElement;
        openAt(
          rect.left + 12,
          rect.top + 12,
          active instanceof HTMLElement && event.currentTarget.contains(active)
            ? active
            : event.currentTarget,
        );
      }}
    >
      {children}
      {at ? (
        <MenuCtx.Provider
          value={{
            close: closeAndRestore,
            focusFirst: () => focusMenuEdge(panel.current, "first"),
          }}
        >
          <div
            ref={panel}
            id={panelId}
            role="menu"
            aria-label="Context menu"
            className="menu-panel"
            style={{ top: pos?.top ?? -9999, left: pos?.left ?? -9999 }}
            onMouseDown={(event) => event.stopPropagation()}
            onClick={(event) => event.stopPropagation()}
            onKeyDown={(event) => {
              if (isMenuTab(event)) {
                setAt(null);
                return;
              }
              handleMenuKeyDown(event);
            }}
          >
            {menu}
          </div>
        </MenuCtx.Provider>
      ) : null}
    </div>
  );
}
