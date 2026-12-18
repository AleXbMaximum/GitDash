/** Move the repository-list focus cursor without changing batch checkbox selection. */
export function nextRepositoryFocus(
  paths: readonly string[],
  current: string | null,
  key: "ArrowUp" | "ArrowDown" | "Home" | "End",
): string | null {
  if (paths.length === 0) return null;
  if (key === "Home") return paths[0]!;
  if (key === "End") return paths[paths.length - 1]!;

  const currentIndex = current === null ? -1 : paths.indexOf(current);
  if (key === "ArrowDown") {
    if (currentIndex < 0) return paths[0]!;
    return paths[Math.min(paths.length - 1, currentIndex + 1)]!;
  }
  if (currentIndex < 0) return paths[paths.length - 1]!;
  return paths[Math.max(0, currentIndex - 1)]!;
}

export interface RepositoryFocusBox {
  path: string;
  left: number;
  top: number;
  right: number;
  bottom: number;
}

type SpatialRepositoryFocusKey = "ArrowLeft" | "ArrowRight" | "ArrowUp" | "ArrowDown";

const centerX = (box: RepositoryFocusBox): number => (box.left + box.right) / 2;
const centerY = (box: RepositoryFocusBox): number => (box.top + box.bottom) / 2;

/**
 * Move through the rendered card geometry without assuming how many responsive columns exist.
 * Horizontal movement stays in the current visual row. Vertical movement chooses the nearest
 * rendered row first, then the card in that row whose horizontal centre is closest.
 */
export function nextSpatialRepositoryFocus(
  boxes: readonly RepositoryFocusBox[],
  currentPath: string,
  key: SpatialRepositoryFocusKey,
): string | null {
  const current = boxes.find((box) => box.path === currentPath);
  if (!current) return boxes[0]?.path ?? null;

  if (key === "ArrowLeft" || key === "ArrowRight") {
    const currentX = centerX(current);
    const candidates = boxes.filter((box) => {
      if (box.path === currentPath) return false;
      const overlap = Math.min(current.bottom, box.bottom) - Math.max(current.top, box.top);
      const shorterHeight = Math.min(
        current.bottom - current.top,
        box.bottom - box.top,
      );
      if (overlap <= shorterHeight / 2) return false;
      return key === "ArrowLeft" ? centerX(box) < currentX : centerX(box) > currentX;
    });
    candidates.sort((a, b) => {
      const primary = Math.abs(centerX(a) - currentX) - Math.abs(centerX(b) - currentX);
      if (primary !== 0) return primary;
      return Math.abs(centerY(a) - centerY(current)) - Math.abs(centerY(b) - centerY(current));
    });
    return candidates[0]?.path ?? currentPath;
  }

  const currentY = centerY(current);
  const candidates = boxes.filter((box) => {
    if (box.path === currentPath) return false;
    return key === "ArrowUp" ? centerY(box) < currentY : centerY(box) > currentY;
  });
  candidates.sort((a, b) => {
    const primary = Math.abs(centerY(a) - currentY) - Math.abs(centerY(b) - currentY);
    if (primary !== 0) return primary;
    return Math.abs(centerX(a) - centerX(current)) - Math.abs(centerX(b) - centerX(current));
  });
  return candidates[0]?.path ?? currentPath;
}
