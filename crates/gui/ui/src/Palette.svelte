<script lang="ts">
  import { focus } from "./lib/focus";
  import { call, type Id } from "./lib/api";
  import { connectLabel } from "./lib/labels";
  import type { Command } from "./lib/menu";
  import { app, openSession } from "./lib/store.svelte";

  let { commands, onclose }: { commands: Command[]; onclose: () => void } = $props();

  let query = $state("");
  let selected = $state(0);
  let ids = $state<Id[]>([]);

  $effect(() => {
    const asked = query;
    void call<Id[]>("search", { query: asked }).then((found) => {
      if (asked === query) ids = found;
    });
  });

  const items = $derived.by(() => {
    const needle = query.toLowerCase();
    const sessions = new Map(app.tree.sessions.map((s) => [s.id, s]));
    const connect = ids.slice(0, 30).flatMap((id): Command[] => {
      const s = sessions.get(id);
      return s ? [{ name: connectLabel(s.name), keys: s.host, run: () => openSession(s) }] : [];
    });
    return [...connect, ...commands.filter((c) => c.name.toLowerCase().includes(needle))];
  });

  function choose(command: Command | undefined) {
    onclose();
    void command?.run();
  }

  function key(event: KeyboardEvent) {
    if (event.key === "Escape") onclose();
    else if (event.key === "ArrowDown") selected = Math.min(selected + 1, items.length - 1);
    else if (event.key === "ArrowUp") selected = Math.max(selected - 1, 0);
    else if (event.key === "Enter") choose(items[selected]);
    else return;
    event.preventDefault();
  }

  let list: HTMLUListElement;
  $effect(() => {
    list.children[selected]?.scrollIntoView({ block: "nearest" });
  });
</script>

<div class="overlay" role="presentation" onclick={(e) => e.target === e.currentTarget && onclose()}>
  <div class="dialog" role="dialog" aria-label="Commands">
    <input
      {@attach focus}
      placeholder="Session or action…"
      bind:value={query}
      oninput={() => (selected = 0)}
      onkeydown={key}
    />
    <ul bind:this={list}>
      {#each items as item, i (i)}
        <li>
          <button class={{ primary: i === selected }} tabindex="-1" onclick={() => choose(item)}>
            <span>{item.name}</span><small>{item.keys ?? ""}</small>
          </button>
        </li>
      {/each}
    </ul>
  </div>
</div>

<style>
  ul {
    list-style: none;
    margin: 8px 0 0;
    padding: 0;
    max-height: 50vh;
    overflow: auto;
  }
  button {
    width: 100%;
    display: flex;
    justify-content: space-between;
    border: none;
    text-align: left;
    min-height: 36px;
  }
  small {
    color: var(--muted);
  }
  .primary small {
    color: inherit;
  }
</style>
