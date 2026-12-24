import { open } from "@tauri-apps/plugin-dialog";
// Operations on sessions, folders, profiles and the vault, with their dialogs.
import { type DatabaseInfo, call, failure, type AuthMethod, type Entry, type Folder, type Id, type IdentityInput,
  type Profile, type Session, type SessionInput, type Settings, type Keep, type SyncOutcome,
  type Login,
} from "./api";
import { outcomeText } from "./labels";
import { folderPaths } from "./rows";
import {
  app,
  ask,
  confirm,
  DESKTOP_INSIDE,
  form,
  message,
  notify,
  openQuick,
  refresh,
  run,
  type Field,
  type Values,
  unlocking,
  prefer,
} from "./store.svelte";

const AUTHS = [
  { value: "password", label: "Password" },
  { value: "keyfile", label: "Key file" },
  { value: "storedkey", label: "Key in the vault" },
  { value: "agent", label: "ssh-agent" },
];

const idOrNull = (value: string | boolean) => (value === "" ? null : Number(value));
const str = (value: string | boolean) => String(value);

const folderOptions = () => [
  { value: "", label: "(root)" },
  ...folderPaths(app.tree.folders).map((f) => ({ value: String(f.id), label: f.path })),
];
const profileOptions = () =>
  app.tree.profiles.map((p) => ({ value: String(p.id), label: p.name }));

function identityFields(visible: (v: Values) => boolean): Field[] {
  // A web page is signed in to by hand: only what can be copied is asked.
  const signs = (v: Values) => visible(v) && v.protocol !== "web";
  const withKey = (v: Values) => signs(v) && (v.auth === "keyfile" || v.auth === "storedkey");
  return [
    { key: "username", label: "User name", type: "text", visible },
    { key: "domain", label: "Domain", type: "text", visible },
    { key: "auth", label: "Authentication", type: "select", options: AUTHS, visible: signs },
    { key: "password", label: "Password (empty: unchanged)", type: "password", visible },
    { key: "clear_password", label: "Remove saved password", type: "checkbox", visible },
    {
      key: "key_path",
      label: "Key file / file to import",
      type: "file",
      visible: withKey,
    },
    {
      key: "passphrase",
      label: "Key passphrase",
      type: "password",
      visible: withKey,
    },
  ];
}

const identityValues = (identity?: Profile["identity"]): Values => ({
  username: identity?.username ?? "",
  domain: identity?.domain ?? "",
  auth: identity?.auth ?? "password",
  password: "",
  clear_password: false,
  key_path: identity?.key_path ?? "",
  passphrase: "",
});

const identityInput = (v: Values): IdentityInput => ({
  username: str(v.username),
  domain: str(v.domain),
  auth: str(v.auth) as AuthMethod,
  key_path: str(v.key_path),
  password: str(v.password),
  clear_password: Boolean(v.clear_password),
  passphrase: str(v.passphrase),
});

export function sessionForm(session: Session | null, folderId: Id | null = null) {
  const custom = (v: Values) => v.credentials === "custom";
  const jumps = app.tree.sessions.filter((s) => s.protocol === "ssh" && s.id !== session?.id);
  form({
    title: session ? "Edit session" : "New session",
    ok: "Save",
    fields: [
      { key: "name", label: "Name", type: "text" },
      {
        key: "protocol",
        label: "Protocol",
        type: "select",
        options: [
          { value: "ssh", label: "SSH" },
          { value: "rdp", label: "RDP" },
          { value: "web", label: "Web page" },
        ],
      },
      { key: "host", label: "Host", type: "text", visible: (v) => v.protocol !== "web" },
      { key: "host", label: "Address (https://…)", type: "text", visible: (v) => v.protocol === "web" },
      { key: "port", label: "Port (empty: default)", type: "number", visible: (v) => v.protocol !== "web" },
      { key: "folder_id", label: "Folder", type: "select", options: folderOptions() },
      {
        key: "credentials",
        label: "Credentials",
        type: "select",
        options: [
          { value: "inherit", label: "From the folder" },
          { value: "profile", label: "A profile" },
          { value: "custom", label: "Its own" },
          { value: "none", label: "None (ask)" },
        ],
      },
      {
        key: "profile_id",
        label: "Profile",
        type: "select",
        options: profileOptions(),
        visible: (v) => v.credentials === "profile",
      },
      ...identityFields(custom),
      {
        key: "jump_id",
        label: "Jump host",
        type: "select",
        visible: (v) => v.protocol !== "web",
        options: [
          { value: "", label: "(none)" },
          ...jumps.map((s) => ({ value: String(s.id), label: s.name })),
        ],
      },
      {
        key: "jump_id",
        label: "Open through (SSH session)",
        type: "select",
        visible: (v) => v.protocol === "web",
        options: [
          { value: "", label: "(this computer)" },
          ...jumps.map((s) => ({ value: String(s.id), label: s.name })),
        ],
      },
      {
        key: "forwards",
        label: "Forward (L: R: D:)",
        type: "text",
        visible: (v) => v.protocol === "ssh",
      },
      { key: "tags", label: "Tags (separated by ;)", type: "text" },
      { key: "notes", label: "Notes", type: "text" },
      { key: "favorite", label: "Favorite", type: "checkbox" },
    ],
    values: {
      ...identityValues(session?.identity),
      name: session?.name ?? "",
      protocol: session?.protocol ?? "ssh",
      host: session?.host ?? "",
      port: session ? String(session.port) : "",
      folder_id: String(session ? (session.folder_id ?? "") : (folderId ?? "")),
      credentials: session?.credentials ?? "inherit",
      profile_id: String(session?.profile_id ?? app.tree.profiles[0]?.id ?? ""),
      jump_id: String(session?.jump_id ?? ""),
      forwards: session?.forwards ?? "",
      tags: session?.tags.join(";") ?? "",
      notes: session?.notes ?? "",
      favorite: session?.favorite ?? false,
    },
    submit: async (v) => {
      const input: SessionInput = {
        folder_id: idOrNull(v.folder_id),
        name: str(v.name),
        protocol: str(v.protocol) as Session["protocol"],
        host: str(v.host),
        // The port of a page is in its address.
        port: v.protocol === "web" ? 0 : Number(v.port || 0),
        credentials: str(v.credentials) as Session["credentials"],
        profile_id: idOrNull(v.profile_id),
        identity: identityInput(v),
        jump_id: idOrNull(v.jump_id),
        forwards: v.protocol === "web" ? "" : str(v.forwards),
        tags: str(v.tags).split(";").map((t) => t.trim()).filter(Boolean),
        notes: str(v.notes),
        favorite: Boolean(v.favorite),
      };
      await call("save_session", { id: session?.id ?? null, input });
      await refresh();
    },
  });
}

/** One change for many sessions; what is left empty stays as each session has it. */
/** A connection to type and forget: nothing is saved but the server identity you accept. */
export function quickForm() {
  form({
    title: "Quick connection",
    message: "The session is not saved. User name and password are asked if needed.",
    ok: "Connect",
    fields: [
      { key: "host", label: "IP or host name", type: "text" },
      {
        key: "kind",
        label: "Protocol",
        type: "select",
        options: [
          { value: "ssh", label: "SSH" },
          ...(DESKTOP_INSIDE
            ? [{ value: "desktop", label: "RDP" }, { value: "rdp", label: "RDP in external window" }]
            : [{ value: "rdp", label: "RDP" }, { value: "desktop", label: "RDP in pane (experimental)" }]),
        ],
      },
      { key: "port", label: "Port (empty: default)", type: "number" },
      { key: "username", label: "User name (optional)", type: "text" },
    ],
    values: { host: "", kind: "ssh", port: "", username: "" },
    submit: (v) => {
      const host = str(v.host).trim();
      if (!host) throw new Error("Enter the server's IP or host name.");
      const protocol = v.kind === "ssh" ? "ssh" : "rdp";
      const target = { protocol, host, port: Number(v.port || 0), username: str(v.username) } as const;
      openQuick(target, v.kind === "desktop");
    },
  });
}

export function bulkForm(ids: Id[], done: () => void) {
  const custom = (v: Values) => v.credentials === "custom";
  const key = (v: Values) => custom(v) && (v.auth === "keyfile" || v.auth === "storedkey");
  const keep = { value: "", label: "(unchanged)" };
  form({
    title: `Edit ${ids.length} sessions`,
    message:
      "Only what you fill in changes. If you take away a session's own credentials, " +
      "the password saved in that session is deleted.",
    ok: "Apply",
    fields: [
      {
        key: "credentials",
        label: "Credentials",
        type: "select",
        options: [
          { value: "", label: "(unchanged)" },
          { value: "inherit", label: "From the folder" },
          { value: "profile", label: "A profile" },
          { value: "custom", label: "Its own" },
          { value: "none", label: "None (ask)" },
        ],
      },
      {
        key: "profile_id",
        label: "Profile",
        type: "select",
        options: profileOptions(),
        visible: (v) => v.credentials === "profile",
      },
      { key: "username", label: "User name (empty: unchanged)", type: "text", visible: custom },
      { key: "domain", label: "Domain (empty: unchanged)", type: "text", visible: custom },
      {
        key: "auth",
        label: "Authentication",
        type: "select",
        options: [keep, ...AUTHS],
        visible: custom,
      },
      { key: "password", label: "Password (empty: unchanged)", type: "password", visible: custom },
      { key: "clear_password", label: "Remove saved passwords", type: "checkbox", visible: custom },
      { key: "key_path", label: "Key file / file to import", type: "file", visible: key },
      { key: "passphrase", label: "Key passphrase", type: "password", visible: key },
      {
        key: "folder",
        label: "Folder",
        type: "select",
        options: [keep, ...folderOptions().map((o) => ({ ...o, value: o.value || "root" }))],
      },
      { key: "port", label: "Port (empty: unchanged)", type: "number" },
      {
        key: "jump",
        label: "Jump host",
        type: "select",
        options: [
          keep,
          { value: "none", label: "(none)" },
          ...app.tree.sessions
            .filter((s) => s.protocol === "ssh")
            .map((s) => ({ value: String(s.id), label: s.name })),
        ],
      },
      { key: "tags", label: "Add tags (separated by ;)", type: "text" },
    ],
    values: {
      credentials: "",
      profile_id: String(app.tree.profiles[0]?.id ?? ""),
      username: "",
      domain: "",
      auth: "",
      password: "",
      clear_password: false,
      key_path: "",
      passphrase: "",
      folder: "",
      port: "",
      jump: "",
      tags: "",
    },
    submit: async (v) => {
      const input = {
        credentials: str(v.credentials),
        profile_id: idOrNull(v.profile_id),
        username: str(v.username),
        domain: str(v.domain),
        auth: str(v.auth) || null,
        key_path: str(v.key_path),
        password: str(v.password),
        clear_password: Boolean(v.clear_password),
        passphrase: str(v.passphrase),
        folder: str(v.folder),
        port: v.port ? Number(v.port) : null,
        jump: str(v.jump),
        tags: str(v.tags).split(";").map((t) => t.trim()).filter(Boolean),
      };
      await call("update_sessions", { ids, input });
      await refresh();
      done();
      notify(`${ids.length} sessions changed`);
    },
  });
}

export function folderForm(folder: Folder | null, parentId: Id | null = null) {
  form({
    title: folder ? "Folder" : "New folder",
    ok: "Save",
    fields: [
      { key: "name", label: "Name", type: "text" },
      {
        key: "profile_id",
        label: "Profile",
        type: "select",
        options: [{ value: "", label: "(inherit)" }, ...profileOptions()],
      },
    ],
    values: { name: folder?.name ?? "", profile_id: String(folder?.profile_id ?? "") },
    submit: async (v) => {
      await call("save_folder", {
        id: folder?.id ?? null,
        parentId: folder ? folder.parent_id : parentId,
        name: str(v.name),
        profileId: idOrNull(v.profile_id),
      });
      await refresh();
    },
  });
}

export async function chooseLogo(folder: Folder) {
  const path = await open({ filters: [{ name: "PNG image", extensions: ["png"] }] });
  if (path === null) return;
  await run(() => call("set_folder_logo", { id: folder.id, path }));
  await refresh();
}

export async function removeLogo(folder: Folder) {
  await run(() => call("set_folder_logo", { id: folder.id, path: null }));
  await refresh();
}

export function profileForm(profile: Profile | null) {
  form({
    title: profile ? "Profile" : "New profile",
    ok: "Save",
    fields: [{ key: "name", label: "Name", type: "text" }, ...identityFields(() => true)],
    values: { ...identityValues(profile?.identity), name: profile?.name ?? "" },
    submit: async (v) => {
      await call("save_profile", {
        id: profile?.id ?? null,
        name: str(v.name),
        identity: identityInput(v),
      });
      await refresh();
    },
  });
}

export function moveForm(move: (folderId: Id | null) => Promise<unknown>) {
  form({
    title: "Move to",
    fields: [{ key: "folder", label: "Folder", type: "select", options: folderOptions() }],
    values: { folder: "" },
    submit: async (v) => {
      await move(idOrNull(v.folder));
      await refresh();
    },
  });
}

export async function remove(title: string, command: string, id: Id) {
  if (await confirm("Delete?", title, "Delete")) await run(() => call(command, { id }));
}

export async function toggleFavorite(s: Session) {
  // Empty secrets and, for a stored key, no file to import: nothing in the vault changes.
  const identity = identityInput(identityValues(s.identity));
  if (identity.auth === "storedkey") identity.key_path = "";
  const input: SessionInput = { ...s, identity, favorite: !s.favorite };
  await run(() => call("save_session", { id: s.id, input }));
}

export async function copyPassword(s: Session) {
  try {
    const delay = await call<number>("copy_password", { sessionId: s.id });
    notify(delay ? `Password copied: clipboard cleared in ${delay} s` : "Password copied");
  } catch (error) {
    const f = failure(error);
    if (f.kind === "locked" && (await unlock())) await copyPassword(s);
    else if (f.kind !== "locked") message("Error", f.message);
  }
}

export async function copyUserName(s: Session) {
  try {
    const login = await call<Login | null>("login", { sessionId: s.id });
    const name = login?.identity.username;
    if (name) await copyValue("User name", name);
    else notify("No user name saved");
  } catch (error) {
    message("Error", failure(error).message);
  }
}

/** For what is not secret but goes on the same clipboard as passwords. */
export async function copyValue(what: string, text: string) {
  try {
    const delay = await call<number>("copy_text", { text });
    notify(delay ? `${what} copied: clipboard cleared in ${delay} s` : `${what} copied`);
  } catch (error) {
    message("Error", failure(error).message);
  }
}

export async function forgetHost(s: Session) {
  const address = s.protocol === "web" ? s.host : `${s.host}:${s.port}`;
  const text = `Saved identity of ${address}.\nDo this only if you know why it changed.`;
  if (await confirm("Forget the server identity?", text, "Forget")) await run(() => call("forget_host", { sessionId: s.id }));
}

/** Creates or unlocks the vault. Resolves `false` if dismissed. */
export function unlock(): Promise<boolean> {
  return new Promise((resolve) => {
    const creating = !app.hasVault;
    form({
      title: creating ? "Create the vault" : "Unlock the vault",
      message: creating
        ? "The master password (at least 10 characters) protects the secrets. It cannot be recovered."
        : undefined,
      cancel: creating ? "Later" : "Browse only",
      ok: creating ? "Create" : "Unlock",
      fields: [
        { key: "password", label: "Master password", type: "password" },
        ...(creating ? [{ key: "again", label: "Repeat", type: "password" } as Field] : []),
      ],
      values: { password: "", again: "" },
      submit: async (v) => {
        if (creating && v.password !== v.again) throw new Error("the two passwords do not match");
        await call(creating ? "create_vault" : "unlock", { password: v.password });
        await refresh();
        resolve(true);
      },
      dismiss: () => resolve(false),
    });
  });
}

export async function lock() {
  // What a KeePass file holds must not stay on screen.
  app.dialogs = app.dialogs.filter((d) => d.kind !== "keepass");
  await run(() => call("lock_vault"));
}

export function changeMaster() {
  form({
    title: "Change master password",
    fields: [
      { key: "old", label: "Current", type: "password" },
      { key: "new", label: "New", type: "password" },
      { key: "again", label: "Repeat", type: "password" },
    ],
    values: { old: "", new: "", again: "" },
    submit: async (v) => {
      if (v.new !== v.again) throw new Error("the two passwords do not match");
      await call("change_master", { old: v.old, new: v.new });
      notify("Master password changed");
    },
  });
}

export async function settingsForm() {
  const s = await call<Settings>("get_settings");
  form({
    title: "Settings",
    ok: "Save",
    fields: [
      {
        key: "theme",
        label: "Theme",
        type: "select",
        options: [
          { value: "system", label: "System" },
          { value: "light", label: "Light" },
          { value: "dark", label: "Dark" },
        ],
      },
      { key: "reconnect", label: "Reconnect lost shells", type: "checkbox" },
      { key: "updates", label: "Look for updates at startup", type: "checkbox" },
      { key: "news", label: "Security news on the home page", type: "checkbox" },
      { key: "lock", label: "Lock after (seconds, 0: never)", type: "number" },
      { key: "clipboard", label: "Clear clipboard after (s, 0: never)", type: "number" },
    ],
    values: {
      theme: app.theme,
      reconnect: app.autoReconnect,
      updates: app.checkUpdates,
      news: app.news,
      lock: String(s.auto_lock_secs),
      clipboard: String(s.clipboard_clear_secs),
    },
    submit: async (v) => {
      // An empty field must not silently mean "never".
      if (![v.lock, v.clipboard].every((n) => /^\s*\d+\s*$/.test(str(n))))
        throw new Error("enter a number of seconds (0: never)");
      await call("set_settings", {
        settings: {
          auto_lock_secs: Number(v.lock),
          clipboard_clear_secs: Number(v.clipboard),
        },
      });
      prefer({ theme: str(v.theme), autoReconnect: !!v.reconnect, checkUpdates: !!v.updates, news: !!v.news });
    },
  });
}

export function backupForm() {
  form({
    title: "Database backup",
    message: "Full copy: sessions, profiles and secrets, encrypted with the master password.",
    ok: "Save",
    fields: [{ key: "path", label: "Destination file (new)", type: "savefile" }],
    values: { path: "" },
    submit: async (v) => {
      await call("backup", { path: v.path });
      message("Backup", `Copy saved to ${str(v.path)}`);
    },
  });
}

export function rdmForm() {
  form({
    title: "Import from Remote Desktop Manager",
    message:
      "Choose the .rdm export; add the CSV with the passwords to import those too. " +
      "The CSV holds unencrypted passwords: delete it after the import.",
    ok: "Preview",
    fields: [
      { key: "path", label: ".rdm or .csv file", type: "file" },
      { key: "csv", label: "CSV with passwords", type: "file" },
    ],
    values: { path: "", csv: "" },
    submit: async (v) => {
      const args = { path: v.path, csv: v.csv || null };
      const preview = await call<string>("import_rdm", { ...args, dryRun: true });
      // Not awaited: the first dialog closes and the question replaces it.
      void confirm("Import?", preview, "Import").then(async (yes) => {
        if (yes) await run(async () => message("Import", await call("import_rdm", { ...args, dryRun: false })));
      });
    },
  });
}

export async function databaseForm() {
  const info = await call<DatabaseInfo>("database_info");
  if (info.source === "environment")
    return message("Database", `In use: ${info.path}\nSet by the SSHH_DB variable.`);
  form({
    title: "Database location",
    message:
      `In use: ${info.path}\n\n` +
      "Choose a folder, a network share too. If it holds no database, the one in use is copied " +
      "there, otherwise the one found is used. On the share, names, hosts, users and notes " +
      "are unencrypted (passwords are encrypted). Avoid editing from two computers at once.",
    ok: "Use",
    fields: [
      {
        key: "where",
        label: "Database",
        type: "select",
        options: [
          { value: "folder", label: "In a chosen folder" },
          { value: "default", label: "Local default" },
        ],
      },
      { key: "path", label: "Folder", type: "folder", visible: (v) => v.where === "folder" },
    ],
    values: { where: "folder", path: "" },
    submit: async (v) => {
      if (v.where === "folder" && !str(v.path).trim()) throw new Error("choose the folder");
      await call("choose_database", { path: v.where === "folder" ? str(v.path).trim() : null });
      await refresh();
      // Not awaited: this dialog has to close first.
      void unlock();
    },
  });
}

export async function remoteForm() {
  const file = await call<string | null>("remote_file");
  form({
    title: "Remote copy",
    message:
      (file ? `In use: ${file}\n\n` : "") +
      "A copy of the whole database, connections and profiles, in a folder of your choice: an " +
      "OpenCloud one, say. You keep working on the local database; the copy is updated only with " +
      "“Sync with remote copy”. Passwords and keys are encrypted with the master password; names, " +
      "hosts, users and notes are not.",
    ok: "Save",
    fields: [
      {
        key: "what",
        label: "Remote copy",
        type: "select",
        options: [
          { value: "folder", label: "In a chosen folder" },
          { value: "none", label: "None" },
        ],
      },
      { key: "path", label: "Folder", type: "folder", visible: (v) => v.what === "folder" },
    ],
    values: { what: "folder", path: "" },
    submit: async (v) => {
      if (v.what === "folder" && !str(v.path).trim()) throw new Error("choose the folder");
      await call("set_remote", { path: v.what === "folder" ? str(v.path).trim() : null });
      // Not awaited: this dialog has to close first.
      if (v.what === "folder") void syncRemote();
    },
  });
}

export async function syncRemote(keep: Keep | null = null, password: string | null = null): Promise<void> {
  try {
    const outcome = await unlocking(() => call<SyncOutcome>("sync_remote", { keep, password }));
    if (outcome === "conflict") return remoteConflict();
    await refresh();
    message("Remote copy", outcomeText(outcome));
  } catch (error) {
    const f = failure(error);
    if (f.kind === "copy-password") return copyPasswordForm(keep);
    if (f.kind !== "tampered") return message("Not synced", f.message);
    const text = `${f.message}.\n\nReplace it with this computer's data? The file in the folder is kept beside it, as “.previous”.`;
    if (await confirm("The remote copy cannot be trusted", text, "Replace it")) await syncRemote("local");
  }
}

function copyPasswordForm(keep: Keep | null) {
  form({
    title: "Master password of the remote copy",
    message:
      "The copy was made with another vault. Its master password proves that it is yours: " +
      "the one of the computer that sent it.",
    ok: "Continue",
    fields: [{ key: "password", label: "Master password", type: "password" }],
    values: { password: "" },
    // Not awaited: this dialog has to close first.
    submit: (v) => {
      if (v.password) void syncRemote(keep, String(v.password));
    },
  });
}

function remoteConflict() {
  form({
    title: "Both copies changed",
    message:
      "This computer and the remote copy both changed since the last sync. The two cannot be " +
      "merged: choose which one to keep. The other is saved beside it, with “.previous” added " +
      "to its name.",
    danger: true,
    ok: "Continue",
    fields: [
      {
        key: "keep",
        label: "Keep",
        type: "select",
        options: [
          { value: "", label: "Neither for now" },
          { value: "local", label: "This computer's" },
          { value: "remote", label: "The remote copy's" },
        ],
      },
    ],
    values: { keep: "" },
    // Not awaited: this dialog has to close first.
    submit: (v) => {
      if (v.keep) void syncRemote(v.keep as Keep);
    },
  });
}

/** Shown when the configured database cannot be opened; nothing else is possible until then. */
export function databaseUnavailable(error: string) {
  form({
    title: "Database not reachable",
    message: error,
    danger: true,
    cancel: null,
    ok: "Continue",
    fields: [
      {
        key: "what",
        label: "What to do",
        type: "select",
        options: [
          { value: "retry", label: "Retry (after mounting the share)" },
          { value: "folder", label: "Use the database of another folder" },
          { value: "default", label: "Use the local database" },
        ],
      },
      { key: "path", label: "Folder", type: "folder", visible: (v) => v.what === "folder" },
    ],
    values: { what: "retry", path: "" },
    submit: async (v) => {
      if (v.what === "retry") await call("retry_database");
      else {
        if (v.what === "folder" && !str(v.path).trim()) throw new Error("choose the folder");
        await call("choose_database", { path: v.what === "folder" ? str(v.path).trim() : null });
      }
      await refresh();
      void unlock();
    },
    // Escape must not leave the window in use without a database.
    dismiss: () => databaseUnavailable(error),
  });
}

export function sshConfigForm() {
  form({
    title: "Import SSH configuration",
    ok: "Import",
    fields: [{ key: "path", label: "File (e.g. ~/.ssh/config)", type: "file" }],
    values: { path: "" },
    submit: async (v) => {
      const report = await call<string>("import_ssh_config", { path: v.path });
      await refresh();
      message("Import", report);
    },
  });
}

export function exportForm() {
  form({
    title: "Export CSV",
    ok: "Export",
    fields: [
      { key: "path", label: "Destination file", type: "savefile" },
      { key: "passwords", label: "Include UNENCRYPTED passwords", type: "checkbox" },
      {
        key: "master",
        label: "Repeat the master password",
        type: "password",
        visible: (v) => Boolean(v.passwords),
      },
    ],
    values: { path: "", passwords: false, master: "" },
    submit: async (v) => {
      const [sessions, passwords] = await call<[number, number]>("export_csv", {
        path: v.path,
        masterPassword: v.passwords ? v.master : null,
      });
      message("Export", `${sessions} sessions (${passwords} passwords) to ${str(v.path)}`);
    },
  });
}

export async function keepassForm(kind: "session" | "profile", id: Id) {
  const link = await call<{ path: string; keyfile: string | null } | null>("get_keepass_link", {
    kind,
    id,
  });
  form({
    title: "Link a KeePass entry",
    message: "Leave the file empty to unlink. The file is never modified.",
    ok: "Open",
    fields: [
      { key: "path", label: ".kdbx file", type: "file" },
      { key: "password", label: "File password", type: "password" },
      { key: "keyfile", label: "Keyfile (optional)", type: "file" },
    ],
    values: { path: link?.path ?? "", password: "", keyfile: link?.keyfile ?? "" },
    submit: async (v) => {
      if (!v.path) {
        await call("keepass_link", { kind, id, link: null });
        await refresh();
        return;
      }
      const keyfile = v.keyfile ? str(v.keyfile) : null;
      const entries = await call<Entry[]>("keepass_open", {
        path: v.path,
        password: v.password,
        keyfile,
      });
      if (!entries.length) throw new Error("the file has no entries");
      form({
        title: "Choose the entry",
        ok: "Link",
        fields: [
          {
            key: "uuid",
            label: "Entry",
            type: "select",
            options: entries.map((e) => ({
              value: e.uuid,
              label: `${e.group}/${e.title} (${e.username})`,
            })),
          },
        ],
        values: { uuid: entries[0].uuid },
        submit: async (choice) => {
          await call("keepass_link", { kind, id, link: { path: v.path, keyfile, uuid: choice.uuid } });
          await refresh();
        },
      });
    },
  });
}

/** Opens a locked KeePass file needed by a connection. */
export async function openKeepass(path: string, keyfile: string | null): Promise<boolean> {
  const password = await ask("KeePass", `Password of ${path}`, true);
  if (password === null) return false;
  try {
    await call("keepass_open", { path, password, keyfile });
    return true;
  } catch (error) {
    message("Error", failure(error).message);
    return false;
  }
}
