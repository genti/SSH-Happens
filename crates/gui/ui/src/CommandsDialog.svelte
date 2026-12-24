<script lang="ts">
  // The commands offered by "Esegui comando" on SSH sessions.
  import Icon from "./Icon.svelte";
  import { call, failure, type Id, type SavedCommand } from "./lib/api";
  import { focus } from "./lib/focus";
  import { app, confirm, refresh } from "./lib/store.svelte";

  let { onclose }: { onclose: () => void } = $props();

  let editing = $state<Id | null>(null);
  let name = $state("");
  let command = $state("");
  let ask = $state(false);
  let error = $state("");

  function edit(found: SavedCommand | null) {
    editing = found?.id ?? null;
    name = found?.name ?? "";
    command = found?.command ?? "";
    ask = found?.confirm ?? false;
    error = "";
  }

  async function save(event: Event) {
    event.preventDefault();
    try {
      await call("save_command", { id: editing, name, command, confirm: ask });
      edit(null);
      await refresh();
    } catch (e) {
      error = failure(e).message;
    }
  }

  async function remove(found: SavedCommand) {
    if (!(await confirm("Delete the command?", `“${found.name}”.`))) return;
    await call("delete_command", { id: found.id });
    if (editing === found.id) edit(null);
    await refresh();
  }
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && app.dialogs.at(-1)?.kind === "commands" && onclose()} />

<div class="overlay" role="presentation">
  <form class="dialog" onsubmit={save}>
    <h2>Saved commands</h2>
    <p class="muted">
      Run them by right-clicking an SSH session › “Run command”. They stay in this database and are not synced. Do not write passwords in them: they are stored unencrypted.
    </p>
    <ul>
      {#each app.commands as found (found.id)}
        <li class={{ editing: editing === found.id }}>
          <button type="button" class="ghost entry" title="Edit" onclick={() => edit(found)}>
            <strong>{found.name}</strong>
            <code>{found.command}</code>
          </button>
          {#if found.confirm}<small>asks first</small>{/if}
          <button type="button" class="ghost square" title="Delete" aria-label="Delete" onclick={() => remove(found)}>
            <Icon name="trash" />
          </button>
        </li>
      {:else}
        <li class="muted">No commands yet. For example: docker ps</li>
      {/each}
    </ul>
    <label class="row">
      <span>Command</span>
      <input {@attach focus} bind:value={command} placeholder="docker ps" autocomplete="off" spellcheck="false" />
    </label>
    <label class="row">
      <span>Name (optional)</span>
      <input bind:value={name} autocomplete="off" />
    </label>
    <label class="row">
      <span>Ask before running</span>
      <input type="checkbox" bind:checked={ask} />
    </label>
    {#if error}<div class="error" role="alert">{error}</div>{/if}
    <div class="actions">
      {#if editing !== null}<button type="button" class="ghost" onclick={() => edit(null)}>Cancel editing</button>{/if}
      <button type="button" onclick={onclose}>Close</button>
      <button type="submit" class="primary">{editing === null ? "Add" : "Save"}</button>
    </div>
  </form>
</div>

<style>
  .muted {
    color: var(--muted);
  }
  ul {
    list-style: none;
    margin: 0 0 14px;
    padding: 0;
    max-height: 30vh;
    overflow: auto;
  }
  li {
    display: flex;
    align-items: center;
    gap: 8px;
    border-bottom: 1px solid var(--border);
  }
  li.editing {
    background: var(--selected);
  }
  li.muted {
    padding: 8px;
  }
  .entry {
    flex: 1;
    min-width: 0;
    justify-content: flex-start;
    text-align: left;
    white-space: nowrap;
    overflow: hidden;
  }
  code {
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
  }
  small {
    color: var(--muted);
    white-space: nowrap;
  }
</style>
