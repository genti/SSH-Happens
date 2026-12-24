<script lang="ts">
  // One saved command on the hosts of a folder, with one outcome per host.
  import { onMount } from "svelte";
  import { unlock } from "./lib/actions";
  import { call, failure, type CommandOutput, type SavedCommand } from "./lib/api";
  import { body, grouped, pool, report, status, succeeded, summary, type Result, type Target } from "./lib/batch";
  import { app } from "./lib/store.svelte";

  let { title, hosts, command, onclose }: { title: string; hosts: Target[]; command: SavedCommand; onclose: () => void } =
    $props();

  const AT_ONCE = 6;
  // svelte-ignore state_referenced_locally
  let results = $state<Result[]>(hosts.map((h) => ({ ...h, outcome: { state: "waiting" } })));
  let group = $state(false);
  let problems = $state(false);
  let stopped = $state(false);
  let running = $state(false);
  let closed = false;

  const totals = $derived(summary(results));
  const shown = $derived(
    problems ? results.filter((r) => !succeeded(r.outcome) && r.outcome.state !== "waiting") : results,
  );
  const groups = $derived(grouped(shown));
  const firstLine = (r: Result) => body(r.outcome).split("\n")[0];

  async function run(one: Result) {
    one.outcome = { state: "running" };
    try {
      const output = await call<CommandOutput>("run_command", {
        sessionId: one.id,
        commandId: command.id,
        attempt: 0,
        quiet: true,
      });
      one.outcome = { state: "done", output };
    } catch (e) {
      one.outcome = { state: "error", message: failure(e).message };
    }
  }

  async function start(targets: Result[]) {
    running = true;
    stopped = false;
    // Saved passwords are needed, and nothing can be asked once the hosts are being reached.
    if (app.hasVault && !app.unlocked) await unlock();
    await pool(targets, AT_ONCE, run, () => stopped || closed);
    running = false;
  }

  function close() {
    closed = true;
    onclose();
  }

  onMount(() => void start(results));
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && app.dialogs.at(-1)?.kind === "batch" && close()} />

<div class="overlay" role="presentation">
  <div class="dialog batch" role="dialog" aria-label="{command.name} on {title}">
    <h2>{command.name} <small>on {title}</small></h2>
    <code>{command.command}</code>
    <div class="totals" role="status">
      <span class="ok">✔ {totals.ok} succeeded</span>
      <span class={{ bad: totals.failed > 0 }}>✖ {totals.failed} with problems</span>
      {#if totals.pending}<span class="muted">{totals.pending} {running ? "running" : "not run"}</span>{/if}
      <span class="spacer"></span>
      <label><input type="checkbox" bind:checked={problems} /> Problems only</label>
      <label><input type="checkbox" bind:checked={group} /> Group identical</label>
    </div>

    <div class="list">
      {#if group}
        {#each groups as found (found.status + found.body)}
          <section class={found.ok ? "ok-row" : "bad-row"}>
            <header><strong>{found.names.length} host · {found.status}</strong> {found.names.join(", ")}</header>
            <pre>{found.body}</pre>
          </section>
        {/each}
      {:else}
        {#each shown as result (result.id)}
          {const ok = $derived(succeeded(result.outcome))}
          {const ended = $derived(result.outcome.state === "done" || result.outcome.state === "error")}
          <details class={ended ? (ok ? "ok-row" : "bad-row") : ""} open={ended && !ok}>
            <summary>
              <span class="mark">{ended ? (ok ? "✔" : "✖") : "…"}</span>
              <strong>{result.name}</strong>
              <small>{result.host}</small>
              <span class="first">{firstLine(result)}</span>
              <span class="state">{status(result.outcome)}</span>
            </summary>
            {#if ended}<pre>{body(result.outcome)}</pre>{/if}
          </details>
        {/each}
      {/if}
      {#if problems && !shown.length}<p class="muted">No problems.</p>{/if}
    </div>

    <div class="actions">
      <button class="ghost" onclick={() => navigator.clipboard.writeText(report(command.command, results))}>
        Copy result
      </button>
      {#if running}
        <button title="No more hosts are started; those running will finish" onclick={() => (stopped = true)}>Stop</button>
      {:else if totals.failed || totals.pending}
        <button onclick={() => start(results.filter((r) => !succeeded(r.outcome)))}>Retry the failed ones</button>
      {/if}
      <button class="primary" onclick={close}>Close</button>
    </div>
  </div>
</div>

<style>
  .batch {
    width: min(1000px, 96vw);
  }
  h2 small {
    color: var(--muted);
    font-weight: normal;
  }
  code {
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .totals {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 14px;
    margin: 12px 0 8px;
    font-weight: 600;
  }
  .totals label {
    display: flex;
    align-items: center;
    gap: 6px;
    font-weight: normal;
  }
  .spacer {
    flex: 1;
  }
  .ok {
    color: var(--success);
  }
  .bad {
    color: var(--danger);
  }
  .muted {
    color: var(--muted);
  }
  .list {
    max-height: 55vh;
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  details,
  section {
    flex: none;
    border: 1px solid var(--border);
    border-left: 4px solid var(--border);
    border-radius: var(--radius);
  }
  .ok-row {
    border-left-color: var(--success);
  }
  .bad-row {
    border-left-color: var(--danger);
  }
  summary,
  section header {
    display: flex;
    align-items: baseline;
    gap: 10px;
    padding: 8px 10px;
  }
  /* The same columns on every row, whatever the length of names and addresses. */
  summary {
    display: grid;
    grid-template-columns: 14px 11em 10em minmax(0, 1fr) 11em;
    white-space: nowrap;
  }
  summary > * {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .state {
    text-align: right;
  }
  @media (max-width: 720px) {
    summary {
      grid-template-columns: 14px minmax(0, 1fr) 0 minmax(0, 1fr) 7em;
    }
  }
  section header {
    flex-wrap: wrap;
  }
  .mark {
    width: 14px;
    flex: none;
  }
  .ok-row .mark {
    color: var(--success);
  }
  .bad-row .mark,
  .bad-row .state {
    color: var(--danger);
  }
  summary small,
  .first,
  .state {
    color: var(--muted);
  }
  .first {
    font-family: monospace;
  }
  pre {
    margin: 0;
    padding: 10px 12px;
    border-top: 1px solid var(--border);
    background: var(--bg);
    overflow: auto;
    max-height: 30vh;
    font-size: 0.85rem;
    user-select: text;
  }
</style>
