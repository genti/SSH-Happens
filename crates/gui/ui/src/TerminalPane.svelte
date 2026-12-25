<script lang="ts">
  import { Channel } from "@tauri-apps/api/core";
  import { FitAddon } from "@xterm/addon-fit";
  import { SearchAddon } from "@xterm/addon-search";
  import { Terminal } from "@xterm/xterm";
  import { onMount, tick } from "svelte";
  import { openKeepass, unlock } from "./lib/actions";
  import type { MenuItem } from "./lib/menu";
  import { waitBefore, worthRetrying } from "./lib/reconnect";
  import { reviewed } from "./lib/sync";
  import { call, failure, type Id, type Output } from "./lib/api";
  import { app, message, quickOf, type Status } from "./lib/store.svelte";
  import { terminalThemes } from "./lib/theme";
  import MenuList from "./MenuList.svelte";

  let {
    sessionId,
    visible,
    focused,
    covered,
    dark,
    fontSize,
    onstatus,
    oninput,
    onended,
    actions = [],
  }: {
    sessionId: Id;
    visible: boolean;
    focused: boolean;
    /** A dialog or menu is over the terminal. */
    covered: boolean;
    dark: boolean;
    fontSize: number;
    onstatus: (status: Status) => void;
    /** What is typed here; who receives it is decided outside. */
    oninput: (data: string) => void;
    /** The other side ended the session; `typed` if anything had been sent to it. */
    onended: (code: number | null, typed: boolean) => void;
    /** Entries of the right-click menu that concern the pane. */
    actions?: MenuItem[];
  } = $props();

  let menu = $state<{ x: number; y: number; selection: string } | null>(null);
  let menuBox: HTMLDivElement | undefined = $state();

  function paste(text: string | null) {
    if (text && connection !== null) terminal?.paste(text);
  }

  const entries = (selection: string): MenuItem[] => [
    {
      label: "Copy",
      keys: "Ctrl+Shift+C",
      disabled: !selection,
      run: () => navigator.clipboard.writeText(selection),
    },
    {
      label: "Paste",
      keys: "Ctrl+Shift+V",
      run: () => call<string | null>("clipboard_text").then(paste, (e: unknown) => say(String(e))),
    },
    "separator",
    { label: "Search…", keys: "Ctrl+Shift+S", run: search },
    ...actions,
  ];

  function closeMenu() {
    menu = null;
    terminal?.focus();
  }

  /** A program that follows the mouse keeps the right button too, unless Shift is held. */
  function openMenu(event: MouseEvent) {
    if (!terminal || (terminal.modes.mouseTrackingMode !== "none" && !event.shiftKey)) return;
    event.preventDefault();
    menu = { x: event.clientX, y: event.clientY, selection: terminal.getSelection() };
  }

  let host: HTMLDivElement;
  let terminal: Terminal | undefined = $state();
  let fit: FitAddon;
  let connection: number | null = null;
  let closed = $state(false);
  let attempt = 0;
  let typed = false;
  // Tries made since the connection was lost, and the wait before the next one.
  let tries = 0;
  let retry: number | undefined;
  // Id of the connection being opened, to be able to give it up.
  let opening: number | null = null;
  // Keystrokes are sent one after the other, so they arrive in order.
  let input: Promise<unknown> = Promise.resolve();

  // Text from the network must not carry escape sequences in our own messages.
  const say = (text: string) =>
    // eslint-disable-next-line no-control-regex
    terminal?.write(`\r\n\x1b[33m${text.replace(/[\x00-\x09\x0b-\x1f\x7f]/g, "").replace(/\n/g, "\r\n")}\x1b[0m\r\n`);

  function stopRetrying() {
    clearTimeout(retry);
    retry = undefined;
    tries = 0;
  }

  /** `false` when it is left to the user. */
  function retryLater(): boolean {
    const seconds = app.autoReconnect ? waitBefore(tries) : null;
    if (seconds === null) return false;
    tries++;
    say(`Reconnecting in ${seconds} s… (Enter: now, Esc: stop)`);
    retry = window.setTimeout(() => void connect(true), seconds * 1000);
    return true;
  }

  /** `unattended` for the tries made by itself, which must not put questions on screen. */
  async function connect(unattended = false): Promise<void> {
    clearTimeout(retry);
    retry = undefined;
    if (!terminal) return;
    closed = false;
    typed = false;
    onstatus("connecting");
    const mine = ++attempt;
    const ticket = Math.floor(Math.random() * 2 ** 48);
    const output = new Channel<Output | ArrayBuffer>();
    // Output can arrive before `connect` returns the id to confirm it with.
    let drawn = 0;
    let remote: number | null = null;
    let lost = false;
    const confirm = () => {
      if (remote === null || !drawn) return;
      void call("acknowledge", { id: remote, bytes: drawn });
      drawn = 0;
    };
    output.onmessage = (event) => {
      if (mine !== attempt) return;
      if (event instanceof ArrayBuffer) {
        const bytes = event.byteLength;
        terminal?.write(new Uint8Array(event), () => {
          drawn += bytes;
          confirm();
        });
      } else if (event.type === "notice") say(event.text);
      else if (event.type === "lost") lost = true;
      else {
        connection = null;
        closed = true;
        onstatus("closed");
        if (lost) say("Connection lost.");
        if (!lost || !retryLater())
          say(`Session closed${event.code ? ` (code ${event.code})` : ""}. Press Enter to reconnect.`);
        onended(event.code ?? null, typed);
      }
    };
    say("Connecting…");
    opening = ticket;
    try {
      const id = await call<number>("connect", {
        sessionId,
        quick: quickOf(sessionId),
        attempt: ticket,
        cols: terminal.cols,
        rows: terminal.rows,
        output,
        unattended,
      });
      if (mine !== attempt) await call("disconnect", { id });
      else {
        connection = id;
        remote = id;
        tries = 0;
        onstatus("open");
        confirm();
      }
    } catch (error) {
      if (mine !== attempt) return;
      const f = failure(error);
      // Trying by itself, nothing is asked of a user who may be away.
      if (!unattended) {
        if (f.kind === "locked" && (await unlock())) return connect();
        if (f.kind === "review" && (await reviewed(f.session!, f.message))) return connect();
        if (f.kind === "keepass" && (await openKeepass(f.path!, f.keyfile))) return connect();
      }
      say(f.message);
      if (f.kind === "hostkey") message("SERVER IDENTITY HAS CHANGED", f.message, true);
      closed = true;
      onstatus("closed");
      if (tries && worthRetrying(f.kind) && retryLater()) return;
      stopRetrying();
      say(unattended && f.kind === "cancelled" ? "It needs a password: press Enter." : "Press Enter to try again.");
    }
  }

  async function disconnect() {
    stopRetrying();
    attempt++;
    if (opening !== null) void call("cancel_connect", { attempt: opening });
    opening = null;
    const id = connection;
    connection = null;
    if (id !== null) await call("disconnect", { id });
  }

  /** Sends input to this shell; `false` if it is not connected. */
  export function send(data: string): boolean {
    const id = connection;
    if (id === null) return false;
    typed = true;
    input = input.then(() => call("send_input", { id, data })).catch(() => {});
    return true;
  }

  export async function reconnect() {
    await disconnect();
    await connect();
  }

  const finder = new SearchAddon();
  let searching = $state(false);
  let needle = $state("");
  let missing = $state(false);
  let needleBox: HTMLInputElement | undefined = $state();

  export async function search() {
    searching = true;
    await tick();
    needleBox?.select();
  }

  /** Towards older lines unless `forward`: what is looked for is usually above. */
  function find(forward = false, typing = false) {
    missing = needle !== "" && !(forward
      ? finder.findNext(needle)
      : finder.findPrevious(needle, { incremental: typing }));
  }

  function stopSearch() {
    searching = false;
    missing = false;
    terminal?.clearSelection();
    terminal?.focus();
  }

  function searchKey(event: KeyboardEvent) {
    if (event.key === "Escape") stopSearch();
    else if (event.key === "Enter") find(event.shiftKey);
    else return;
    event.preventDefault();
  }

  function refit() {
    if (host.offsetWidth && host.offsetHeight) fit.fit();
  }

  onMount(() => {
    const term = new Terminal({
      fontFamily: "'JetBrains Mono', 'Cascadia Mono', 'DejaVu Sans Mono', monospace",
      fontSize,
      // Text stays legible whatever colours the remote program picks.
      minimumContrastRatio: 4.5,
      scrollback: 10000,
      cursorBlink: true,
    });
    fit = new FitAddon();
    term.loadAddon(fit);
    term.loadAddon(finder);
    term.open(host);
    term.onData((data) => {
      if (tries && connection === null && data === "\x1b") {
        void disconnect();
        closed = true;
        onstatus("closed");
        say("Stopped. Press Enter to reconnect.");
      } else if (connection !== null) oninput(data);
      else if (closed && data === "\r") void connect();
    });
    // Selected text is what the middle button pastes, here and in other applications. Sent
    // once the mouse rests, not at every character of a drag.
    let selecting = 0;
    term.onSelectionChange(() => {
      clearTimeout(selecting);
      selecting = window.setTimeout(() => {
        const text = term.getSelection();
        // A match found by searching is not something the user selected.
        if (text && !searching) void call("select_text", { text });
      }, 150);
    });
    // The middle button pastes the selection. A program that follows the mouse (vim, tmux)
    // gets the click instead, unless Shift is held. Taken on the way down, so that neither
    // xterm nor the web view pastes a second time.
    const middle = (event: MouseEvent) => {
      if (event.button !== 1 || (term.modes.mouseTrackingMode !== "none" && !event.shiftKey)) return;
      event.preventDefault();
      event.stopPropagation();
      if (event.type !== "mouseup") return;
      term.focus();
      void call<string | null>("selected_text").then(paste);
    };
    for (const kind of ["mousedown", "mouseup", "auxclick"] as const) host.addEventListener(kind, middle, true);
    host.addEventListener("contextmenu", openMenu);
    term.onResize(({ cols, rows }) => {
      if (connection !== null) void call("resize", { id: connection, cols, rows });
    });
    term.attachCustomKeyEventHandler((event) => {
      if (!event.ctrlKey || !event.shiftKey) return !(event.ctrlKey && event.key === "Tab");
      if (event.code === "KeyC" && event.type === "keydown")
        void navigator.clipboard.writeText(term.getSelection());
      if (event.code === "KeyS" && event.type === "keydown") {
        event.preventDefault();
        void search();
      }
      // Other Ctrl+Shift combinations are application shortcuts (paste stays native).
      return false;
    });
    terminal = term;
    const observer = new ResizeObserver(refit);
    observer.observe(host);
    refit();
    void connect();
    return () => {
      observer.disconnect();
      void disconnect();
      term.dispose();
    };
  });

  $effect(() => {
    if (terminal) terminal.options.theme = terminalThemes[dark ? "dark" : "light"];
  });
  $effect(() => {
    if (!terminal || terminal.options.fontSize === fontSize) return;
    terminal.options.fontSize = fontSize;
    refit();
  });
  $effect(() => {
    // Also gives the keyboard back when a dialog closes.
    if (visible && focused && !covered && !searching) terminal?.focus();
  });
</script>

<svelte:window onpointerdown={(e) => menu && !menuBox?.contains(e.target as Node) && (menu = null)} />

<div class="host" bind:this={host}></div>
{#if menu}
  <div class="context" bind:this={menuBox} style:left="{menu.x}px" style:top="{menu.y}px">
    <MenuList items={entries(menu.selection)} autofocus onclose={closeMenu} />
  </div>
{/if}
{#if searching}
  <div class="search" role="search">
    <input
      bind:this={needleBox}
      bind:value={needle}
      class={{ missing }}
      aria-label="Search in the terminal"
      placeholder="Search"
      spellcheck="false"
      oninput={() => find(false, true)}
      onkeydown={searchKey}
    />
    <button title="Older (Enter)" aria-label="Older (Enter)" onclick={() => find()}>↑</button>
    <button title="Newer (Shift+Enter)" aria-label="Newer (Shift+Enter)" onclick={() => find(true)}>↓</button>
    <button title="Close (Esc)" aria-label="Close search (Esc)" onclick={stopSearch}>×</button>
  </div>
{/if}

<style>
  .host {
    position: absolute;
    inset: 4px;
    overflow: hidden;
    user-select: text;
  }
  .context {
    position: fixed;
    z-index: 20;
  }
  .search {
    position: absolute;
    top: 6px;
    right: 18px;
    z-index: 10;
    display: flex;
    gap: 4px;
    padding: 4px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--panel);
  }
  .search input {
    width: 200px;
  }
  .search input.missing {
    border-color: var(--danger);
  }
</style>
