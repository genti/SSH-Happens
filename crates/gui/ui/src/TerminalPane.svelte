<script lang="ts">
  import { Channel } from "@tauri-apps/api/core";
  import { FitAddon } from "@xterm/addon-fit";
  import { Terminal } from "@xterm/xterm";
  import { onMount } from "svelte";
  import { openKeepass, unlock } from "./lib/actions";
  import { reviewed } from "./lib/sync";
  import { call, failure, type Id, type Output } from "./lib/api";
  import { message, quickOf, type Status } from "./lib/store.svelte";
  import { terminalThemes } from "./lib/theme";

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
  } = $props();

  let host: HTMLDivElement;
  let terminal: Terminal | undefined = $state();
  let fit: FitAddon;
  let connection: number | null = null;
  let closed = $state(false);
  let attempt = 0;
  let typed = false;
  // Id of the connection being opened, to be able to give it up.
  let opening: number | null = null;
  // Keystrokes are sent one after the other, so they arrive in order.
  let input: Promise<unknown> = Promise.resolve();

  // Text from the network must not carry escape sequences in our own messages.
  const say = (text: string) =>
    // eslint-disable-next-line no-control-regex
    terminal?.write(`\r\n\x1b[33m${text.replace(/[\x00-\x09\x0b-\x1f\x7f]/g, "").replace(/\n/g, "\r\n")}\x1b[0m\r\n`);

  async function connect() {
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
      else {
        say(`Session closed${event.code ? ` (code ${event.code})` : ""}. Press Enter to reconnect.`);
        connection = null;
        closed = true;
        onstatus("closed");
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
      });
      if (mine !== attempt) await call("disconnect", { id });
      else {
        connection = id;
        remote = id;
        onstatus("open");
        confirm();
      }
    } catch (error) {
      if (mine !== attempt) return;
      const f = failure(error);
      if (f.kind === "locked" && (await unlock())) return connect();
      if (f.kind === "review" && (await reviewed(f.session!, f.message))) return connect();
      if (f.kind === "keepass" && (await openKeepass(f.path!, f.keyfile))) return connect();
      say(f.message);
      if (f.kind === "hostkey") message("SERVER IDENTITY HAS CHANGED", f.message, true);
      say("Press Enter to try again.");
      closed = true;
      onstatus("closed");
    }
  }

  async function disconnect() {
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
    term.open(host);
    term.onData((data) => {
      if (connection !== null) oninput(data);
      else if (closed && data === "\r") void connect();
    });
    // Selected text is what the middle button pastes, here and in other applications. Sent
    // once the mouse rests, not at every character of a drag.
    let selecting = 0;
    term.onSelectionChange(() => {
      clearTimeout(selecting);
      selecting = window.setTimeout(() => {
        const text = term.getSelection();
        if (text) void call("select_text", { text });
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
      void call<string | null>("selected_text").then((text) => {
        if (text && connection !== null) term.paste(text);
      });
    };
    for (const kind of ["mousedown", "mouseup", "auxclick"] as const) host.addEventListener(kind, middle, true);
    term.onResize(({ cols, rows }) => {
      if (connection !== null) void call("resize", { id: connection, cols, rows });
    });
    term.attachCustomKeyEventHandler((event) => {
      if (!event.ctrlKey || !event.shiftKey) return !(event.ctrlKey && event.key === "Tab");
      if (event.code === "KeyC" && event.type === "keydown")
        void navigator.clipboard.writeText(term.getSelection());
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
    if (visible && focused && !covered) terminal?.focus();
  });
</script>

<div class="host" bind:this={host}></div>

<style>
  .host {
    position: absolute;
    inset: 4px;
    overflow: hidden;
    user-select: text;
  }
</style>
