<script lang="ts">
  /* global __APP_VERSION__ */
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import BatchDialog from "./BatchDialog.svelte";
  import CheckDialog from "./CheckDialog.svelte";
  import VpnDialog from "./VpnDialog.svelte";
  import VpnRun from "./VpnRun.svelte";
  import CommandsDialog from "./CommandsDialog.svelte";
  import RunDialog from "./RunDialog.svelte";
  import HealthDialog from "./HealthDialog.svelte";
  import FilesDialog from "./FilesDialog.svelte";
  import FormDialog from "./FormDialog.svelte";
  import Generator from "./Generator.svelte";
  import GroupsDialog from "./GroupsDialog.svelte";
  import HelpDialog from "./HelpDialog.svelte";
  import Icon from "./Icon.svelte";
  import KeePassDialog from "./KeePassDialog.svelte";
  import { shortcuts } from "./lib/help";
  import ImportDialog from "./ImportDialog.svelte";
  import MenuBar from "./MenuBar.svelte";
  import MenuList from "./MenuList.svelte";
  import Palette from "./Palette.svelte";
  import Tree from "./Tree.svelte";
  import Workspace from "./Workspace.svelte";
  import * as actions from "./lib/actions";
  import { sharedRoot, startupSync, stopSync, syncAll, syncForm, syncNow } from "./lib/sync";
  import { hideSplash } from "./lib/splash";
  import { call, type DatabaseInfo, type Id } from "./lib/api";
  import { searchRows, visibleRows, type Row } from "./lib/rows";
  import { ALL } from "./lib/broadcast";
  import { layouts } from "./lib/layout";
  import { flatten, type MenuItem } from "./lib/menu";
  import {
    activePane, activeTab, addGroup, app, arrange, askClose, closeDialog, closeTab, confirm, cycleTab,
    duplicate, duplicateTab, focusNext, form, gather, message, sessionOf, movePane, onLocked, manageCommands, openCheck, openFiles, runCommand, runOnAll, checkAvailable, startVpn, openDesktop, openExternal, openSession, DESKTOP_INSIDE, refresh,
    run, liveColor, receiving, showBroadcast, split, startBroadcast, toggleBroadcast, toggleReceiver, showHealth, tabTitle, toggleMember, zoom, zoomFont, type TabData,
  } from "./lib/store.svelte";

  let view = $state<"sessions" | "profiles">("sessions");
  const open = new SvelteSet<Id>();
  let selected = $state<string | null>(null);
  let picked = $state<Id[]>([]);
  // Without those deleted meanwhile.
  const marked = $derived(picked.filter((id) => app.tree.sessions.some((s) => s.id === id)));
  let query = $state("");
  let found = $state<Id[]>([]);
  let palette = $state(false);
  let barOpen = $state<number | null>(null);
  let menu = $state<{ row: Row; x: number; y: number } | null>(null);
  let searchBox: HTMLInputElement | undefined = $state();
  let tree: ReturnType<typeof Tree> | undefined = $state();
  let workspace: ReturnType<typeof Workspace> | undefined = $state();
  let tabMenu = $state<{ tab: TabData; x: number; y: number } | null>(null);

  const media = window.matchMedia("(prefers-color-scheme: dark)");
  let systemDark = $state(media.matches);
  const dark = $derived(app.theme === "dark" || (app.theme === "system" && systemDark));
  $effect(() => {
    document.documentElement.dataset.theme = dark ? "dark" : "light";
    localStorage.setItem("theme", app.theme);
  });

  let update = $state<{ version: string; installs: boolean } | null>(null);
  let installing = $state(false);

  async function lookForUpdate(asked: boolean) {
    try {
      update = (await call<typeof update>("newer_version")) ?? null;
    } catch {
      // Offline at startup is not worth a message.
      if (asked) app.status = "Could not check for updates";
      return;
    }
    // At startup the button says enough; asked for, the answer is put in words.
    if (asked) app.status = update ? `Version ${update.version} is available` : "No newer version found";
  }
  async function getUpdate() {
    if (!update || installing) return;
    const { version, installs } = update;
    try {
      if (!installs) return await call("open_download_page");
      const open = app.tabs.some((t) => t.panes.some((p) => p.status === "open"));
      const warning = open ? " Open sessions may be closed." : "";
      const text = `Download version ${version} from GitHub and install it?${warning}`;
      if (!(await confirm("Update SSH Happens", text, "Install"))) return;
      installing = true;
      app.status = `Downloading version ${version}…`;
      await call("install_update");
      update = null;
      app.status = `${version} installed: reopen`;
    } catch (error) {
      app.status = String(error);
    } finally {
      installing = false;
    }
  }

  const rows = $derived(
    query.trim()
      ? searchRows(app.tree.sessions, found)
      : visibleRows(app.tree.folders, app.tree.sessions, open),
  );
  const current = $derived(rows.find((r) => r.key === selected) ?? null);
  const currentFolder = $derived(
    !current ? null : current.kind === "folder" ? current.folder.id : current.session.folder_id,
  );

  $effect(() => {
    const asked = query;
    void app.tree; // search again when data changes
    if (asked.trim())
      void call<Id[]>("search", { query: asked }).then((ids) => {
        if (asked !== query) return;
        found = ids;
        if (ids.length) selected = `s${ids[0]}`;
      });
  });

  function toggle(id: Id, value: boolean) {
    if (value) open.add(id);
    else open.delete(id);
  }

  function openRow(row: Row) {
    if (row.kind === "session") openSession(row.session);
    else toggle(row.folder.id, !row.open);
  }

  function rowAction(action: "edit" | "delete" | "duplicate", row: Row) {
    if (row.kind === "session") {
      const s = row.session;
      if (action === "edit") actions.sessionForm(s);
      else if (action === "delete")
        void actions.remove(`Session “${s.name}”.`, "delete_session", s.id);
      else void run(() => call("duplicate_session", { id: s.id }));
    } else {
      const f = row.folder;
      if (action === "edit") actions.folderForm(f);
      else if (action === "delete")
        void actions.remove(`Folder “${f.name}” and everything inside it.`, "delete_folder", f.id);
      else void run(() => call("duplicate_folder", { id: f.id }));
    }
  }

  const editMany = (ids: Id[]) => actions.bulkForm(ids, () => (picked = []));

  /** Sessions of a folder and of the folders inside it. */
  function sessionsUnder(folder: Id) {
    const inside = [folder];
    for (const id of inside)
      inside.push(...app.tree.folders.filter((f) => f.parent_id === id).map((f) => f.id));
    return app.tree.sessions.filter((s) => s.folder_id !== null && inside.includes(s.folder_id)).map((s) => s.id);
  }

  const sshAmong = (ids: Id[]) =>
    app.tree.sessions
      .filter((s) => ids.includes(s.id) && s.protocol === "ssh")
      .map((s) => ({ id: s.id, name: s.name, host: s.host }));

  const savedCommands = (run: (command: (typeof app.commands)[number]) => unknown): MenuItem[] => [
    ...app.commands.map((c) => ({ label: c.name, run: () => run(c) })),
    ...(app.commands.length ? ["separator" as const] : []),
    { label: "Saved commands…", run: manageCommands },
  ];

  /** What can be done to many hosts at once; commands and health only reach SSH ones. */
  function onMany(title: string, ids: Id[]): MenuItem[] {
    const hosts = sshAmong(ids);
    return [
      { label: "Check reachability", disabled: !ids.length, run: () => available(ids) },
      { label: "Health table", disabled: !hosts.length, run: () => showHealth(title, hosts) },
      { label: "Run command", disabled: !hosts.length, items: savedCommands((c) => runOnAll(title, hosts, c)) },
    ];
  }


  /** Dots next to the names, opening the folders so that they are seen. */
  function available(ids: Id[]) {
    const sessions = app.tree.sessions.filter((s) => ids.includes(s.id));
    for (const session of sessions) {
      let folder = session.folder_id;
      while (folder !== null) {
        open.add(folder);
        folder = app.tree.folders.find((f) => f.id === folder)?.parent_id ?? null;
      }
    }
    void checkAvailable(sessions);
  }

  /** Which VPN a folder or a session uses; without its own it takes the folder's. */
  function vpnMenu(
    target: { folderId: Id } | { sessionId: Id },
    current: Id | undefined,
    inside = true,
  ): MenuItem {
    const assign = (vpnId: Id | null) => () =>
      run(async () => {
        await call("assign_vpn", { folderId: null, sessionId: null, ...target, vpnId });
        await refresh();
      });
    return {
      label: "VPN",
      items: [
        ...app.vpns.list.map((v) => ({ label: v.name, checked: current === v.id, run: assign(v.id) })),
        { label: inside ? "Same as the containing folder" : "None", checked: current === undefined, run: assign(null) },
        "separator",
        { label: "New VPN profile…", run: () => app.dialogs.push({ kind: "vpn", vpn: null }) },
      ],
    };
  }

  function rowMenu(row: Row): MenuItem[] {
    if (marked.length > 1 && row.kind === "session" && marked.includes(row.session.id))
      return [
        ...onMany(`${marked.length} selected sessions`, marked),
        "separator",
        { label: `Edit ${marked.length} sessions…`, run: () => editMany(marked) },
        {
          label: "Move…",
          run: () =>
            actions.moveForm(async (to) => {
              for (const id of marked) await call("move_session", { id, folderId: to });
            }),
        },
        { label: "Deselect", keys: "Esc", run: () => (picked = []) },
      ];
    const edit: MenuItem = { label: "Edit…", keys: "F2", run: () => rowAction("edit", row) };
    const duplicateEntry: MenuItem = { label: "Duplicate", keys: "Ctrl+D", run: () => rowAction("duplicate", row) };
    const remove: MenuItem = { label: "Delete…", keys: "Del", run: () => rowAction("delete", row) };
    if (row.kind === "folder") {
      const id = row.folder.id;
      const under = sessionsUnder(id);
      const shared: MenuItem[] =
        row.folder.parent_id === null
          ? [
              {
                label: "Sync",
                items: [
                  { label: "Set up…", run: () => syncForm(row.folder) },
                  { label: "Sync now", disabled: !sharedRoot(id), run: () => syncNow(id, actions.unlock) },
                  { label: "Stop syncing…", disabled: !sharedRoot(id), run: () => stopSync(row.folder) },
                ],
              },
            ]
          : [];
      return [
        { label: "New session…", run: () => actions.sessionForm(null, id) },
        { label: "New folder…", run: () => actions.folderForm(null, id) },
        "separator",
        {
          label: `All hosts (${under.length})`,
          disabled: !under.length,
          items: [
            ...onMany(`“${row.folder.name}”`, under),
            { label: "Edit all…", run: () => editMany(under) },
          ],
        },
        "separator",
        edit,
        { label: "Move…", run: () => actions.moveForm((to) => call("move_folder", { id, parentId: to })) },
        duplicateEntry,
        remove,
        "separator",
        {
          label: "Advanced",
          items: [
            ...shared,
            vpnMenu({ folderId: id }, app.vpns.folders[id], row.folder.parent_id !== null),
            {
              label: "Logo",
              items: [
                { label: "Choose a PNG image…", run: () => actions.chooseLogo(row.folder) },
                { label: "Remove", disabled: !row.folder.logo, run: () => actions.removeLogo(row.folder) },
              ],
            },
          ],
        },
      ];
    }
    const s = row.session;
    const ssh = s.protocol === "ssh";
    return [
      { label: "Connect", keys: "Enter", run: () => openSession(s) },
      ...(s.protocol === "rdp"
        ? [
            DESKTOP_INSIDE
              ? { label: "Open in external window", run: () => openExternal(s) }
              : { label: "Open in pane (experimental)", run: () => openDesktop(s) },
          ]
        : []),
      "separator",
      { label: "File transfer (SFTP)…", disabled: !ssh, run: () => openFiles(s) },
      { label: "Run command", disabled: !ssh, items: savedCommands((c) => runCommand(s, c)) },
      {
        label: "Check ports",
        items: [
          {
            label: "From this computer…",
            // Behind a jump host, that is where it can be reached from.
            run: () => openCheck(s.jump_id ?? null, s.host, String(s.port)),
          },
          { label: "From this host…", disabled: !ssh, run: () => openCheck(s.id) },
        ],
      },
      "separator",
      { label: "Copy user name", run: () => actions.copyUserName(s) },
      { label: "Copy password", run: () => actions.copyPassword(s) },
      "separator",
      edit,
      duplicateEntry,
      { label: "Move…", run: () => actions.moveForm((to) => call("move_session", { id: s.id, folderId: to })) },
      { label: "Favorite", checked: s.favorite, run: () => actions.toggleFavorite(s) },
      remove,
      "separator",
      {
        label: "Advanced",
        items: [
          vpnMenu({ sessionId: s.id }, app.vpns.sessions[s.id]),
          { label: "Link KeePass…", run: () => actions.keepassForm("session", s.id) },
          { label: "Forget server identity…", run: () => actions.forgetHost(s) },
        ],
      },
    ];
  }

  const tabMenuItems = (tab: TabData): MenuItem[] => [
    { label: "Rename…", run: () => renameTab(tab) },
    { label: "Duplicate tab", run: () => duplicateTab(tab) },
    "separator",
    { label: "Close tab", run: () => closeTab(tab.key) },
  ];

  async function quit() {
    if (app.tabs.length && !(await confirm("Quit?", "There are open sessions: quitting closes them.", "Quit")))
      return;
    await call("quit");
  }

  async function about() {
    const info = await call<DatabaseInfo>("database_info");
    message("SSH Happens", `Version ${__APP_VERSION__}\nDatabase: ${info.path}`);
  }

  const shortcutList = shortcuts.map(([keys, action]) => `${keys}  ${action}`).join("\n");

  const menus = $derived.by((): MenuItem[] => {
    const tab = activeTab();
    const pane = activePane();
    const shown = pane ? sessionOf(pane) : undefined;
    const noPane = !pane;
    return [
      {
        label: "File",
        items: [
          {
            label: "New",
            items: [
              { label: "Session…", keys: "Ctrl+Shift+N", run: () => actions.sessionForm(null, currentFolder) },
              { label: "Folder…", run: () => actions.folderForm(null, currentFolder) },
              { label: "Login profile…", run: () => actions.profileForm(null) },
              { label: "VPN profile…", run: () => app.dialogs.push({ kind: "vpn", vpn: null }) },
            ],
          },
          { label: "Quick connection…", keys: "Ctrl+Shift+K", run: actions.quickForm },
          "separator",
          {
            label: "Import",
            items: [
              { label: "From Remote Desktop Manager…", run: actions.rdmForm },
              { label: "From CSV…", run: () => app.dialogs.push({ kind: "import" }) },
              { label: "From ~/.ssh/config…", run: actions.sshConfigForm },
            ],
          },
          { label: "Export", items: [{ label: "To CSV…", run: actions.exportForm }] },
          {
            label: "Database",
            items: [
              { label: "Location (share)…", run: actions.databaseForm },
              { label: "Backup…", run: actions.backupForm },
            ],
          },
          {
            label: "Sync",
            items: [
              { label: "Shared folders now", disabled: !app.shared.length, run: () => syncAll(actions.unlock) },
              "separator",
              { label: "Remote copy of the database…", run: actions.remoteForm },
              { label: "Remote copy now", run: () => actions.syncRemote() },
            ],
          },
          "separator",
          { label: "Quit", run: quit },
        ],
      },
      {
        // What acts on the entry selected in the list.
        label: "Host",
        items: [
          ...(current ? rowMenu(current) : [{ label: "Select a host or folder in the list", disabled: true }]),
          "separator",
          { label: "Search in the list…", keys: "Ctrl+Shift+F", run: () => searchBox?.focus() },
          {
            label: "Check reachability of all",
            disabled: !app.tree.sessions.length,
            run: () => available(app.tree.sessions.map((s) => s.id)),
          },
          {
            label: "Clear status dots",
            disabled: !Object.keys(app.availability).length,
            run: () => (app.availability = {}),
          },
        ],
      },
      {
        // What acts on the open pane.
        label: "Session",
        items: [
          {
            label: "Reconnect",
            keys: "Ctrl+Shift+R",
            disabled: noPane,
            run: () => pane && workspace?.reconnect(pane.key),
          },
          { label: "Duplicate in a new tab", keys: "Ctrl+Shift+T", disabled: noPane, run: () => duplicate() },
          { label: "Split right", keys: "Ctrl+Shift+D", disabled: noPane, run: () => split("columns") },
          { label: "Split down", keys: "Ctrl+Shift+E", disabled: noPane, run: () => split("rows") },
          "separator",
          {
            label: "File transfer (SFTP)…",
            disabled: shown?.protocol !== "ssh",
            run: () => shown && openFiles(shown),
          },
          {
            label: "Broadcast",
            items: [
              {
                label: app.live === null ? "Type in one, goes to all" : "Stop broadcasting",
                keys: "Ctrl+Shift+M",
                run: toggleBroadcast,
              },
              {
                label: "Send to",
                disabled: !tab,
                items: [
                  { label: "All shells", checked: app.live === ALL, run: () => startBroadcast(ALL) },
                  ...app.groups.map((g) => ({
                    label: g.name,
                    checked: app.live === g.id,
                    run: () => startBroadcast(g.id),
                  })),
                ],
              },
              {
                label: "Add or remove this shell",
                disabled: shown?.protocol !== "ssh",
                run: () => pane && toggleReceiver(pane.key),
              },
              "separator",
              { label: "Groups…", keys: "Ctrl+Shift+G", run: () => app.dialogs.push({ kind: "groups" }) },
              { label: "New group from the shells of this tab", disabled: !tab, run: groupTab },
              { label: "Command bar (one line at a time)", checked: app.broadcast, run: () => showBroadcast() },
            ],
          },
          "separator",
          { label: "Close pane", keys: "Ctrl+Shift+W", disabled: noPane, run: () => pane && askClose([pane.key]) },
          { label: "Close tab", disabled: !tab, run: () => tab && closeTab(tab.key) },
        ],
      },
      {
        label: "View",
        items: [
          {
            label: "Layout",
            disabled: !tab,
            items: [
              ...layouts.map((l) => ({ label: l.label, checked: tab?.layout === l.kind, run: () => arrange(l.kind) })),
              "separator",
              { label: "Gather all shells", keys: "Ctrl+Shift+A", run: gather },
              { label: "Zoom pane", keys: "Ctrl+Shift+Enter", checked: tab?.zoomed, run: zoom },
              { label: "Move pane to a new tab", run: () => pane && movePane(pane.key, null) },
            ],
          },
          {
            label: "Tabs",
            disabled: !tab,
            items: [
              { label: "Next", keys: "Ctrl+Tab", run: () => cycleTab(1) },
              { label: "Previous", keys: "Ctrl+Shift+Tab", run: () => cycleTab(-1) },
              { label: "Rename…", run: () => tab && renameTab(tab) },
              { label: "Duplicate", run: () => duplicateTab() },
            ],
          },
          "separator",
          {
            label: "Theme",
            items: [
              { label: "Light", checked: app.theme === "light", run: () => (app.theme = "light") },
              { label: "Dark", checked: app.theme === "dark", run: () => (app.theme = "dark") },
              { label: "System", checked: app.theme === "system", run: () => (app.theme = "system") },
            ],
          },
          {
            label: "Terminal text",
            items: [
              { label: "Larger", keys: "Ctrl++", run: () => zoomFont(1) },
              { label: "Smaller", keys: "Ctrl+-", run: () => zoomFont(-1) },
              { label: "Normal", keys: "Ctrl+0", run: () => zoomFont(0) },
            ],
          },
          {
            label: "Session list",
            keys: "Ctrl+Shift+B",
            checked: !app.sidebarHidden,
            run: () => (app.sidebarHidden = !app.sidebarHidden),
          },
        ],
      },
      {
        label: "Tools",
        items: [
          { label: "Password generator…", run: () => app.dialogs.push({ kind: "generator" }) },
          {
            label: "Vault",
            items: [
              { label: "Unlock…", disabled: app.unlocked, run: actions.unlock },
              { label: "Lock", keys: "Ctrl+Shift+L", disabled: !app.unlocked, run: actions.lock },
              { label: "Change master password…", run: actions.changeMaster },
            ],
          },
          { label: "KeePass…", run: () => app.dialogs.push({ kind: "keepass" }) },
          { label: "Port check and ping…", run: () => openCheck() },
          { label: "Saved commands…", run: manageCommands },
          "separator",
          { label: "Settings…", keys: "Ctrl+,", run: actions.settingsForm },
        ],
      },
      {
        label: "Help",
        items: [
          { label: "User guide…", run: () => app.dialogs.push({ kind: "help" }) },
          { label: "Find an action…", keys: "Ctrl+Shift+P", run: () => (palette = true) },
          { label: "Keyboard shortcuts", run: () => message("Shortcuts", shortcutList) },
          "separator",
          { label: "Check for updates", run: () => lookForUpdate(true) },
          "separator",
          { label: "About", run: about },
        ],
      },
    ];
  });

  // The palette offers the same entries, named after their section.
  const commands = $derived(flatten(menus));

  function groupTab() {
    const tab = activeTab();
    if (!tab) return;
    const group = addGroup();
    for (const pane of tab.panes) toggleMember(group, pane.key);
    startBroadcast(group.id);
  }

  function renameTab(tab: TabData) {
    form({
      title: "Tab name",
      fields: [{ key: "name", label: "Name (empty: automatic)", type: "text" }],
      values: { name: tab.name },
      submit: (v) => {
        tab.name = String(v.name).trim();
      },
    });
  }

  function shortcut(event: KeyboardEvent) {
    // A remote desktop gets every key but the Ctrl+Shift ones of the application.
    const remote = event.target instanceof Element && event.target.closest(".desktop");
    if (remote && !(event.ctrlKey && event.shiftKey)) return;
    const zooms: Record<string, number> = { "+": 1, "=": 1, "-": -1, "0": 0 };
    if (event.ctrlKey && !event.altKey && event.key in zooms) zoomFont(zooms[event.key]);
    else if (event.ctrlKey && event.key === "Tab") cycleTab(event.shiftKey ? -1 : 1);
    else if (event.ctrlKey && event.shiftKey) {
      const pane = activePane();
      const map: Record<string, () => unknown> = {
        KeyP: () => (palette = true),
        KeyN: () => actions.sessionForm(null, currentFolder),
        KeyF: () => searchBox?.focus(),
        KeyD: () => split("columns"),
        KeyE: () => split("rows"),
        KeyL: actions.lock,
        KeyT: () => duplicate(),
        KeyK: actions.quickForm,
        KeyA: gather,
        KeyM: toggleBroadcast,
        KeyG: () => app.dialogs.push({ kind: "groups" }),
        KeyB: () => (app.sidebarHidden = !app.sidebarHidden),
        KeyR: () => pane && workspace?.reconnect(pane.key),
        KeyW: () => pane && askClose([pane.key]),
        Enter: zoom,
        ArrowRight: () => focusNext(1),
        ArrowDown: () => focusNext(1),
        ArrowLeft: () => focusNext(-1),
        ArrowUp: () => focusNext(-1),
      };
      if (!(event.code in map)) return;
      if (app.dialogs.length) return;
      map[event.code]();
    } else if (event.ctrlKey && event.key === "," && !app.dialogs.length) void actions.settingsForm();
    else return;
    event.preventDefault();
    event.stopPropagation();
  }

  let lastActivity = 0;
  function activity() {
    // Postpones the auto-lock, at most once every few seconds.
    if (Date.now() - lastActivity > 5000) {
      lastActivity = Date.now();
      void call("activity");
    }
  }

  onMount(() => {
    const changed = (e: MediaQueryListEvent) => (systemDark = e.matches);
    media.addEventListener("change", changed);
    // Capture: shortcuts win over the terminal.
    window.addEventListener("keydown", shortcut, true);
    const unlisten = [
      listen("locked", async () => {
        app.live = null;
        app.dialogs = app.dialogs.filter((d) => d.kind !== "keepass");
        await refresh();
        app.status = "Vault locked after inactivity";
      }),
      listen("close-requested", async () => {
        if (await confirm("Quit?", "There are open sessions: quitting closes them.", "Quit"))
          await call("quit");
      }),
      listen<number>("question-gone", ({ payload }) => {
        app.dialogs = app.dialogs.filter((d) => d.kind !== "form" || d.question !== payload);
      }),
      listen<{ id: number; kind: string; message: string }>("question", ({ payload: q }) => {
        const answer = (value: string | null) => void call("answer", { id: q.id, value });
        const confirming = q.kind === "confirm";
        form({
          question: q.id,
          title: confirming ? "Server identity" : "Authentication",
          message: q.message,
          ok: confirming ? "Accept and save" : "OK",
          fields: confirming
            ? []
            : [{ key: "value", label: "Answer", type: q.kind === "secret" ? "password" : "text" }],
          values: { value: "" },
          submit: (v) => answer(confirming ? "yes" : String(v.value)),
          dismiss: () => answer(null),
        });
      }),
    ];
    onLocked(actions.unlock);
    // On its own: a slow network must not hold back the window.
    if (app.checkUpdates) void lookForUpdate(false);
    void refresh()
      .then(async () => {
        const { error } = await call<DatabaseInfo>("database_info");
        const waiting = error ? [] : await startupSync(app.shared.map((r) => r.folder_id));
        hideSplash();
        if (error) actions.databaseUnavailable(error);
        else if ((await actions.unlock()) && waiting.length) await startupSync(waiting);
      })
      .catch((error: unknown) => {
        hideSplash();
        app.status = String(error);
      });
    return () => {
      media.removeEventListener("change", changed);
      window.removeEventListener("keydown", shortcut, true);
      for (const u of unlisten) void u.then((stop) => stop());
    };
  });
</script>

<!-- The web view's own menu offers "Reload", which would drop every session. -->
<svelte:window
  oncontextmenu={(e) => !(e.target instanceof HTMLInputElement) && e.preventDefault()}
  onfocus={() => void refresh()} onpointerdown={activity} onkeydown={activity} onclick={() => (menu = tabMenu = null)} />

<div class="window">
<MenuBar {menus} bind:open={barOpen} />
<main style:grid-template-columns="{app.sidebarHidden ? '0px' : `min(${app.sidebar}px, 40vw)`} minmax(0, 1fr)">
  <aside inert={app.sidebarHidden}>
    <div
      class="sidebar-gutter"
      role="separator"
      aria-orientation="vertical"
      onpointerdown={(e) => {
        e.preventDefault();
        const handle = e.currentTarget;
        handle.setPointerCapture(e.pointerId);
        handle.onpointermove = (m) => (app.sidebar = Math.min(600, Math.max(220, m.clientX)));
        handle.onpointerup = () => {
          handle.onpointermove = handle.onpointerup = null;
          localStorage.setItem("sidebar-width", String(app.sidebar));
        };
      }}
    ></div>
    <header>
      <div class="segmented" role="group" aria-label="List">
        <button aria-pressed={view === "sessions"} onclick={() => (view = "sessions")}>Sessions</button>
        <button aria-pressed={view === "profiles"} onclick={() => (view = "profiles")}>Profiles</button>
      </div>
      <button class="ghost square" title="Hide the list (Ctrl+Shift+B)" aria-label="Hide the list" onclick={() => (app.sidebarHidden = true)}>
        <Icon name="sidebar" />
      </button>
    </header>
    {#if view === "sessions"}
      <div class="bar">
        <label class="search">
          <Icon name="search" />
          <input
            type="search"
            placeholder="Search"
            title="Ctrl+Shift+F"
            aria-label="Search"
            bind:this={searchBox}
            bind:value={query}
            onkeydown={(e) => {
              if (e.key === "Escape") query = "";
              else if (e.key === "Enter" && current) openRow(current);
              else if (e.key === "ArrowDown") tree?.focus();
            }}
          />
        </label>
      </div>
      <div class="bar tools">
        <button class="new" title="New session (Ctrl+Shift+N)" onclick={() => actions.sessionForm(null, currentFolder)}>
          <Icon name="plus" /> Session
        </button>
        <button class="ghost square" title="New folder" aria-label="New folder" onclick={() => actions.folderForm(null, currentFolder)}>
          <Icon name="folderPlus" />
        </button>
        <button
          class="ghost square"
          title="Quick connection, without saving it (Ctrl+Shift+K)"
          aria-label="Quick connection"
          onclick={actions.quickForm}><Icon name="bolt" /></button
        >
        <button
          class="ghost square"
          title="Actions on the selected item"
          aria-label="Actions"
          disabled={!current}
          onclick={(e) => {
            e.stopPropagation();
            const box = e.currentTarget.getBoundingClientRect();
            menu = { row: current!, x: box.left, y: box.bottom };
          }}><Icon name="more" /></button
        >
      </div>
      <Tree
        bind:this={tree}
        {rows}
        bind:selected
        bind:marked={() => marked, (ids) => (picked = ids)}
        onopen={openRow}
        ontoggle={toggle}
        onaction={rowAction}
        onmenu={(row, x, y) => (menu = { row, x, y })}
      />
    {:else}
      <div class="bar tools">
        <button class="new" onclick={() => actions.profileForm(null)}><Icon name="plus" /> Login profile</button>
      </div>
      <ul class="profiles">
        {#each app.tree.profiles as profile (profile.id)}
          <li>
            <button class="ghost grow" onclick={() => actions.profileForm(profile)}>
              <span class="avatar" aria-hidden="true">{profile.name.slice(0, 1).toUpperCase()}</span>
              <span class="who"><strong>{profile.name}</strong><small>{profile.identity.username}</small></span>
            </button>
            <button class="ghost square" title="Link KeePass" aria-label="Link KeePass" onclick={() => actions.keepassForm("profile", profile.id)}>
              <Icon name="link" />
            </button>
            <button
              class="ghost square"
              title="Delete"
              aria-label="Delete"
              onclick={() => actions.remove(`Profile “${profile.name}”.`, "delete_profile", profile.id)}><Icon name="trash" /></button
            >
          </li>
        {:else}
          <li class="none">No profiles yet: a profile is a login reused by several sessions.</li>
        {/each}
      </ul>
      <div class="bar tools">
        <button class="new" onclick={() => app.dialogs.push({ kind: "vpn", vpn: null })}><Icon name="plus" /> VPN profile</button>
      </div>
      <ul class="profiles">
        {#each app.vpns.list as vpn (vpn.id)}
          <li>
            <button class="ghost grow" onclick={() => app.dialogs.push({ kind: "vpn", vpn })}>
              <span class="avatar" aria-hidden="true">{vpn.name.slice(0, 1).toUpperCase()}</span>
              <span class="who"><strong>{vpn.name}</strong><small>{vpn.commands.up}</small></span>
            </button>
            <button class="ghost square" title="Start the VPN" aria-label="Start the VPN" onclick={() => startVpn(vpn)}><Icon name="play" /></button>
            <button
              class="ghost square"
              title="Delete"
              aria-label="Delete"
              onclick={() => actions.remove(`VPN profile “${vpn.name}”.`, "delete_vpn", vpn.id)}><Icon name="trash" /></button
            >
          </li>
        {:else}
          <li class="none">No VPN profiles: right-click a folder or a session to assign one.</li>
        {/each}
      </ul>
    {/if}
    {#if app.vpnRuns.length}
      <div class="vpns">
        {#each app.vpnRuns as running (running.key)}
          <button class={["ghost", running.state]} title="Show the VPN client" onclick={() => (running.shown = true)}>
            VPN {running.name}{running.state === "failed" ? " ✖" : running.state === "up" ? " ✔" : " …"}
          </button>
        {/each}
      </div>
    {/if}
    <footer>
      <button
        class={["vault", { open: app.unlocked }]}
        title={app.unlocked ? "Lock the vault (Ctrl+Shift+L)" : "Unlock the vault"}
        onclick={() => (app.unlocked ? actions.lock() : actions.unlock())}
      >
        <Icon name={app.unlocked ? "unlock" : "lock"} size={14} />
        {app.unlocked ? "Unlocked" : "Locked"}
      </button>
      <span class="status" role="status" title={app.status}>{app.status}</span>
      {#if update}
        <button class="update" title="Version {update.version} is available" disabled={installing} onclick={getUpdate}>
          Update to v{update.version}
        </button>
      {:else}
        <small class="version">v{__APP_VERSION__}</small>
      {/if}
    </footer>
  </aside>

  <section>
    <nav>
      {#if app.sidebarHidden}
        <button
          class="ghost square"
          title="Show the list (Ctrl+Shift+B)"
          aria-label="Show the list"
          onclick={() => (app.sidebarHidden = false)}><Icon name="sidebar" /></button
        >
      {/if}
      {#each app.tabs as tab (tab.key)}
        {const live = $derived(tab.panes.some((p) => receiving().includes(p.key)))}
        <span
          class={["tab", { active: tab.key === app.active, live }]}
          style:--live={live ? liveColor() : null}
          title={live ? "In broadcast: what you type arrives here too" : null}
          data-tab={tab.key}
          role="presentation"
          draggable="true"
          ondragstart={(e) =>
            e.dataTransfer?.setData("application/x-pane", tab.panes.map((p) => p.key).join(","))}
          ondragover={(e) => e.dataTransfer?.types.includes("application/x-pane") && e.preventDefault()}
          ondrop={(e) => {
            e.preventDefault();
            for (const key of e.dataTransfer?.getData("application/x-pane").split(",") ?? [])
              movePane(Number(key), tab.key);
          }}
        >
          <button
            class="title"
            onclick={() => (app.active = tab.key)}
            ondblclick={() => renameTab(tab)}
            onauxclick={(e) => e.button === 1 && closeTab(tab.key)}
            oncontextmenu={(e) => {
              e.preventDefault();
              tabMenu = { tab, x: e.clientX, y: e.clientY };
            }}
          >
            {#if live}<Icon name="broadcast" size={14} />{/if}
            <span>{tabTitle(tab)}</span>
          </button>
          <button class="close" title="Close tab" aria-label="Close tab" onclick={() => closeTab(tab.key)}>
            <Icon name="close" size={14} />
          </button>
        </span>
      {/each}
      {#if app.tabs.length}
        <button
          class="ghost square"
          title="Duplicate the active session, or drag a pane here"
          aria-label="Duplicate"
          data-newtab
          onclick={() => duplicate()}
          ondragover={(e) => e.dataTransfer?.types.includes("application/x-pane") && e.preventDefault()}
          ondrop={(e) => {
            e.preventDefault();
            movePane(Number(e.dataTransfer?.getData("application/x-pane")), null);
          }}><Icon name="plus" /></button
        >
      {/if}
      <span class="spacer"></span>
      {#if app.tabs.length}
        <div class="segmented layouts" role="group" aria-label="Layout">
          {#each layouts as layout (layout.kind)}
            <button
              title="Arrange: {layout.label}"
              aria-label={layout.label}
              aria-pressed={activeTab()?.layout === layout.kind}
              onclick={() => arrange(layout.kind)}><Icon name={layout.icon} /></button
            >
          {/each}
        </div>
        <button class="ghost square" title="Gather all shells in a grid (Ctrl+Shift+A)" aria-label="Gather" onclick={gather}>
          <Icon name="gather" />
        </button>
        <button
          class={["square", app.live !== null ? "primary" : "ghost"]}
          title="Broadcast: type in one shell, it goes to all (Ctrl+Shift+M)"
          aria-label="Broadcast"
          aria-pressed={app.live !== null}
          onclick={toggleBroadcast}><Icon name="broadcast" /></button
        >
      {/if}
    </nav>
    <div class="content">
      <Workspace
        picked={current?.kind === "session" ? current.session : null}
        bind:this={workspace}
        {dark}
        covered={palette || barOpen !== null || menu !== null || tabMenu !== null || app.dialogs.length > 0 || app.vpnRuns.some((r) => r.shown)}
        onpalette={() => (palette = true)}
      />
    </div>
  </section>
</main>
</div>

{#if menu}
  <div class="context" style:left="{menu.x}px" style:top="{menu.y}px">
    <MenuList items={rowMenu(menu.row)} autofocus onclose={() => (menu = null)} />
  </div>
{/if}

{#if tabMenu}
  <div class="context" style:left="{tabMenu.x}px" style:top="{tabMenu.y}px">
    <MenuList items={tabMenuItems(tabMenu.tab)} autofocus onclose={() => (tabMenu = null)} />
  </div>
{/if}

{#if palette}<Palette {commands} onclose={() => (palette = false)} />{/if}

{#each app.vpnRuns as running (running.key)}
  <VpnRun run={running} {dark} />
{/each}

{#each app.dialogs as dialog (dialog)}
  {#if dialog.kind === "form"}
    <FormDialog {dialog} />
  {:else if dialog.kind === "generator"}
    <Generator onclose={() => closeDialog(dialog)} />
  {:else if dialog.kind === "health"}
    <HealthDialog title={dialog.title} hosts={dialog.hosts} onclose={() => closeDialog(dialog)} />
  {:else if dialog.kind === "batch"}
    <BatchDialog
      title={dialog.title}
      hosts={dialog.hosts}
      command={dialog.command}
      onclose={() => closeDialog(dialog)}
    />
  {:else if dialog.kind === "vpn"}
    <VpnDialog vpn={dialog.vpn} onclose={() => closeDialog(dialog)} />
  {:else if dialog.kind === "commands"}
    <CommandsDialog onclose={() => closeDialog(dialog)} />
  {:else if dialog.kind === "run"}
    <RunDialog
      sessionId={dialog.sessionId}
      title={dialog.title}
      command={dialog.command}
      onclose={() => closeDialog(dialog)}
    />
  {:else if dialog.kind === "check"}
    <CheckDialog from={dialog.from} to={dialog.to} ports={dialog.ports} onclose={() => closeDialog(dialog)} />
  {:else if dialog.kind === "files"}
    <FilesDialog sessionId={dialog.sessionId} title={dialog.title} onclose={() => closeDialog(dialog)} />
  {:else if dialog.kind === "help"}
    <HelpDialog onclose={() => closeDialog(dialog)} />
  {:else if dialog.kind === "keepass"}
    <KeePassDialog onclose={() => closeDialog(dialog)} />
  {:else if dialog.kind === "groups"}
    <GroupsDialog onclose={() => closeDialog(dialog)} />
  {:else}
    <ImportDialog onclose={() => closeDialog(dialog)} />
  {/if}
{/each}

<style>
  .vpns {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    padding: 4px 8px;
    border-top: 1px solid var(--border);
  }
  .vpns .up {
    color: var(--success);
  }
  .vpns .failed {
    color: var(--danger);
  }
  .window {
    height: 100vh;
    display: flex;
    flex-direction: column;
  }
  main {
    display: grid;
    grid-template-rows: minmax(0, 1fr);
    flex: 1;
    min-height: 0;
  }
  aside {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
    position: relative;
    background: var(--panel);
    border-right: 1px solid var(--border);
  }
  .sidebar-gutter {
    position: absolute;
    top: 0;
    bottom: 0;
    right: 0;
    width: 5px;
    cursor: var(--cursor-col-resize);
    z-index: 2;
  }
  .sidebar-gutter:hover {
    background: var(--accent);
  }
  header,
  footer,
  .bar,
  nav {
    display: flex;
    gap: 6px;
    padding: 6px 8px;
    align-items: center;
  }
  header {
    padding-top: 10px;
  }
  .segmented {
    display: flex;
    gap: 2px;
    padding: 2px;
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: 10px;
  }
  header .segmented {
    flex: 1;
  }
  .segmented button {
    flex: 1;
    min-height: 28px;
    border-color: transparent;
    background: transparent;
    color: var(--muted);
  }
  .segmented button[aria-pressed="true"] {
    background: var(--panel);
    border-color: var(--border);
    color: var(--text);
    font-weight: 600;
    box-shadow: 0 1px 3px rgb(0 0 0 / 0.12);
  }
  .search {
    flex: 1;
    display: flex;
    align-items: center;
    position: relative;
    color: var(--muted);
  }
  .search :global(svg) {
    position: absolute;
    left: 10px;
    pointer-events: none;
  }
  .search input {
    padding-left: 32px;
    color: var(--text);
    background: var(--bg);
    border-color: var(--border);
  }
  .tools {
    padding-top: 0;
    gap: 4px;
  }
  .new {
    flex: 1;
  }
  footer {
    border-top: 1px solid var(--border);
    min-height: 45px;
  }
  .vault {
    flex: none;
    min-height: 28px;
    padding: 2px 10px;
    border-radius: 999px;
    font-size: 0.85rem;
  }
  .vault.open {
    color: var(--success);
  }
  .version {
    color: var(--muted);
    flex: none;
  }
  .update {
    white-space: nowrap;
    color: var(--accent);
    border-color: var(--accent);
  }
  .status {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    color: var(--muted);
    font-size: 0.8rem;
    line-height: 1.25;
  }
  .spacer {
    flex: 1;
  }
  section {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }
  nav {
    border-bottom: 1px solid var(--border);
    background: var(--panel);
    min-height: 46px;
    overflow-x: auto;
    scrollbar-width: none;
    container-type: inline-size;
  }
  nav > :global(*) {
    flex-shrink: 0;
  }
  .layouts button {
    min-width: 32px;
    padding: 0;
  }
  /* With little room the layouts stay in the View menu. */
  @container (max-width: 560px) {
    .layouts {
      display: none;
    }
  }
  .tab {
    display: flex;
    align-items: center;
    white-space: nowrap;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    overflow: hidden;
    background: var(--bg);
  }
  .tab button {
    border: none;
    border-radius: 0;
    background: transparent;
    color: var(--muted);
    min-height: 30px;
  }
  .tab .title {
    max-width: 220px;
    padding-right: 6px;
  }
  .title span {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .tab .close {
    padding: 0 8px;
    opacity: 0.6;
  }
  .tab .close:hover {
    opacity: 1;
  }
  .tab.active {
    background: var(--selected);
    border-color: var(--accent);
  }
  .tab.active button {
    color: var(--text);
    font-weight: 600;
  }
  .content {
    flex: 1;
    min-height: 0;
    position: relative;
  }
  .profiles {
    flex: 1;
    overflow: auto;
    list-style: none;
    padding: 0 6px;
    margin: 0;
  }
  /* The VPN list follows the profiles instead of sharing the height with them. */
  .profiles:first-of-type {
    flex: 0 1 auto;
  }
  .profiles li {
    display: flex;
    align-items: center;
    gap: 2px;
    margin-bottom: 2px;
  }
  .profiles .none {
    padding: 12px 8px;
    color: var(--muted);
  }
  .grow {
    flex: 1;
    min-width: 0;
    justify-content: flex-start;
    text-align: left;
    padding: 6px 8px;
  }
  .avatar {
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    flex: none;
    border-radius: 50%;
    background: var(--selected);
    font-weight: 700;
  }
  .who {
    display: flex;
    flex-direction: column;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
  }
  .who small {
    color: var(--muted);
  }
  .context {
    position: fixed;
    z-index: 6;
  }
  /* The tabs holding a shell in broadcast. */
  .tab.live {
    background: var(--live);
    border-color: var(--live);
  }
  .tab.live button {
    color: var(--live-text);
    font-weight: 600;
  }
  .tab.live .close {
    opacity: 1;
  }
  /* The tab in view stays recognisable. */
  .tab.live.active {
    box-shadow: inset 0 -3px 0 var(--live-text);
  }
</style>
