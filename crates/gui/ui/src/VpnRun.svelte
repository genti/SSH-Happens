<script lang="ts">
  // A VPN client in its own terminal. Hidden, not destroyed, once connected: closing it
  // would stop the client.
  import { Channel } from "@tauri-apps/api/core";
  import { FitAddon } from "@xterm/addon-fit";
  import { Terminal } from "@xterm/xterm";
  import { onMount, untrack } from "svelte";
  import { unlock } from "./lib/actions";
  import { call, failure, type Output } from "./lib/api";
  import { app, confirm as ask, endVpn, settleVpn, type VpnRun } from "./lib/store.svelte";
  import { terminalThemes } from "./lib/theme";

  let { run, dark }: { run: VpnRun; dark: boolean } = $props();

  let box: HTMLDivElement;
  let terminal: Terminal | undefined;
  let connection = $state<number | null>(null);
  let note = $state("");
  let input: Promise<unknown> = Promise.resolve();
  let gone = false;

  const covered = $derived(app.dialogs.length > 0);

  async function start(down: boolean) {
    if (!terminal) return;
    const output = new Channel<Output | ArrayBuffer>();
    let drawn = 0;
    let remote: number | null = null;
    const confirm = () => {
      if (remote === null || !drawn) return;
      void call("acknowledge", { id: remote, bytes: drawn });
      drawn = 0;
    };
    output.onmessage = (event) => {
      if (event instanceof ArrayBuffer) {
        terminal?.write(new Uint8Array(event), () => {
          drawn += event.byteLength;
          confirm();
        });
      } else if (event.type === "closed") ended(down, event.code ?? null);
    };
    try {
      const id = await call<number>("vpn_start", {
        vpnId: run.vpnId,
        down,
        cols: terminal.cols,
        rows: terminal.rows,
        output,
      });
      if (gone) return void call("disconnect", { id });
      connection = remote = id;
      confirm();
    } catch (e) {
      const f = failure(e);
      // The first time on this computer: the command may come from someone else's database.
      if (f.kind === "approve") {
        const text = `This computer has not run this command before:\n\n${f.message}\n\nRun it only if you know what it does.`;
        if (await ask("Run this command here?", text, "Run")) {
          await call("vpn_approve", { vpnId: run.vpnId, down, line: f.message });
          return start(down);
        }
      }
      note = f.kind === "approve" ? "Not run: the command was not accepted." : f.message;
      run.state = "failed";
    }
  }

  function ended(down: boolean, code: number | null) {
    connection = null;
    if (down && code === 0) return endVpn(run);
    if (code !== 0) {
      run.state = "failed";
      run.shown = true;
      note = `The client ended with an error${code === null ? "" : ` (code ${code})`}.`;
    } else if (run.down) {
      // Clients such as nmcli return once the connection is up.
      note = "Command finished.";
    } else {
      run.state = "failed";
      note = "The client closed: the VPN is not up.";
    }
  }

  function disconnect() {
    if (run.down && connection === null) {
      note = "Disconnecting…";
      void start(true);
    } else if (run.down) {
      note = "Wait for the running command to finish.";
    } else endVpn(run);
  }

  async function password() {
    if (connection === null) return;
    if (app.hasVault && !app.unlocked && !(await unlock())) return;
    try {
      await call("vpn_password", { id: connection });
      terminal?.focus();
    } catch (e) {
      note = failure(e).message;
    }
  }

  // Waiting for the hosts behind the VPN to answer.
  $effect(() => {
    if (run.sessionId === null || run.state !== "connecting") return;
    const sessionId = run.sessionId;
    let busy = false;
    const timer = setInterval(async () => {
      if (busy) return;
      busy = true;
      const up = await call<boolean>("vpn_reachable", { sessionId }).catch(() => false);
      busy = false;
      if (up && run.state === "connecting") settleVpn(run, true);
    }, 2000);
    return () => clearInterval(timer);
  });

  onMount(() => {
    const term = new Terminal({
      fontFamily: "'JetBrains Mono', 'Cascadia Mono', 'DejaVu Sans Mono', monospace",
      fontSize: 13,
      theme: terminalThemes[dark ? "dark" : "light"],
      cursorBlink: true,
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(box);
    term.onData((data) => {
      const id = connection;
      if (id !== null) input = input.then(() => call("send_input", { id, data })).catch(() => {});
    });
    term.onResize(({ cols, rows }) => {
      if (connection !== null) void call("resize", { id: connection, cols, rows });
    });
    terminal = term;
    const observer = new ResizeObserver(() => box.offsetWidth && box.offsetHeight && fit.fit());
    observer.observe(box);
    fit.fit();
    void untrack(() => start(false));
    return () => {
      gone = true;
      observer.disconnect();
      if (connection !== null) void call("disconnect", { id: connection });
      term.dispose();
    };
  });

  $effect(() => {
    if (run.shown && !covered) terminal?.focus();
  });
</script>

<div class="overlay" role="presentation" style:display={run.shown ? null : "none"}>
  <div class="dialog vpn" role="dialog" aria-label="VPN {run.name}">
    <h2>VPN {run.name}</h2>
    <p class="hint">
      {#if run.state === "connecting" && run.sessionId !== null}Answer the client below: as soon as the host replies, the session opens.{:else if run.state === "up"}The hosts are reachable.{:else}Answer the client's prompts here.{/if}
    </p>
    <div class="terminal" bind:this={box}></div>
    {#if note}<p role="status">{note}</p>{/if}
    <div class="actions">
      {#if run.hasPassword}
        <button
          disabled={connection === null}
          title="Press it only when the client asks for the VPN password, not the sudo one"
          onclick={password}>Send saved password</button
        >
      {/if}
      <span class="spacer"></span>
      {#if run.state === "connecting" && run.sessionId !== null}
        <button class="ghost" onclick={() => settleVpn(run, true)}>Open without waiting</button>
        <button onclick={() => endVpn(run)}>Cancel</button>
      {:else}
        <button onclick={disconnect}>{run.state === "failed" && !run.down ? "Close" : "Disconnect"}</button>
        <button class="primary" onclick={() => (run.shown = false)}>Hide</button>
      {/if}
    </div>
  </div>
</div>

<style>
  .vpn {
    width: min(760px, 94vw);
  }
  .terminal {
    height: min(320px, 45vh);
    padding: 4px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    overflow: hidden;
    user-select: text;
  }
  .hint {
    color: var(--muted);
  }
  .spacer {
    flex: 1;
  }
</style>
