import { describe, expect, it } from "vitest";
import type { Folder, Session } from "./api";
import { folderPaths, searchRows, visibleRows } from "./rows";

const folder = (id: number, parent_id: number | null, name: string): Folder => ({
  id,
  parent_id,
  name,
  profile_id: null,
  logo: null,
});
const session = (id: number, folder_id: number | null, name: string) =>
  ({ id, folder_id, name }) as Session;

describe("tree rows", () => {
  const folders = [folder(1, null, "b"), folder(2, 1, "inner"), folder(3, null, "a")];
  const sessions = [session(1, null, "root"), session(2, 2, "deep")];

  it("lists folders first, sorted, and hides the content of closed ones", () => {
    const rows = visibleRows(folders, sessions, new Set());
    expect(rows.map((r) => r.key)).toEqual(["f3", "f1", "s1"]);
  });

  it("indents open folders", () => {
    const rows = visibleRows(folders, sessions, new Set([1, 2]));
    expect(rows.map((r) => `${r.key}:${r.depth}`)).toEqual(["f3:0", "f1:0", "f2:1", "s2:2", "s1:0"]);
  });

  it("handles very deep trees", () => {
    const deep = Array.from({ length: 5000 }, (_, i) => folder(i + 1, i || null, `f${i}`));
    expect(visibleRows(deep, [], new Set(deep.map((f) => f.id)))).toHaveLength(5000);
  });

  it("keeps search order and builds folder paths", () => {
    expect(searchRows(sessions, [2, 1, 99]).map((r) => r.key)).toEqual(["s2", "s1"]);
    expect(folderPaths(folders).map((f) => f.path)).toEqual(["a", "b", "b/inner"]);
  });
});
