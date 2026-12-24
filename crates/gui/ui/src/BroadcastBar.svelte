<script lang="ts">
  import Icon from "./Icon.svelte";
  import { ALL, members } from "./lib/broadcast";
  import { focus } from "./lib/focus";
  import { app, shells, showBroadcast } from "./lib/store.svelte";

  /** Returns how many shells received the text. */
  let { send }: { send: (text: string) => number } = $props();

  let text = $state("");
  // Kept in memory only.
  let history: string[] = [];
  let back = 0;

  const count = $derived(members(app.groups, app.target, shells()).length);

  function submit(event: Event) {
    event.preventDefault();
    const sent = send(`${text}\r`);
    app.status = sent ? `Sent to ${sent} shells` : "No connected shell in the group";
    if (!sent) return;
    if (text) history.push(text);
    back = 0;
    text = "";
  }

  function key(event: KeyboardEvent) {
    if (event.key === "Escape") return showBroadcast(false);
    if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
    event.preventDefault();
    back = Math.max(0, Math.min(history.length, back + (event.key === "ArrowUp" ? 1 : -1)));
    text = back ? history[history.length - back] : "";
  }
</script>

<div class="bar" role="region" aria-label="Command bar">
  <div class="line">
    <label>
      <span class="hidden">Recipients</span>
      <select value={app.target} onchange={(e) => (app.target = Number(e.currentTarget.value))}>
        <option value={ALL}>All shells</option>
        {#each app.groups as group (group.id)}
          <option value={group.id}>{group.name}</option>
        {/each}
      </select>
    </label>
    <button onclick={() => app.dialogs.push({ kind: "groups" })}>Groups…</button>
    <form onsubmit={submit}>
      <input
        {@attach focus}
        aria-label="Command to send"
        placeholder="Command for {count} shells, Enter to send"
        autocomplete="off"
        spellcheck="false"
        bind:value={text}
        onkeydown={key}
      />
      <button type="submit" class="primary">Send to {count}</button>
    </form>
    <button class="ghost square" title="Close the bar" aria-label="Close the bar" onclick={() => showBroadcast(false)}>
      <Icon name="close" />
    </button>
  </div>
</div>

<style>
  .bar {
    border-top: 1px solid var(--border);
    background: var(--panel);
    padding: 6px;
  }
  .line,
  form {
    display: flex;
    gap: 6px;
    align-items: center;
  }
  form {
    flex: 1;
  }
  form button {
    white-space: nowrap;
  }
  .hidden {
    position: absolute;
    clip-path: inset(50%);
  }
</style>
