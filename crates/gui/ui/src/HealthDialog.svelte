<script lang="ts">
  // Disk, memory, load and pending updates of the hosts of a folder, side by side.
  import { onMount } from "svelte";
  import { unlock } from "./lib/actions";
  import { call, failure, type CommandOutput } from "./lib/api";
  import { pool, type Target } from "./lib/batch";
  import { duration, parseHealth, warnings, type Health } from "./lib/health";
  import { app } from "./lib/store.svelte";

  let { title, hosts, onclose }: { title: string; hosts: Target[]; onclose: () => void } = $props();

  const AT_ONCE = 6;
  type Row = Target & { busy: boolean; health?: Health; error?: string };
  // svelte-ignore state_referenced_locally
  let rows = $state<Row[]>(hosts.map((h) => ({ ...h, busy: true })));
  let running = $state(false);
  let closed = false;

  async function ask(row: Row) {
    row.busy = true;
    row.error = undefined;
    row.health = undefined;
    try {
      const output = await call<CommandOutput>("host_health", { sessionId: row.id });
      const health = parseHealth(output.text);
      // A device that is not a Linux shell answers something else.
      if (Object.keys(health).length > 1) row.health = health;
      else row.error = output.timed_out ? "did not finish in time" : "not a Linux shell";
    } catch (e) {
      row.error = failure(e).message;
    }
    row.busy = false;
  }

  async function start() {
    running = true;
    // Saved passwords are needed, and nothing can be asked once the hosts are being reached.
    if (app.hasVault && !app.unlocked) await unlock();
    await pool(rows, AT_ONCE, ask, () => closed);
    running = false;
  }

  function close() {
    closed = true;
    onclose();
  }

  const show = (value: number | undefined, unit = "") => (value === undefined ? "—" : `${value}${unit}`);

  onMount(() => void start());
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && app.dialogs.at(-1)?.kind === "health" && close()} />

<div class="overlay" role="presentation">
  <div class="dialog health" role="dialog" aria-label="Health of {title}">
    <h2>Health <small>of {title}</small></h2>
    <div class="list">
      <table>
        <thead>
          <tr><th>Host</th><th>System</th><th>Up</th><th>Load</th><th>Memory</th><th>Disk /</th><th>Updates</th></tr>
        </thead>
        <tbody>
          {#each rows as row (row.id)}
            {const found = $derived(row.health ? warnings(row.health) : [])}
            <tr>
              <th scope="row">{row.name}<small>{row.host}</small></th>
              {#if row.health}
                <td>{row.health.os ?? "—"}</td>
                <td>{row.health.uptime === undefined ? "—" : duration(row.health.uptime)}
                  {#if row.health.reboot}<span class="bad">reboot needed</span>{/if}</td>
                <td class={{ bad: found.includes("load") }}>{show(row.health.load)}</td>
                <td class={{ bad: found.includes("memory") }}>{show(row.health.memory, "%")}</td>
                <td class={{ bad: found.includes("disk") }}>{show(row.health.disk, "%")}</td>
                <td>{show(row.health.updates)}</td>
              {:else}
                <td colspan="6" class={{ bad: !!row.error, muted: !row.error }}>{row.error ?? "asking…"}</td>
              {/if}
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
    <p class="muted">Updates are counted from the lists already on each host.</p>
    <div class="actions">
      <button disabled={running} onclick={start}>Refresh</button>
      <button class="primary" onclick={close}>Close</button>
    </div>
  </div>
</div>

<style>
  .health {
    width: min(1000px, 96vw);
  }
  h2 small,
  th small,
  .muted {
    color: var(--muted);
    font-weight: normal;
  }
  th small {
    display: block;
  }
  .list {
    max-height: 60vh;
    overflow: auto;
    user-select: text;
  }
  table {
    width: 100%;
    border-collapse: collapse;
  }
  th,
  td {
    padding: 6px 10px;
    text-align: left;
    border-bottom: 1px solid var(--border);
  }
  .bad {
    color: var(--danger);
    font-weight: 600;
  }
</style>
