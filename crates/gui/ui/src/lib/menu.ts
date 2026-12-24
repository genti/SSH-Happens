// One description of the menus, used by the menu bar, the context menus and the palette.

export type MenuItem =
  | "separator"
  | {
      label: string;
      keys?: string;
      disabled?: boolean;
      /** Shown with a tick: a choice in use or an option switched on. */
      checked?: boolean;
      run?: () => unknown;
      items?: MenuItem[];
    };

export interface Command {
  name: string;
  keys?: string;
  run: () => unknown;
}

/** Every usable entry, named after its place: "File › Importa › CSV…". */
export function flatten(items: MenuItem[], path: string[] = []): Command[] {
  return items.flatMap((item): Command[] => {
    if (item === "separator" || item.disabled) return [];
    const here = [...path, item.label];
    if (item.items) return flatten(item.items, here);
    return item.run ? [{ name: here.join(" › "), keys: item.keys, run: item.run }] : [];
  });
}
