<script lang="ts">
  import Icon from "./Icon.svelte";
  import { focus } from "./lib/focus";
  import {
    addGroup, app, removeGroup, sessionOf, shells, startBroadcast, tabTitle, toggleMember,
  } from "./lib/store.svelte";

  let { onclose }: { onclose: () => void } = $props();

  const rows = $derived(
    app.tabs.flatMap((tab) =>
      tab.panes
        .filter((p) => shells().includes(p.key))
        .map((pane) => ({ pane, tab: tabTitle(tab), session: sessionOf(pane) })),
    ),
  );

  function add() {
    app.target = addGroup().id;
  }
</script>

<div class="overlay" role="presentation" onkeydown={(e) => e.key === "Escape" && onclose()}>
  <div class="dialog groups" role="dialog" aria-label="Broadcast groups">
    <h2>Broadcast groups</h2>
    <p>Choose the shells of each group, then “Broadcast”: type in one and the command goes to all.</p>
    {#if !rows.length}
      <p>No open shell.</p>
    {/if}
    <table>
      <thead>
        <tr>
          <th scope="col">Shell</th>
          {#each app.groups as group (group.id)}
            <th scope="col">
              <span class="mark" style:background={group.color}></span>
              <input type="text" aria-label="Group name" bind:value={group.name} />
              <button title="Delete the group" onclick={() => removeGroup(group.id)} aria-label="Delete the group"><Icon name="close" /></button>
              <button
                disabled={!group.members.length}
                onclick={() => {
                  startBroadcast(group.id);
                  onclose();
                }}><Icon name="broadcast" /> Broadcast</button
              >
            </th>
          {/each}
        </tr>
      </thead>
      <tbody>
        {#each rows as row (row.pane.key)}
          <tr>
            <th scope="row">{row.session?.name} <small>{row.tab}</small></th>
            {#each app.groups as group (group.id)}
              <td>
                <input
                  type="checkbox"
                  aria-label="{row.session?.name} in {group.name}"
                  checked={group.members.includes(row.pane.key)}
                  onchange={() => toggleMember(group, row.pane.key)}
                />
              </td>
            {/each}
          </tr>
        {/each}
      </tbody>
    </table>
    <div class="actions">
      <button onclick={add}>+ Group</button>
      <button class="primary" {@attach focus} onclick={onclose}>Done</button>
    </div>
  </div>
</div>

<style>
  .groups {
    width: min(760px, 94vw);
  }
  table {
    border-collapse: collapse;
    width: 100%;
  }
  th,
  td {
    border-bottom: 1px solid var(--border);
    padding: 6px;
    text-align: center;
  }
  th[scope="row"],
  th:first-child {
    text-align: left;
    font-weight: normal;
  }
  thead input {
    width: 100px;
  }
  .mark {
    display: inline-block;
    width: 10px;
    height: 10px;
    border-radius: 3px;
  }
  small {
    color: var(--muted);
  }
</style>
