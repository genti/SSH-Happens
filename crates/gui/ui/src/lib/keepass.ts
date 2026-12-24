export interface KeePassEntry {
  uuid: string;
  /** Path of groups, separated by "/"; empty for the root. */
  group: string;
  title: string;
  username: string;
  url: string;
}

/** Every group that holds an entry or another group, in order. */
export function groups(entries: KeePassEntry[]): string[] {
  const found = new Set<string>();
  for (const { group } of entries) {
    const parts = group.split("/").filter(Boolean);
    parts.forEach((_, i) => found.add(parts.slice(0, i + 1).join("/")));
  }
  return [...found].sort((a, b) => a.localeCompare(b));
}

/** Entries of a group and of what is inside it; a search looks everywhere. */
export function visible(entries: KeePassEntry[], group: string, search: string) {
  const words = search.toLowerCase().split(/\s+/).filter(Boolean);
  const chosen = words.length
    ? entries.filter((e) => {
        const text = `${e.group} ${e.title} ${e.username} ${e.url}`.toLowerCase();
        return words.every((w) => text.includes(w));
      })
    : entries.filter((e) => !group || e.group === group || e.group.startsWith(`${group}/`));
  return chosen.sort((a, b) => a.title.localeCompare(b.title));
}
