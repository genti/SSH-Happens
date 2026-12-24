// Where the panes of a tab go. Everything is a fraction of the tab area.

export type LayoutKind = "grid" | "columns" | "rows" | "main";

export const layouts: { kind: LayoutKind; label: string; icon: LayoutKind }[] = [
  { kind: "grid", label: "Grid", icon: "grid" },
  { kind: "columns", label: "Columns", icon: "columns" },
  { kind: "rows", label: "Rows", icon: "rows" },
  { kind: "main", label: "Main and side", icon: "main" },
];

export interface Sizes {
  outer: number[];
  inner: number[][];
}
export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}
export interface Gutter extends Rect {
  /** Direction in which it can be dragged. */
  axis: "x" | "y";
  /** Group whose cells it separates; `null`: it separates two groups. */
  group: number | null;
  index: number;
}

const MIN = 0.08;

/** The area is cut into groups along one axis, each group into cells along the other. */
function shape(kind: LayoutKind, count: number): { stacked: boolean; groups: number[] } {
  const ones = Array<number>(count).fill(1);
  if (kind === "columns") return { stacked: false, groups: ones };
  if (kind === "rows") return { stacked: true, groups: ones };
  if (kind === "main") return { stacked: false, groups: count > 1 ? [1, count - 1] : ones };
  const columns = Math.ceil(Math.sqrt(count));
  const groups: number[] = [];
  for (let left = count; left > 0; left -= columns) groups.push(Math.min(columns, left));
  return { stacked: true, groups };
}

const even = (n: number) => Array<number>(n).fill(1 / n);

/** Stored sizes are used only while they match the number of panes. */
function fit(groups: number[], sizes: Sizes | null): Sizes {
  const matches =
    sizes?.outer.length === groups.length && groups.every((n, i) => sizes.inner[i]?.length === n);
  return matches ? sizes : { outer: even(groups.length), inner: groups.map(even) };
}

const offsets = (parts: number[]) => parts.map((_, i) => parts.slice(0, i).reduce((a, b) => a + b, 0));

export function compute(kind: LayoutKind, count: number, sizes: Sizes | null) {
  const { stacked, groups } = shape(kind, count);
  const used = fit(groups, sizes);
  const rects: Rect[] = [];
  const gutters: Gutter[] = [];
  const outer = offsets(used.outer);
  groups.forEach((cells, g) => {
    const at = outer[g];
    const size = used.outer[g];
    if (g > 0)
      gutters.push(
        stacked
          ? { axis: "y", group: null, index: g - 1, x: 0, y: at, w: 1, h: 0 }
          : { axis: "x", group: null, index: g - 1, x: at, y: 0, w: 0, h: 1 },
      );
    const inner = offsets(used.inner[g]);
    for (let c = 0; c < cells; c++) {
      const from = inner[c];
      const length = used.inner[g][c];
      rects.push(stacked ? { x: from, y: at, w: length, h: size } : { x: at, y: from, w: size, h: length });
      if (c > 0)
        gutters.push(
          stacked
            ? { axis: "x", group: g, index: c - 1, x: from, y: at, w: 0, h: size }
            : { axis: "y", group: g, index: c - 1, x: at, y: from, w: size, h: 0 },
        );
    }
  });
  return { rects, gutters, sizes: used };
}

/** Moves a gutter by `delta`, taking from one neighbour what goes to the other. */
export function resize(sizes: Sizes, gutter: Gutter, delta: number): Sizes {
  const next = { outer: [...sizes.outer], inner: sizes.inner.map((g) => [...g]) };
  const parts = gutter.group === null ? next.outer : next.inner[gutter.group];
  const i = gutter.index;
  const moved = Math.max(MIN - parts[i], Math.min(parts[i + 1] - MIN, delta));
  if (parts[i] + parts[i + 1] < 2 * MIN) return next;
  parts[i] += moved;
  parts[i + 1] -= moved;
  return next;
}

export type Side = "left" | "right" | "top" | "bottom" | "center";

/** Which part of a pane a point falls in, as fractions of its width and height. */
export function sideAt(x: number, y: number): Side {
  const edges: [Side, number][] = [["left", x], ["right", 1 - x], ["top", y], ["bottom", 1 - y]];
  const [side, distance] = edges.reduce((a, b) => (b[1] < a[1] ? b : a));
  return distance < 0.3 ? side : "center";
}

/**
 * What dropping a pane on another one does. Reordering must not undo the layout: on a title
 * bar, or among three or more panes of the same tab, the two only exchange places.
 */
export function dropSide(
  x: number,
  y: number,
  { sameTab, panes, header }: { sameTab: boolean; panes: number; header: boolean },
): Side {
  return header || (sameTab && panes > 2) ? "center" : sideAt(x, y);
}
