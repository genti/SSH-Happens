<script lang="ts">
  // Output of a saved command run on a host, without opening a shell.
  import { onMount } from "svelte";
  import { openKeepass, unlock } from "./lib/actions";
  import { call, failure, type CommandOutput, type Id, type SavedCommand } from "./lib/api";
  import { app } from "./lib/store.svelte";
  import { reviewed } from "./lib/sync";

  let {
    sessionId,
    title,
    command,
    onclose,
  }: { sessionId: Id; title: string; command: SavedCommand; onclose: () => void } = $props();

  let busy = $state(true);
  let error = $state("");
  let result = $state<CommandOutput | null>(null);
  let closed = false;
  let ticket = 0;

  async function run(): Promise<void> {
    busy = true;
    error = "";
    result = null;
    ticket = Math.floor(Math.random() * 2 ** 48);
    let again = false;
    try {
      result = await call<CommandOutput>("run_command", { sessionId, commandId: command.id, attempt: ticket, quiet: false });
    } catch (e) {
      if (closed) return;
      const f = failure(e);
      again =
        (f.kind === "locked" && (await unlock())) ||
        (f.kind === "review" && (await reviewed(f.session!, f.message))) ||
        (f.kind === "keepass" && (await openKeepass(f.path!, f.keyfile)));
      if (!again) error = f.message;
    }
    if (again) return run();
    busy = false;
  }

  function close() {
    closed = true;
    if (busy) void call("cancel_connect", { attempt: ticket });
    onclose();
  }

  onMount(() => void run());
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && app.dialogs.at(-1)?.kind === "run" && close()} />

<div class="overlay" role="presentation">
  <div class="dialog run" role="dialog" aria-label="{command.name} on {title}">
    <h2>{command.name} <small>on {title}</small></h2>
    <code>{command.command}</code>
    <div aria-live="polite">
      {#if busy}<p class="muted">Running…</p>{/if}
      {#if error}<div class="error" role="alert">{error}</div>{/if}
      {#if result}
        <pre>{result.text || "(no output)"}</pre>
        {#if result.timed_out}
          <p class="warning">It had not finished after 60 seconds: the output up to then is shown.</p>
        {:else if result.status !== 0}
          <p class="warning">Ended with code {result.status ?? "unknown"}.</p>
        {/if}
        {#if result.truncated}<p class="warning">Output too long: only the first part is shown.</p>{/if}
      {/if}
    </div>
    <div class="actions">
      {#if result?.text}
        <button class="ghost" onclick={() => navigator.clipboard.writeText(result!.text)}>Copy result</button>
      {/if}
      <button onclick={close}>Close</button>
      <button class="primary" disabled={busy} onclick={run}>Run again</button>
    </div>
  </div>
</div>

<style>
  .run {
    width: min(900px, 96vw);
  }
  h2 small {
    color: var(--muted);
    font-weight: normal;
  }
  code {
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  pre {
    max-height: 55vh;
    overflow: auto;
    margin: 10px 0 0;
    padding: 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg);
    font-size: 0.85rem;
    user-select: text;
  }
  .muted {
    color: var(--muted);
  }
  .warning {
    color: var(--warning);
  }
</style>
