import {
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import {
  COMMAND_SCOPE_PRIORITY,
  DISMISS_COMMAND,
  dispatchCommand,
  useCommandScope,
} from "@/shared/ui/command-scope/CommandScope";

const OPEN_DELAY_MS = 220;
const CLOSE_DELAY_MS = 170;
const VIEWPORT_MARGIN = 6;
const PANEL_GAP = 6;
const CARD_OPEN_EVENT = "gitdash:hover-card-open";

type Point = { top: number; left: number };

/**
 * Place a measured fixed panel beside its trigger, flipping above when the lower edge has
 * no room and clamping both axes back inside the viewport.
 */
export function hoverCardPosition(
  anchor: Pick<DOMRect, "top" | "bottom" | "left">,
  panel: { width: number; height: number },
  viewport: { width: number; height: number },
): Point {
  const below = anchor.bottom + PANEL_GAP;
  const above = anchor.top - panel.height - PANEL_GAP;
  const roomBelow = viewport.height - VIEWPORT_MARGIN - anchor.bottom;
  const roomAbove = anchor.top - VIEWPORT_MARGIN;
  const preferredTop =
    below + panel.height <= viewport.height - VIEWPORT_MARGIN
      ? below
      : above >= VIEWPORT_MARGIN
        ? above
        : roomBelow >= roomAbove
          ? below
          : above;
  const maxTop = Math.max(VIEWPORT_MARGIN, viewport.height - panel.height - VIEWPORT_MARGIN);
  const maxLeft = Math.max(VIEWPORT_MARGIN, viewport.width - panel.width - VIEWPORT_MARGIN);

  return {
    top: Math.min(Math.max(VIEWPORT_MARGIN, preferredTop), maxTop),
    left: Math.min(Math.max(VIEWPORT_MARGIN, anchor.left), maxLeft),
  };
}

/**
 * A compact, pointer-safe disclosure whose trigger and scrollable panel are keyboard reachable.
 *
 * `children` is the button's visible content; `content` is mounted only while the card is
 * open. Hover waits long enough to avoid firing while a pointer crosses a dense list, while
 * focus and click open immediately for keyboard and touch use.
 */
export function HoverCard({
  children,
  content,
  label,
  className,
  panelClassName,
  disabled,
}: {
  children: ReactNode;
  content: ReactNode;
  label: string;
  className?: string;
  panelClassName?: string;
  disabled?: boolean;
}) {
  const [open, setOpen] = useState(false);
  const [position, setPosition] = useState<Point | null>(null);
  const openRef = useRef(false);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const anchor = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const pointerInPanel = useRef(false);
  const panelId = useId();

  const clearTimer = () => {
    if (timer.current !== null) {
      clearTimeout(timer.current);
      timer.current = null;
    }
  };

  const setVisible = (next: boolean) => {
    if (openRef.current === next) return;
    openRef.current = next;
    setOpen(next);
    if (next) {
      window.dispatchEvent(new CustomEvent<string>(CARD_OPEN_EVENT, { detail: panelId }));
    } else {
      pointerInPanel.current = false;
      setPosition(null);
    }
  };

  const openNow = () => {
    clearTimer();
    setVisible(true);
  };

  const closeNow = () => {
    clearTimer();
    setVisible(false);
  };

  const closeAndRestore = () => {
    anchor.current?.focus();
    closeNow();
  };

  // While open, this disclosure is the active overlay: Escape and other application commands
  // cannot continue on to the detail sheet underneath.
  const commandScope = useCommandScope(
    [{ id: DISMISS_COMMAND, run: closeAndRestore }],
    {
      active: open,
      blocksUnhandled: true,
      priority: COMMAND_SCOPE_PRIORITY.overlay,
    },
  );

  const toggleNow = () => {
    if (openRef.current) closeNow();
    else openNow();
  };

  const scheduleOpen = () => {
    clearTimer();
    if (openRef.current || disabled) return;
    timer.current = setTimeout(() => {
      timer.current = null;
      setVisible(true);
    }, OPEN_DELAY_MS);
  };

  const scheduleClose = () => {
    clearTimer();
    // Focus anywhere in the disclosure owns it until focus leaves, Escape is pressed, or the
    // surrounding surface scrolls. Pointer departure alone must not hide keyboard context.
    if (
      anchor.current === document.activeElement ||
      panel.current?.contains(document.activeElement) ||
      pointerInPanel.current
    ) {
      return;
    }
    timer.current = setTimeout(() => {
      timer.current = null;
      setVisible(false);
    }, CLOSE_DELAY_MS);
  };

  useEffect(
    () => () => {
      clearTimer();
    },
    [],
  );

  useEffect(() => {
    const closeForAnotherCard = (event: Event) => {
      if ((event as CustomEvent<string>).detail !== panelId) closeNow();
    };
    window.addEventListener(CARD_OPEN_EVENT, closeForAnotherCard);
    return () => window.removeEventListener(CARD_OPEN_EVENT, closeForAnotherCard);
  }, [panelId]);

  useEffect(() => {
    if (!disabled) return;
    clearTimer();
    setVisible(false);
  }, [disabled]);

  const positionPanel = useCallback(() => {
    if (!anchor.current || !panel.current) return;
    const rect = anchor.current.getBoundingClientRect();
    const next = hoverCardPosition(
      rect,
      { width: panel.current.offsetWidth, height: panel.current.offsetHeight },
      { width: window.innerWidth, height: window.innerHeight },
    );
    setPosition((current) =>
      current?.top === next.top && current.left === next.left ? current : next,
    );
  }, []);

  useLayoutEffect(() => {
    if (!open) return;
    positionPanel();
  }, [open, content, positionPanel]);

  useEffect(() => {
    if (!open) return;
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
        !commandScope.isTop()
      ) {
        return;
      }
      event.preventDefault();
      event.stopImmediatePropagation();
      dispatchCommand(DISMISS_COMMAND);
    };
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target as Node;
      if (!anchor.current?.contains(target) && !panel.current?.contains(target)) closeNow();
    };
    const onScroll = (event: Event) => {
      // A long card may scroll itself; only movement of the surface it is anchored to makes
      // its measured fixed position stale.
      if (panel.current?.contains(event.target as Node)) return;
      closeNow();
    };
    document.addEventListener("keydown", onKeyDown, true);
    document.addEventListener("pointerdown", onPointerDown);
    window.addEventListener("scroll", onScroll, true);
    window.addEventListener("resize", positionPanel);
    return () => {
      document.removeEventListener("keydown", onKeyDown, true);
      document.removeEventListener("pointerdown", onPointerDown);
      window.removeEventListener("scroll", onScroll, true);
      window.removeEventListener("resize", positionPanel);
    };
  }, [open, positionPanel, commandScope]);

  return (
    <>
      <button
        ref={anchor}
        type="button"
        className={`hover-card-trigger${className ? ` ${className}` : ""}`}
        aria-label={label}
        aria-controls={open ? panelId : undefined}
        aria-expanded={open}
        disabled={disabled}
        onMouseEnter={scheduleOpen}
        onMouseLeave={scheduleClose}
        onFocus={(event) => {
          if (event.currentTarget.matches(":focus-visible")) openNow();
        }}
        onBlur={(event) => {
          if (!panel.current?.contains(event.relatedTarget as Node | null)) scheduleClose();
        }}
        onClick={toggleNow}
      >
        {children}
      </button>
      {open ? (
        <div
          ref={panel}
          id={panelId}
          role="dialog"
          aria-label={label}
          tabIndex={0}
          className={`hover-card-panel${panelClassName ? ` ${panelClassName}` : ""}`}
          data-positioned={position !== null}
          style={{ top: position?.top ?? -9999, left: position?.left ?? -9999 }}
          onMouseEnter={() => {
            pointerInPanel.current = true;
            clearTimer();
          }}
          onMouseLeave={() => {
            pointerInPanel.current = false;
            scheduleClose();
          }}
          onBlur={(event) => {
            if (!anchor.current?.contains(event.relatedTarget as Node | null)) scheduleClose();
          }}
        >
          {content}
        </div>
      ) : null}
    </>
  );
}
