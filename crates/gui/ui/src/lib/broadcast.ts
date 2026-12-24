// Rules for sending the same input to several shells.

export interface Group {
  id: number;
  name: string;
  color: string;
  /** Made by picking shells one by one. */
  selection?: boolean;
  /** Pane keys. */
  members: number[];
}

/** Stands for every open shell. */
export const ALL = 0;

export const colors = ["#f59e0b", "#10b981", "#ec4899", "#a78bfa", "#06b6d4", "#ef4444"];

export function members(groups: Group[], id: number, shells: number[]): number[] {
  if (id === ALL) return shells;
  const group = groups.find((g) => g.id === id);
  return group ? shells.filter((key) => group.members.includes(key)) : [];
}

/**
 * Whether the terminal produced `data` by itself, answering a question of the remote program.
 * Such answers belong to that shell only: repeated elsewhere they would be typed as text.
 */
export function isReply(data: string): boolean {
  // Cursor position, device attributes and status; focus and mouse reports; DCS and OSC.
  // eslint-disable-next-line no-control-regex
  return /^\x1b(\[[?>]?[\d;]*[Rcny$]|\[[IO]$|\[<|\[M|[P\]])/.test(data);
}

/** Panes that receive what is typed in `source`. */
export function recipients(
  groups: Group[],
  live: number | null,
  shells: number[],
  source: number,
  data: string,
): number[] {
  if (live === null || isReply(data)) return [source];
  const list = members(groups, live, shells);
  return list.includes(source) ? list : [source];
}
