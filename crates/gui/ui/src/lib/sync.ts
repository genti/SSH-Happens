// Shared folders: configuration and synchronisation.

import { call, failure, type Folder, type Id, type SyncReport } from "./api";
import { splashText } from "./splash";
import { app, confirm, form, message, notify, refresh } from "./store.svelte";

const str = (value: unknown) => String(value ?? "").trim();

export const sharedRoot = (folder: Id) => app.shared.find((r) => r.folder_id === folder);

/** One line for the status bar; details only for what needs attention. */
export function summary(name: string, r: SyncReport) {
  const parts = [
    ["added", r.added.length],
    ["updated", r.updated.length],
    ["removed", r.removed.length],
  ]
    .filter(([, n]) => n)
    .map(([what, n]) => `${what}: ${n}`);
  return `“${name}” synced: ${parts.join(", ") || "no changes"}`;
}

function details(name: string, r: SyncReport) {
  const lines: string[] = [];
  if (r.conflicts.length)
    lines.push(`Changed on both sides, the most recent kept:\n${r.conflicts.join("\n")}`);
  if (r.private_jumps.length)
    lines.push(
      `They use a jump host outside the folder; others receive them without it:\n${r.private_jumps.join("\n")}`,
    );
  if (lines.length) message(`Sync of “${name}”`, lines.join("\n\n"));
}

const folderName = (id: Id) => app.tree.folders.find((f) => f.id === id)?.name ?? "?";

async function run(folder: Id, startup: boolean) {
  const name = folderName(folder);
  const report = await call<SyncReport>("sync_now", { folder, startup });
  await refresh();
  notify(summary(name, report));
  details(name, report);
}

export async function syncNow(folder: Id, unlock: () => Promise<boolean>): Promise<void> {
  notify(`Syncing “${folderName(folder)}”…`);
  try {
    await run(folder, false);
  } catch (error) {
    const f = failure(error);
    if (f.kind === "locked" && (await unlock())) return syncNow(folder, unlock);
    if (f.kind === "hostkey") message("SERVER IDENTITY HAS CHANGED", f.message, true);
    else message(`“${folderName(folder)}” not synced`, f.message);
  }
}

export async function syncAll(unlock: () => Promise<boolean>) {
  for (const root of [...app.shared]) await syncNow(root.folder_id, unlock);
}

/**
 * Synchronises at start-up, without ever asking anything. Returns the folders that need the
 * vault, to be tried again once it is open. The backend gives a server five seconds.
 */
export async function startupSync(folders: Id[]): Promise<Id[]> {
  const locked: Id[] = [];
  for (const folder of folders) {
    const name = folderName(folder);
    splashText(`Syncing “${name}”…`);
    try {
      await run(folder, true);
    } catch (error) {
      const f = failure(error);
      if (f.kind === "locked") locked.push(folder);
      else if (f.kind === "hostkey") message("SERVER IDENTITY HAS CHANGED", f.message, true);
      else notify(`“${name}” not synced: ${f.message}`);
    }
  }
  return locked;
}

export function syncForm(folder: Folder) {
  const current = sharedRoot(folder.id);
  if (!app.tree.profiles.length) {
    message(
      "A profile is needed",
      "First create a profile (File › New › Login profile) with the user and key for the server.",
    );
    return;
  }
  // A key read from a file cannot travel: the file is only here.
  const shareable = app.tree.profiles.filter((p) => p.identity.auth !== "keyfile");
  form({
    title: `Sync “${folder.name}”`,
    message:
      "Folders and connections go into a file on the server, over SSH. Your logins stay here, except the profiles you tick: their passwords go to the server encrypted with the group passphrase, and anyone who knows it can read them. Notes travel unencrypted.",
    ok: "Save and sync",
    fields: [
      { key: "host", label: "SSH server", type: "text" },
      { key: "port", label: "Port", type: "number" },
      { key: "path", label: "File on the server", type: "text" },
      {
        key: "profile",
        label: "Login profile",
        type: "select",
        options: app.tree.profiles.map((p) => ({ value: String(p.id), label: p.name })),
      },
      {
        key: "first",
        label: "What is there now",
        type: "select",
        visible: () => !current,
        options: [
          { value: "merge", label: "Merge with the server" },
          { value: "aside", label: "Keep it private, download the server's" },
        ],
      },
      ...shareable.map((p) => ({
        key: `share${p.id}`,
        label: `Share the login “${p.name}”`,
        type: "checkbox" as const,
      })),
      {
        key: "passphrase",
        label: current?.has_passphrase
          ? "Group passphrase (empty: unchanged)"
          : "Group passphrase (if logins are shared)",
        type: "password",
      },
    ],
    values: {
      host: current?.host ?? "",
      port: String(current?.port ?? 22),
      path: current?.path ?? "rsm-connessioni.json",
      profile: String(current?.profile_id ?? app.tree.profiles[0].id),
      first: "merge",
      passphrase: "",
      ...Object.fromEntries(
        shareable.map((p) => [`share${p.id}`, current?.profiles?.includes(p.id) ?? false]),
      ),
    },
    submit: async (v) => {
      const shared = shareable.filter((p) => v[`share${p.id}`] === true).map((p) => p.id);
      const passphrase = String(v.passphrase ?? "") || null;
      const { unlock } = await import("./actions");
      // Passwords and passphrase go through the vault.
      if ((shared.length || passphrase) && !app.unlocked && !(await unlock()))
        throw new Error("the vault must be unlocked");
      await call("sync_save", {
        root: {
          folder_id: folder.id,
          host: str(v.host),
          port: Number(v.port || 22),
          path: str(v.path),
          profile_id: Number(v.profile),
        },
        keepMinePrivate: !current && v.first === "aside",
        shared,
        passphrase,
      });
      await refresh();
      void syncNow(folder.id, unlock);
    },
  });
}

export async function stopSync(folder: Folder) {
  const ok = await confirm(
    "Stop syncing?",
    `“${folder.name}” stays as it is here and on the server; changes are no longer exchanged.`,
    "Stop syncing",
  );
  if (!ok) return;
  await call("sync_stop", { folder: folder.id });
  await refresh();
}

/** A synchronisation changed where a session leads: connect only if the user agrees. */
export async function reviewed(sessionId: Id, text: string): Promise<boolean> {
  if (!(await confirm("Check before connecting", `${text}\n\nContinue?`, "Connect"))) return false;
  await call("mark_reviewed", { sessionId });
  return true;
}
