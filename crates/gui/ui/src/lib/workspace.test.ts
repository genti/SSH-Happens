import { describe, expect, it } from "vitest";
import { ALL, isReply, recipients, type Group } from "./broadcast";
import { compute, dropSide, layouts, resize } from "./layout";

describe("layout", () => {
  it("covers the whole area with any number of panes", () => {
    for (const { kind } of layouts)
      for (let n = 1; n <= 12; n++) {
        const { rects } = compute(kind, n, null);
        expect(rects).toHaveLength(n);
        expect(rects.reduce((sum, r) => sum + r.w * r.h, 0)).toBeCloseTo(1);
      }
  });

  it("makes a grid of four as two by two", () => {
    expect(compute("grid", 4, null).rects[3]).toEqual({ x: 0.5, y: 0.5, w: 0.5, h: 0.5 });
  });

  it("resizes two neighbours and never collapses them", () => {
    const { gutters, sizes } = compute("columns", 2, null);
    expect(resize(sizes, gutters[0], 0.2).outer).toEqual([0.7, 0.3]);
    expect(resize(sizes, gutters[0], 5).outer[1]).toBeCloseTo(0.08);
  });

  it("forgets sizes that no longer match", () => {
    const { gutters, sizes } = compute("columns", 2, null);
    const wide = resize(sizes, gutters[0], 0.2);
    expect(compute("columns", 3, wide).rects[0].w).toBeCloseTo(1 / 3);
    expect(compute("columns", 2, wide).rects[0].w).toBeCloseTo(0.7);
  });
});

describe("dropping a pane", () => {
  const inside = { sameTab: true, panes: 4, header: false };

  it("exchanges the places wherever it lands among three or more of the same tab", () => {
    for (const [x, y] of [[0.5, 0.5], [0.05, 0.5], [0.5, 0.02], [0.9, 0.95]])
      expect(dropSide(x, y, inside)).toBe("center");
  });

  it("exchanges on a title bar, which is what reordering aims at", () => {
    expect(dropSide(0.1, 0.01, { sameTab: true, panes: 2, header: true })).toBe("center");
    expect(dropSide(0.1, 0.01, { sameTab: false, panes: 2, header: true })).toBe("center");
  });

  it("still puts two panes side by side or one above the other", () => {
    expect(dropSide(0.5, 0.9, { sameTab: true, panes: 2, header: false })).toBe("bottom");
    expect(dropSide(0.05, 0.5, { sameTab: false, panes: 4, header: false })).toBe("left");
  });
});

describe("broadcast", () => {
  const groups: Group[] = [{ id: 1, name: "web", color: "#000", members: [1, 3] }];
  const shells = [1, 2, 3];

  it("repeats typing only among members of the live group", () => {
    expect(recipients(groups, 1, shells, 1, "ls\r")).toEqual([1, 3]);
    expect(recipients(groups, 1, shells, 2, "ls\r")).toEqual([2]);
    expect(recipients(groups, ALL, shells, 2, "a")).toEqual(shells);
    expect(recipients(groups, null, shells, 1, "a")).toEqual([1]);
  });

  it("keeps the answers of a terminal to itself", () => {
    for (const reply of ["\x1b[12;40R", "\x1b[?62;22c", "\x1b[0n", "\x1b[I", "\x1b]11;rgb:0/0/0\x07"])
      expect(isReply(reply), JSON.stringify(reply)).toBe(true);
    for (const key of ["a", "\r", "\x03", "\x1b", "\x1b[A", "\x1b[1;5C", "\x1b[3~", "\x1bOR", "\x1b[200~x"])
      expect(isReply(key), JSON.stringify(key)).toBe(false);
  });
});
