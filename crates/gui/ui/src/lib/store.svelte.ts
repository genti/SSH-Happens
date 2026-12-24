import type { News } from "./api";
// Shared state of the window.
import { closeQuestion } from "./closing";
import { call, failure, type Id, type Session, type Tree, type Quick, type SavedCommand, type SyncRoot } from "./api";
import { pool, type Target } from "./batch";
import { noVpns, vpnOf, type Vpn, type VpnEntry, type Vpns } from "./vpn";
import { ALL, colors, members, type Group } from "./broadcast";
import type { LayoutKind, Side, Sizes } from "./layout";

export interface Field {
  key: string;
  label: string;
  type: "text" | "password" | "number" | "select" | "checkbox" | "file" | "savefile" | "folder";
  options?: { value: string; label: string }[];
  visible?: (values: Values) => boolean;
}
export type Values = Record<string, string | boolean>;

export type Dialog =
  | {
      kind: "form";
      title: string;
      message?: string;
      danger?: boolean;
      fields: Field[];
      values: Values;
      ok: string;
      cancel: string | null;
      submit: (values: Values) => Promise<void> | void;
      dismiss: () => void;
      /** Id of the backend question this dialog answers. */
      question?: number;
    }
  | { kind: "generator" }
  | { kind: "import" }
  | { kind: "groups" }
  | { kind: "keepass" }
  | { kind: "help" }
  | { kind: "files"; sessionId: Id; title: string }
  | { kind: "check"; from: Id | null; to: string; ports: string }
  | { kind: "commands" }
  | { kind: "run"; sessionId: Id; title: string; command: SavedCommand }
  | { kind: "batch"; title: string; hosts: Target[]; command: SavedCommand }
  | { kind: "health"; title: string; hosts: Target[] }
  | { kind: "vpn"; vpn: Vpn | null };

/** A VPN client started from here. */
export interface VpnRun {
  key: number;
  vpnId: Id;
  name: string;
  /** Command that disconnects; empty when stopping the client is enough. */
  down: string;
  hasPassword: boolean;
  /** Session waiting for it, if it was started by opening one. */
  sessionId: Id | null;
  state: "connecting" | "up" | "failed";
  shown: boolean;
}

export interface Availability {
  address: string;
  state: "checking" | "up" | "down" | "unknown";
  detail: string;
  run: number;
}
let availabilityRun = 0;

export type Status = "connecting" | "open" | "closed";
export interface Pane {
  key: number;
  sessionId: Id;
  status: Status;
  /** RDP drawn in the pane, not by the external client. */
  desktop?: boolean;
}
export interface TabData {
  key: number;
  /** Set by the user; otherwise the title follows the panes. */
  name: string;
  layout: LayoutKind;
  sizes: Sizes | null;
  panes: Pane[];
  focused: number;
  /** Only the focused pane is shown. */
  zoomed: boolean;
}

const stored = (key: string, fallback: number) => Number(localStorage.getItem(key)) || fallback;

export const app = $state({
  tree: { folders: [], sessions: [], profiles: [] } as Tree,
  hasVault: false,
  unlocked: false,
  status: "",
  tabs: [] as TabData[],
  /** Connections typed on the spot, never saved. */
  quick: [] as Session[],
  shared: [] as SyncRoot[],
  commands: [] as SavedCommand[],
  vpns: noVpns() as Vpns,
  vpnRuns: [] as VpnRun[],
  /** Outcome of "Available", by session id. */
  availability: {} as Record<Id, Availability>,
  active: null as number | null,
  dialogs: [] as Dialog[],
  groups: [] as Group[],
  /** Group the composer writes to; 0 is every open shell. */
  target: 0,
  /** Group whose members all receive what is typed in one of them. */
  live: null as number | null,
  broadcast: false,
  fontSize: stored("font-size", 14),
  sidebar: stored("sidebar-width", 300),
  sidebarHidden: false,
  /** A shell whose connection breaks is opened again by itself. */
  autoReconnect: localStorage.getItem("auto-reconnect") !== "off",
  theme: localStorage.getItem("theme") ?? "system",
  checkUpdates: localStorage.getItem("check-updates") !== "off",
  /** Vulnerabilities on the home page; `list` is asked for once in each run. */
  news: localStorage.getItem("security-news") !== "off",
  newsList: null as News[] | null,
  newsError: "",
});

let nextKey = 1;

export function notify(text: string) {
  app.status = text;
}

export async function refresh() {
  app.tree = await call<Tree>("tree");
  app.shared = await call<SyncRoot[]>("sync_roots");
  app.commands = await call<SavedCommand[]>("saved_commands");
  app.vpns = (await call<Vpns | undefined>("vpns")) ?? noVpns();
  const vault = await call<{ has_vault: boolean; unlocked: boolean }>("vault_state");
  app.hasVault = vault.has_vault;
  app.unlocked = vault.unlocked;
}

export function closeDialog(dialog: Dialog) {
  app.dialogs = app.dialogs.filter((d) => d !== dialog);
}

export function form(options: {
  title: string;
  message?: string;
  danger?: boolean;
  fields?: Field[];
  values?: Values;
  ok?: string;
  cancel?: string | null;
  submit?: (values: Values) => Promise<void> | void;
  dismiss?: () => void;
  question?: number;
}) {
  app.dialogs.push({
    kind: "form",
    fields: [],
    values: {},
    ok: "OK",
    cancel: "Cancel",
    submit: () => {},
    dismiss: () => {},
    ...options,
  });
}

/** Port and ping tests from this computer (`from` null) or from an SSH session. */
export const openCheck = (from: Id | null = null, to = "", ports = "") =>
  app.dialogs.push({ kind: "check", from, to, ports });
export const manageCommands = () => app.dialogs.push({ kind: "commands" });
/** Runs a saved command on an SSH session, asking first when the command wants it. */
export async function runCommand(session: { id: Id; name: string }, command: SavedCommand) {
  const question = `“${command.command}” on ${session.name}.`;
  if (command.confirm && !(await confirm("Run the command?", question, "Run"))) return;
  app.dialogs.push({ kind: "run", sessionId: session.id, title: session.name, command });
}
/** Runs a saved command on many hosts. Always asks first: one click reaches them all. */
export async function runOnAll(title: string, hosts: Target[], command: SavedCommand) {
  const names = hosts.slice(0, 12).map((h) => h.name);
  if (hosts.length > names.length) names.push(`and ${hosts.length - names.length} more`);
  const question = `“${command.command}” on ${hosts.length} hosts:\n${names.join(", ")}`;
  if (await confirm("Run on all?", question, "Run on all")) app.dialogs.push({ kind: "batch", title, hosts, command });
}
export const showHealth = (title: string, hosts: Target[]) => app.dialogs.push({ kind: "health", title, hosts });
/** The result holds for the address it was asked of: a changed session loses its dot. */
export function availabilityOf(session: Session): Availability | undefined {
  const found = app.availability[session.id];
  return found?.address === `${session.host}:${session.port}` ? found : undefined;
}

export async function checkAvailable(sessions: Session[]) {
  // A newer run of the same session wins over a slower older one.
  const run = ++availabilityRun;
  for (const s of sessions)
    app.availability[s.id] = { address: `${s.host}:${s.port}`, state: "checking", detail: "checking", run };
  app.status = `Available: checking ${sessions.length} hosts…`;
  await pool(
    sessions,
    16,
    async (s) => {
      let state: Availability["state"] = "unknown";
      let detail: string;
      try {
        const found = await call<{ up: boolean; detail: string }>("available", { sessionId: s.id });
        state = found.up ? "up" : "down";
        detail = found.detail;
      } catch (e) {
        detail = failure(e).message;
      }
      const current = app.availability[s.id];
      if (current?.run === run) Object.assign(current, { state, detail });
    },
    () => false,
  );
  const states = sessions.map((s) => app.availability[s.id]?.state);
  const count = (state: string) => states.filter((s) => s === state).length;
  const unknown = count("unknown");
  app.status = `Available: ${count("up")} reachable, ${count("down")} not${unknown ? `, ${unknown} not checked` : ""}`;
}

export function openFiles(session: { id: Id; name: string }) {
  const open = () => app.dialogs.push({ kind: "files", sessionId: session.id, title: session.name });
  const stored = app.tree.sessions.find((s) => s.id === session.id);
  if (stored) withVpn(stored, open);
  else open();
}

export const message = (title: string, text: string, danger = false) =>
  form({ title, message: text, danger, cancel: null });

export const confirm = (title: string, text: string, ok = "Confirm") =>
  new Promise<boolean>((resolve) => {
    form({
      title,
      message: text,
      ok,
      submit: () => resolve(true),
      dismiss: () => resolve(false),
    });
  });

/** Asks a single value; `null` if dismissed. */
export const ask = (title: string, label: string, secret: boolean) =>
  new Promise<string | null>((resolve) => {
    form({
      title,
      fields: [{ key: "value", label, type: secret ? "password" : "text" }],
      values: { value: "" },
      submit: (v) => resolve(String(v.value)),
      dismiss: () => resolve(null),
    });
  });

let askUnlock: () => Promise<boolean> = async () => false;
/** How to offer unlocking when an operation finds the vault locked. */
export function onLocked(handler: () => Promise<boolean>) {
  askUnlock = handler;
}

/** Runs `action`; if the vault is locked, offers to unlock it and runs it again. */
export async function unlocking<T>(action: () => Promise<T>): Promise<T> {
  try {
    return await action();
  } catch (error) {
    if (failure(error).kind === "locked" && (await askUnlock())) return action();
    throw error;
  }
}

/** Runs a command; errors are shown to the user. */
export async function run(action: () => Promise<unknown>): Promise<boolean> {
  try {
    await unlocking(action);
    await refresh();
    return true;
  } catch (error) {
    message("Error", failure(error).message);
    return false;
  }
}

const newPane = (sessionId: Id, desktop?: boolean): Pane => ({
  key: nextKey++,
  sessionId,
  status: "connecting",
  desktop,
});

function newTab(panes: Pane[], layout: LayoutKind = "grid"): TabData {
  return { key: nextKey++, name: "", layout, sizes: null, panes, focused: 0, zoomed: false };
}

function addTab(tab: TabData) {
  app.tabs.push(tab);
  app.active = tab.key;
}

/** On Linux RDP is drawn in the pane; elsewhere that is still to be tried. */
export const DESKTOP_INSIDE = navigator.userAgent.includes("Linux");

const open = (session: Session, desktop: boolean) =>
  withVpn(session, () => addTab(newTab([newPane(session.id, desktop)])));

export const openSession = (session: Session) => open(session, DESKTOP_INSIDE && session.protocol === "rdp");

export const openDesktop = (session: Session) => open(session, true);

/** RDP with the client of the system, in its own window. */
export const openExternal = (session: Session) => open(session, false);

export const sessionOf = (pane: Pane) =>
  app.tree.sessions.find((s) => s.id === pane.sessionId) ??
  app.quick.find((s) => s.id === pane.sessionId);

/** Opens a connection that is not saved: it lives in memory, under a negative id. */
export function openQuick(target: Quick, desktop = false) {
  const port = target.port || (target.protocol === "ssh" ? 22 : 3389);
  const session: Session = {
    ...target,
    id: -(app.quick.length + 1),
    folder_id: null,
    name: target.host,
    port,
    credentials: "none",
    profile_id: null,
    identity: { username: target.username, domain: "", auth: "password", key_path: null },
    has_password: false,
    has_link: false,
    jump_id: null,
    forwards: "",
    tags: [],
    notes: "",
    favorite: false,
  };
  app.quick.push(session);
  addTab(newTab([newPane(session.id, desktop)]));
}

/** What the backend needs to know of a connection that is not in the database. */
export const quickOf = (sessionId: Id): Quick | null => {
  const s = app.quick.find((q) => q.id === sessionId);
  return s
    ? { protocol: s.protocol, host: s.host, port: s.port, username: s.identity.username }
    : null;
};

export function tabTitle(tab: TabData) {
  if (tab.name) return tab.name;
  const first = (tab.panes[0] && sessionOf(tab.panes[0])?.name) ?? "session";
  return tab.panes.length > 1 ? `${first} +${tab.panes.length - 1}` : first;
}

export const activeTab = () => app.tabs.find((t) => t.key === app.active) ?? null;

export const activePane = () => {
  const tab = activeTab();
  return tab?.panes[tab.focused] ?? null;
};

export const tabOf = (paneKey: number) => app.tabs.find((t) => t.panes.some((p) => p.key === paneKey));

/** A second connection to the same session, beside the focused one. */
export function split(layout: "columns" | "rows") {
  const tab = activeTab();
  if (!tab) return;
  const source = tab.panes[tab.focused] ?? tab.panes[0];
  tab.layout = layout;
  tab.zoomed = false;
  tab.panes.splice(tab.focused + 1, 0, newPane(source.sessionId, source.desktop));
  tab.focused += 1;
}

/** A second connection to the same session, in its own tab. */
export function duplicate(pane: Pane | null = activePane()) {
  if (pane) addTab(newTab([newPane(pane.sessionId, pane.desktop)]));
}

/** A second connection for every pane of a tab, laid out the same way. */
export function duplicateTab(tab: TabData | null = activeTab()) {
  if (!tab) return;
  addTab(newTab(tab.panes.map((p) => newPane(p.sessionId, p.desktop)), tab.layout));
}

/** Takes a pane out of its tab, without closing its connection. */
function detach(paneKey: number): Pane | null {
  const tab = tabOf(paneKey);
  if (!tab) return null;
  const index = tab.panes.findIndex((p) => p.key === paneKey);
  const [pane] = tab.panes.splice(index, 1);
  if (tab.focused >= index) tab.focused = Math.max(0, tab.focused - 1);
  tab.zoomed = false;
  if (!tab.panes.length) removeTab(tab.key);
  return pane;
}

export function closePane(paneKey: number) {
  detach(paneKey);
  for (const group of app.groups) group.members = group.members.filter((k) => k !== paneKey);
  stopIfEmpty();
}

/** Closing asked for by the user: an open session is logged out only after a yes. */
export async function askClose(paneKeys: number[]) {
  const panes = app.tabs.flatMap((t) => t.panes).filter((p) => paneKeys.includes(p.key));
  const open = panes.filter((p) => p.status === "open").map((p) => sessionOf(p)?.name ?? "?");
  const question = closeQuestion(open);
  if (question && !(await confirm("Close the session?", question, "Close"))) return;
  for (const key of paneKeys) closePane(key);
}

/** Exchanges the places of two panes of the same tab, or brings one beside another. */
export function placePane(paneKey: number, beside: number) {
  const from = tabOf(paneKey);
  const to = tabOf(beside);
  if (!from || !to || paneKey === beside) return;
  const at = to.panes.findIndex((p) => p.key === beside);
  if (from === to) {
    const own = from.panes.findIndex((p) => p.key === paneKey);
    [from.panes[own], from.panes[at]] = [from.panes[at], from.panes[own]];
    from.focused = at;
  } else {
    const pane = detach(paneKey);
    if (pane) to.panes.splice(at + 1, 0, pane);
    to.focused = at + 1;
    app.active = to.key;
  }
}

/**
 * Puts dragged panes on a side of another one; the tab turns into columns or rows to match.
 * In the middle they take its place.
 */
export function dropPanes(keys: number[], target: number, side: Side) {
  const to = tabOf(target);
  const moving = keys.filter((k) => tabOf(k));
  if (!to || !moving.length || moving.includes(target)) return;
  if (side === "center") return placePane(moving[0], target);
  const panes = moving.flatMap((k) => detach(k) ?? []);
  const before = side === "left" || side === "top";
  const at = to.panes.findIndex((p) => p.key === target) + (before ? 0 : 1);
  to.panes.splice(at, 0, ...panes);
  to.layout = side === "left" || side === "right" ? "columns" : "rows";
  to.sizes = null;
  to.zoomed = false;
  to.focused = at;
  app.active = to.key;
}

/** Moves a pane to another tab, or to a new one when `tabKey` is `null`. */
export function movePane(paneKey: number, tabKey: number | null) {
  const from = tabOf(paneKey);
  if (!from || from.key === tabKey || (tabKey === null && from.panes.length === 1)) return;
  const pane = detach(paneKey);
  if (!pane) return;
  const to = app.tabs.find((t) => t.key === tabKey);
  if (!to) return addTab(newTab([pane]));
  to.panes.push(pane);
  to.focused = to.panes.length - 1;
  to.zoomed = false;
  app.active = to.key;
}

/** Every open pane in one grid. */
export function gather() {
  const panes = app.tabs.flatMap((t) => t.panes);
  if (app.tabs.length < 2) return;
  app.tabs = [];
  addTab(newTab(panes));
}

export function arrange(layout: LayoutKind) {
  const tab = activeTab();
  if (tab) Object.assign(tab, { layout, sizes: null, zoomed: false });
}

export function zoom() {
  const tab = activeTab();
  if (tab) tab.zoomed = !tab.zoomed && tab.panes.length > 1;
}

export function focusNext(step: number) {
  const tab = activeTab();
  if (tab) tab.focused = (tab.focused + step + tab.panes.length) % tab.panes.length;
}

function removeTab(key: number) {
  const index = app.tabs.findIndex((t) => t.key === key);
  if (index < 0) return;
  app.tabs.splice(index, 1);
  if (app.active === key) app.active = app.tabs[Math.max(0, index - 1)]?.key ?? null;
}

export function closeTab(key: number) {
  const tab = app.tabs.find((t) => t.key === key);
  void askClose((tab?.panes ?? []).map((pane) => pane.key));
}

export function cycleTab(step: number) {
  if (!app.tabs.length) return;
  const index = app.tabs.findIndex((t) => t.key === app.active);
  app.active = app.tabs[(index + step + app.tabs.length) % app.tabs.length].key;
}

/** Keys of the panes running a shell, in the order of the tabs. */
export const shells = () =>
  app.tabs.flatMap((t) => t.panes.filter((p) => sessionOf(p)?.protocol === "ssh").map((p) => p.key));

export function addGroup(): Group {
  const id = nextKey++;
  const color = colors[app.groups.length % colors.length];
  app.groups.push({ id, name: `Group ${app.groups.length + 1}`, color, members: [] });
  return app.groups[app.groups.length - 1];
}

export function removeGroup(id: number) {
  app.groups = app.groups.filter((g) => g.id !== id);
  if (app.target === id) app.target = 0;
  if (app.live === id) app.live = null;
}

export function toggleMember(group: Group, paneKey: number) {
  group.members = group.members.includes(paneKey)
    ? group.members.filter((k) => k !== paneKey)
    : [...group.members, paneKey];
}

export function showBroadcast(show = !app.broadcast) {
  app.broadcast = show;
}

/** Shells that currently receive each other's typing. */
export const receiving = () => (app.live === null ? [] : members(app.groups, app.live, shells()));

/** Colour of the running broadcast. */
export const liveColor = () =>
  app.live === null
    ? null
    : app.live === ALL
      ? colors[0]
      : (app.groups.find((g) => g.id === app.live)?.color ?? null);

/** From now on, what is typed in a member of the group reaches all of its members. */
export function startBroadcast(id: number) {
  app.live = id;
  app.target = id;
}

export function stopBroadcast() {
  app.live = null;
}

function stopIfEmpty() {
  if (app.live !== null && !receiving().length) stopBroadcast();
}

/** The group made of the shells picked one by one. */
function selection(keys: number[]) {
  let group = app.groups.find((g) => g.selection);
  if (!group) {
    group = addGroup();
    group.name = "Selection";
    group.selection = true;
    group.color = colors[0];
  }
  group.members = keys;
  startBroadcast(group.id);
}

/** Puts a shell in the broadcast, or takes it out, starting one if there is none. */
export function toggleReceiver(paneKey: number) {
  if (app.live === null) return selection([paneKey]);
  if (app.live === ALL) return selection(shells().filter((k) => k !== paneKey));
  const group = app.groups.find((g) => g.id === app.live);
  if (group) toggleMember(group, paneKey);
  stopIfEmpty();
}

/** Stops, or starts with the chosen group or else with the shells of the tab in view. */
export function toggleBroadcast() {
  if (app.live !== null) return stopBroadcast();
  if (app.target !== ALL && members(app.groups, app.target, shells()).length > 1)
    return startBroadcast(app.target);
  const visible = (activeTab()?.panes ?? []).map((p) => p.key).filter((k) => shells().includes(k));
  if (visible.length > 1) return selection(visible);
  app.status = "Use the Broadcast button in the pane titles to choose the shells to type in together";
}

export function zoomFont(step: number) {
  app.fontSize = step ? Math.min(28, Math.max(9, app.fontSize + step)) : 14;
  localStorage.setItem("font-size", String(app.fontSize));
}

/** Who is waiting for each VPN run to end its connection. */
// Bookkeeping only: nothing is drawn from it.
// eslint-disable-next-line svelte/prefer-svelte-reactivity
const vpnWaiters = new Map<number, ((ok: boolean) => void)[]>();
/** One question per VPN, even when many of its sessions are opened together. */
// Bookkeeping only: nothing is drawn from it.
// eslint-disable-next-line svelte/prefer-svelte-reactivity
const vpnAsked = new Map<Id, Promise<boolean>>();

/** Opens at once, unless the session has a VPN: then first makes sure it is reachable. */
function withVpn(session: Session, open: () => void) {
  const vpn = vpnOf(app.vpns, app.tree.folders, session);
  if (!vpn) return void open();
  void ensureVpn(vpn, session).then((ok) => ok && open());
}

async function ensureVpn(vpn: VpnEntry, session: Session): Promise<boolean> {
  if (await call<boolean>("vpn_reachable", { sessionId: session.id }).catch(() => false)) return true;
  const running = app.vpnRuns.find((r) => r.vpnId === vpn.id && r.state !== "failed");
  if (running) {
    running.shown = true;
    running.sessionId = session.id;
    running.state = "connecting";
    return waitFor(running);
  }
  let asked = vpnAsked.get(vpn.id);
  if (!asked) {
    const question = `${session.name} does not reply and uses the VPN “${vpn.name}”. To start it, this will run: ${vpn.commands.up}`;
    asked = confirm("Start the VPN?", question, "Start VPN").then((yes) => yes && waitFor(startVpn(vpn, session.id)));
    vpnAsked.set(vpn.id, asked);
    void asked.finally(() => vpnAsked.delete(vpn.id));
  }
  return asked;
}

const waitFor = (run: VpnRun) =>
  new Promise<boolean>((resolve) => vpnWaiters.set(run.key, [...(vpnWaiters.get(run.key) ?? []), resolve]));

export function startVpn(vpn: VpnEntry, sessionId: Id | null = null): VpnRun {
  // A new start replaces what is left of the previous one.
  for (const old of app.vpnRuns.filter((r) => r.vpnId === vpn.id)) endVpn(old);
  app.vpnRuns.push({
    key: nextKey++,
    vpnId: vpn.id,
    name: vpn.name,
    down: vpn.commands.down,
    hasPassword: vpn.profile_id !== null,
    sessionId,
    state: "connecting",
    shown: true,
  });
  return app.vpnRuns[app.vpnRuns.length - 1];
}

/** The hosts answer (or the user goes ahead): whoever waited can connect. */
export function settleVpn(run: VpnRun, ok: boolean) {
  if (ok) {
    run.state = "up";
    run.shown = false;
  }
  for (const resolve of vpnWaiters.get(run.key) ?? []) resolve(ok);
  vpnWaiters.delete(run.key);
}

/** Forgets a run; its terminal goes away, which stops the client. */
export function endVpn(run: VpnRun) {
  settleVpn(run, false);
  app.vpnRuns = app.vpnRuns.filter((r) => r.key !== run.key);
}

/** The choices kept by the web view, from Settings. */
export function prefer(choice: { theme: string; autoReconnect: boolean; checkUpdates: boolean; news: boolean }) {
  Object.assign(app, choice);
  localStorage.setItem("theme", choice.theme);
  localStorage.setItem("auto-reconnect", choice.autoReconnect ? "on" : "off");
  localStorage.setItem("check-updates", choice.checkUpdates ? "on" : "off");
  localStorage.setItem("security-news", choice.news ? "on" : "off");
}

let askingNews = false;

export async function loadNews(again = false) {
  if (askingNews || (app.newsList && !again)) return;
  askingNews = true;
  app.newsError = "";
  try {
    app.newsList = await call<News[]>("security_news");
  } catch (e) {
    app.newsError = failure(e).message;
  }
  askingNews = false;
}
