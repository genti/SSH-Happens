import { invoke } from "@tauri-apps/api/core";

export type Id = number;
export type Protocol = "ssh" | "rdp" | "web";
export type AuthMethod = "password" | "keyfile" | "storedkey" | "agent";

export interface Identity {
  username: string;
  domain: string;
  auth: AuthMethod;
  key_path: string | null;
}

export interface Folder {
  id: Id;
  parent_id: Id | null;
  name: string;
  profile_id: Id | null;
  logo: string | null;
}

export interface Quick {
  protocol: Protocol;
  host: string;
  /** Zero means the default port. */
  port: number;
  username: string;
}

export interface Session {
  id: Id;
  folder_id: Id | null;
  name: string;
  protocol: Protocol;
  host: string;
  port: number;
  credentials: "inherit" | "none" | "custom" | "profile";
  profile_id: Id | null;
  identity: Identity;
  has_password: boolean;
  has_link: boolean;
  jump_id: Id | null;
  forwards: string;
  tags: string[];
  notes: string;
  favorite: boolean;
}

export interface Login {
  identity: Identity;
  /** Name of the access profile, when the identity is not the session's own. */
  profile: string | null;
  has_password: boolean;
  in_keepass: boolean;
}

export interface Profile {
  id: Id;
  name: string;
  identity: Identity;
  has_password: boolean;
}

export interface Tree {
  folders: Folder[];
  sessions: Session[];
  profiles: Profile[];
}

export interface IdentityInput {
  username: string;
  domain: string;
  auth: AuthMethod;
  key_path: string;
  password: string;
  clear_password: boolean;
  passphrase: string;
}

export interface SessionInput {
  folder_id: Id | null;
  name: string;
  protocol: Protocol;
  host: string;
  port: number;
  credentials: Session["credentials"];
  profile_id: Id | null;
  identity: IdentityInput;
  jump_id: Id | null;
  forwards: string;
  tags: string[];
  notes: string;
  favorite: boolean;
}

export interface Settings {
  auto_lock_secs: number;
  clipboard_clear_secs: number;
}

export interface ImportResult {
  headers: string[];
  preview: string[][];
  mapping: [string, number | null][];
  rows: number;
  created: number;
  updated: number;
  skipped: number;
  errors: [number, string][];
}

export interface Entry {
  uuid: string;
  group: string;
  title: string;
  username: string;
}

export interface Failure {
  kind: "error" | "locked" | "keepass" | "hostkey" | "cancelled" | "exists" | "review" | "copy-password" | "tampered" | "approve";
  message: string;
  path: string | null;
  keyfile: string | null;
  /** The session to look at, for `review`. */
  session?: Id | null;
}

export interface SyncRoot {
  folder_id: Id;
  host: string;
  port: number;
  path: string;
  profile_id: Id;
  /** Profiles published with the folder. */
  profiles?: Id[];
  has_passphrase?: boolean;
}

export interface SyncReport {
  added: string[];
  updated: string[];
  removed: string[];
  conflicts: string[];
  private_jumps: string[];
}

export interface RemoteEntry {
  name: string;
  dir: boolean;
  size: number;
}

export interface Listing {
  path: string;
  entries: RemoteEntry[];
}

export interface Step {
  name: string;
  done: number;
  size: number;
}

export interface DatabaseInfo {
  path: string;
  source: "default" | "chosen" | "environment";
  error: string | null;
}

export type Keep = "local" | "remote";
export type SyncOutcome = "uptodate" | "sent" | "received" | "conflict";

export type Output =
  | { type: "notice"; text: string }
  | { type: "lost" }
  | { type: "closed"; code: number | null };

export function failure(error: unknown): Failure {
  if (typeof error === "object" && error !== null && "kind" in error) return error as Failure;
  return { kind: "error", message: String(error), path: null, keyfile: null };
}

export const call = <T = void>(command: string, args?: Record<string, unknown>) =>
  invoke<T>(command, args);

export interface PortCheck {
  port: number;
  state: "open" | "closed" | "silent" | "failed";
  message: string;
  millis: number;
}
export interface Checked {
  ports: PortCheck[];
  ping: { ok: boolean; output: string } | null;
}

export interface SavedCommand {
  id: Id;
  name: string;
  command: string;
  confirm: boolean;
}
export interface CommandOutput {
  status: number | null;
  text: string;
  truncated: boolean;
  timed_out: boolean;
}

export interface News {
  id: string;
  added: string;
  product: string;
  title: string;
  summary: string;
}
