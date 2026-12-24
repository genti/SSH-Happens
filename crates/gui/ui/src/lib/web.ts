/** Web pages are laid over their pane by the backend: here, where and when. */

export interface Rect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface Certificate {
  key: number;
  host: string;
  port: number;
  fingerprint: string;
  /** Another certificate was accepted before. */
  stored: string | null;
}

/** `null` hides the page: it is drawn above everything, menus and dialogs included. */
export function placement({ x, y, width, height }: Rect, shown: boolean): Rect | null {
  return shown && width >= 1 && height >= 1 ? { x, y, width, height } : null;
}

export function certificateQuestion(c: Certificate): string {
  const server = `${c.host}:${c.port}`;
  return c.stored
    ? `The certificate of ${server} has CHANGED. Possible man-in-the-middle attack: the page is blocked.\n\nSaved: ${c.stored}\nPresented: ${c.fingerprint}\n\nIf the change is legitimate, right-click the session › Credentials › Forget server identity.`
    : `The certificate of ${server} cannot be verified (self-signed, expired or of another name).\n\nSHA-256: ${c.fingerprint}\n\nCompare the fingerprint before accepting.`;
}
