// Flattens folders and sessions into the visible rows of the tree.
import type { Folder, Id, Session } from "./api";

export type Row =
  | { kind: "folder"; key: string; depth: number; folder: Folder; open: boolean }
  | { kind: "session"; key: string; depth: number; session: Session };

const byName = (a: { name: string }, b: { name: string }) =>
  a.name.localeCompare(b.name, undefined, { sensitivity: "base" });

function group<T>(items: T[], parent: (item: T) => Id | null): Map<Id | null, T[]> {
  const map = new Map<Id | null, T[]>();
  for (const item of items) {
    const key = parent(item);
    const list = map.get(key);
    if (list) list.push(item);
    else map.set(key, [item]);
  }
  return map;
}

const sessionRow = (session: Session, depth: number): Row => ({
  kind: "session",
  key: `s${session.id}`,
  depth,
  session,
});

export function visibleRows(folders: Folder[], sessions: Session[], open: Set<Id>): Row[] {
  const childFolders = group([...folders].sort(byName), (f) => f.parent_id);
  const childSessions = group([...sessions].sort(byName), (s) => s.folder_id);
  const rows: Row[] = [];
  // An explicit stack: folder depth has no limit.
  type Item = { folder: Folder; depth: number } | { sessionsOf: Id | null; depth: number };
  const stack: Item[] = [{ sessionsOf: null, depth: 0 }];
  const push = (parent: Id | null, depth: number) => {
    const list = childFolders.get(parent) ?? [];
    for (let i = list.length - 1; i >= 0; i--) stack.push({ folder: list[i], depth });
  };
  push(null, 0);
  while (stack.length) {
    const item = stack.pop()!;
    if ("sessionsOf" in item) {
      for (const s of childSessions.get(item.sessionsOf) ?? []) rows.push(sessionRow(s, item.depth));
      continue;
    }
    const { folder, depth } = item;
    const isOpen = open.has(folder.id);
    rows.push({ kind: "folder", key: `f${folder.id}`, depth, folder, open: isOpen });
    if (isOpen) {
      stack.push({ sessionsOf: folder.id, depth: depth + 1 });
      push(folder.id, depth + 1);
    }
  }
  return rows;
}

export function searchRows(sessions: Session[], ids: Id[]): Row[] {
  const byId = new Map(sessions.map((s) => [s.id, s]));
  return ids.flatMap((id) => {
    const s = byId.get(id);
    return s ? [sessionRow(s, 0)] : [];
  });
}

export function folderPaths(folders: Folder[]): { id: Id; path: string }[] {
  const byId = new Map(folders.map((f) => [f.id, f]));
  return folders
    .map((folder) => {
      const parts: string[] = [];
      let current: Folder | undefined = folder;
      while (current && parts.length <= folders.length) {
        parts.unshift(current.name);
        current = current.parent_id === null ? undefined : byId.get(current.parent_id);
      }
      return { id: folder.id, path: parts.join("/") };
    })
    .sort((a, b) => a.path.localeCompare(b.path));
}
