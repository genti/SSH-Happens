<script lang="ts">
  // Port and ping tests from this computer or from an SSH host, without opening a shell.
  import { openKeepass, unlock } from "./lib/actions";
  import { call, failure, type Checked, type Id } from "./lib/api";
  import { portGroups, report, verdict } from "./lib/check";
  import { focus } from "./lib/focus";
  import { app } from "./lib/store.svelte";
  import { reviewed } from "./lib/sync";

  let { from, to, ports, onclose }: { from: Id | null; to: string; ports: string; onclose: () => void } =
    $props();

  // Initial values of the form: the dialog is made anew each time.
  // svelte-ignore state_referenced_locally
  let origin = $state<Id | null>(from);
  // svelte-ignore state_referenced_locally
  let target = $state(to);
  // svelte-ignore state_referenced_locally
  let list = $state(ports || "22");
  let busy = $state<"ports" | "ping" | null>(null);
  let error = $state("");
  let result = $state<(Checked & { title: string }) | null>(null);
  let closed = false;
  let ticket = 0;

  const hosts = $derived(app.tree.sessions.filter((s) => s.protocol === "ssh"));
  const originName = $derived(hosts.find((s) => s.id === origin)?.name ?? "this PC");

  async function run(kind: "ports" | "ping"): Promise<void> {
    if (busy) return;
    busy = kind;
    error = "";
    result = null;
    ticket = Math.floor(Math.random() * 2 ** 48);
    const title = `From ${originName} to ${target.trim()}`;
    let again = false;
    try {
      const found = await call<Checked>("check_run", {
        sessionId: origin,
        host: target,
        ports: kind === "ports" ? list : null,
        attempt: ticket,
      });
      result = { ...found, title };
    } catch (e) {
      if (closed) return;
      const f = failure(e);
      again =
        (f.kind === "locked" && (await unlock())) ||
        (f.kind === "review" && (await reviewed(f.session!, f.message))) ||
        (f.kind === "keepass" && (await openKeepass(f.path!, f.keyfile)));
      if (!again) error = f.message;
    }
    busy = null;
    if (again) await run(kind);
  }

  function close() {
    closed = true;
    if (busy) void call("cancel_connect", { attempt: ticket });
    onclose();
  }

  const copy = () => result && void navigator.clipboard.writeText(report(result.title, result));
</script>

<!-- On the window: a button disabled while it works loses the focus, and Esc must still close.
     Not while a question of the connection is on top of this dialog. -->
<svelte:window onkeydown={(e) => e.key === "Escape" && app.dialogs.at(-1)?.kind === "check" && close()} />

<div class="overlay" role="presentation">
  <form
    class="dialog"
    onsubmit={(e) => {
      e.preventDefault();
      void run("ports");
    }}
  >
    <h2>Port check and ping</h2>
    <label class="row">
      <span>From</span>
      <select bind:value={origin}>
        <option value={null}>This PC</option>
        {#each hosts as host (host.id)}
          <option value={host.id}>{host.name} ({host.host})</option>
        {/each}
      </select>
    </label>
    <label class="row">
      <span>To</span>
      <input {@attach focus} bind:value={target} placeholder="IP or host name" autocomplete="off" spellcheck="false" />
    </label>
    <label class="row">
      <span>Pick from the list</span>
      <select
        value=""
        onchange={(e) => {
          if (e.currentTarget.value) target = e.currentTarget.value;
          e.currentTarget.value = "";
        }}
      >
        <option value="">—</option>
        {#each app.tree.sessions as session (session.id)}
          <option value={session.host}>{session.name} ({session.host})</option>
        {/each}
      </select>
    </label>
    <label class="row">
      <span>Ports</span>
      <input bind:value={list} placeholder="22, 443, 8000-8010" autocomplete="off" spellcheck="false" />
    </label>
    <div class="groups">
      {#each portGroups as group (group.name)}
        <button type="button" class="chip" title={group.ports} onclick={() => (list = group.ports)}>{group.name}</button>
      {/each}
    </div>

    <div class="result" aria-live="polite">
      {#if busy}
        <p class="muted">{busy === "ping" ? "Pinging…" : "Checking…"}</p>
      {/if}
      {#if error}<div class="error" role="alert">{error}</div>{/if}
      {#if result}
        <h3>{result.title}</h3>
        {#if result.ping}
          <p class={result.ping.ok ? "open" : "closed"}>{result.ping.ok ? "● Replies" : "● No reply"}</p>
          <pre>{result.ping.output}</pre>
        {:else}
          <table>
            <tbody>
              {#each result.ports as row (row.port)}
                <tr>
                  <th scope="row">{row.port}</th>
                  <td class={row.state}>● {verdict(row)}</td>
                  <td class="muted">{row.millis} ms</td>
                </tr>
              {/each}
            </tbody>
          </table>
        {/if}
      {/if}
    </div>

    <div class="actions">
      {#if result}<button type="button" class="ghost" onclick={copy}>Copy result</button>{/if}
      <button type="button" onclick={close}>Close</button>
      <button type="button" disabled={busy !== null} onclick={() => run("ping")}>Ping</button>
      <button type="submit" class="primary" disabled={busy !== null}>Check ports</button>
    </div>
  </form>
</div>

<style>
  .groups {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-left: 182px;
  }
  @media (max-width: 520px) {
    .groups {
      margin-left: 0;
    }
  }
  .chip {
    min-height: 26px;
    padding: 1px 10px;
    border-radius: 999px;
    font-size: 0.85rem;
  }
  .result {
    margin-top: 12px;
    user-select: text;
  }
  h3 {
    margin: 0 0 6px;
    font-size: 0.95rem;
  }
  table {
    width: 100%;
    border-collapse: collapse;
    font-variant-numeric: tabular-nums;
  }
  th,
  td {
    text-align: left;
    padding: 4px 8px;
    border-bottom: 1px solid var(--border);
  }
  th {
    width: 70px;
  }
  td:last-child {
    text-align: right;
    white-space: nowrap;
  }
  pre {
    max-height: 30vh;
    overflow: auto;
    margin: 0;
    padding: 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg);
    white-space: pre-wrap;
    font-size: 0.85rem;
  }
  .muted {
    color: var(--muted);
  }
  .open {
    color: var(--success);
  }
  .closed {
    color: var(--danger);
  }
  .silent,
  .failed {
    color: var(--warning);
  }
</style>
