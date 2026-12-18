import { describe, expect, it } from "vitest";
import {
  nextRepositoryFocus,
  nextSpatialRepositoryFocus,
  type RepositoryFocusBox,
} from "@/widgets/repository-list/model/repositoryFocus";

describe("repository focus navigation", () => {
  const paths = ["/code/a", "/code/b", "/code/c"];

  it("moves by one without wrapping past the visible list", () => {
    expect(nextRepositoryFocus(paths, "/code/b", "ArrowUp")).toBe("/code/a");
    expect(nextRepositoryFocus(paths, "/code/b", "ArrowDown")).toBe("/code/c");
    expect(nextRepositoryFocus(paths, "/code/a", "ArrowUp")).toBe("/code/a");
    expect(nextRepositoryFocus(paths, "/code/c", "ArrowDown")).toBe("/code/c");
  });

  it("enters at the nearest edge and supports Home and End", () => {
    expect(nextRepositoryFocus(paths, null, "ArrowDown")).toBe("/code/a");
    expect(nextRepositoryFocus(paths, null, "ArrowUp")).toBe("/code/c");
    expect(nextRepositoryFocus(paths, "/code/b", "Home")).toBe("/code/a");
    expect(nextRepositoryFocus(paths, "/code/b", "End")).toBe("/code/c");
  });

  it("returns null for an empty visible scope", () => {
    expect(nextRepositoryFocus([], null, "ArrowDown")).toBeNull();
  });
});

describe("repository card spatial focus navigation", () => {
  const box = (path: string, column: number, row: number): RepositoryFocusBox => ({
    path,
    left: column * 400,
    right: column * 400 + 380,
    top: row * 150,
    bottom: row * 150 + 88,
  });
  const cards = [
    box("/code/a", 0, 0),
    box("/code/b", 1, 0),
    box("/code/c", 2, 0),
    box("/code/d", 0, 1),
    box("/code/e", 1, 1),
    box("/code/f", 2, 1),
  ];

  it("moves horizontally only within the current visual row", () => {
    expect(nextSpatialRepositoryFocus(cards, "/code/b", "ArrowLeft")).toBe("/code/a");
    expect(nextSpatialRepositoryFocus(cards, "/code/b", "ArrowRight")).toBe("/code/c");
    expect(nextSpatialRepositoryFocus(cards, "/code/c", "ArrowRight")).toBe("/code/c");
  });

  it("moves vertically to the closest horizontal position in the adjacent row", () => {
    expect(nextSpatialRepositoryFocus(cards, "/code/b", "ArrowDown")).toBe("/code/e");
    expect(nextSpatialRepositoryFocus(cards, "/code/e", "ArrowUp")).toBe("/code/b");
    expect(nextSpatialRepositoryFocus(cards, "/code/e", "ArrowDown")).toBe("/code/e");
  });

  it("uses actual geometry when a later group restarts with a partial row", () => {
    const grouped = [box("/code/a", 0, 0), box("/code/b", 1, 0), box("/code/c", 0, 2)];
    expect(nextSpatialRepositoryFocus(grouped, "/code/b", "ArrowDown")).toBe("/code/c");
  });

  it("falls back to the first card when the previous path disappeared", () => {
    expect(nextSpatialRepositoryFocus(cards, "/code/missing", "ArrowDown")).toBe("/code/a");
    expect(nextSpatialRepositoryFocus([], "/code/missing", "ArrowDown")).toBeNull();
  });
});
