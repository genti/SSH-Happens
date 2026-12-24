import type { Session } from "./api";

/**
 * Whether the end of a terminal is the user leaving: the pane then closes by itself.
 * `code` is the exit status, `null` when the connection was lost instead.
 */
export function loggedOut(protocol: Session["protocol"], code: number | null, typed: boolean): boolean {
  if (code === null) return false;
  // The client's own errors (refused, unreachable) are its exit status.
  if (protocol === "rdp") return code === 0;
  return typed;
}
