<script lang="ts">
  import MenuList from "./MenuList.svelte";
  import type { MenuItem } from "./lib/menu";

  let { menus, open = $bindable(null) }: { menus: MenuItem[]; open?: number | null } = $props();

  let bar: HTMLElement;
  let byKeyboard = $state(false);

  const titles = () => [...bar.querySelectorAll<HTMLButtonElement>(":scope > div > button")];

  function move(step: number) {
    if (open === null) return;
    open = (open + step + menus.length) % menus.length;
    byKeyboard = true;
    titles()[open].focus();
  }

  function key(event: KeyboardEvent) {
    if (event.key === "ArrowRight") move(1);
    else if (event.key === "ArrowLeft") move(-1);
    else if (event.key === "Escape") open = null;
    else return;
    event.preventDefault();
  }
</script>

<svelte:window onpointerdown={(e) => !bar.contains(e.target as Node) && (open = null)} />

<div class="menubar" role="menubar" tabindex="-1" bind:this={bar} onkeydown={key}>
  {#each menus as menu, i (i)}
    {#if menu !== "separator"}
      <div>
        <button
          role="menuitem"
          aria-haspopup="menu"
          aria-expanded={open === i}
          onclick={(e) => {
            e.stopPropagation();
            byKeyboard = e.detail === 0;
            open = open === i ? null : i;
          }}
          onpointerenter={() => {
            if (open !== null) {
              byKeyboard = false;
              open = i;
            }
          }}>{menu.label}</button
        >
        {#if open === i}
          <div class="drop">
            <MenuList items={menu.items ?? []} autofocus={byKeyboard} onclose={() => (open = null)} />
          </div>
        {/if}
      </div>
    {/if}
  {/each}
</div>

<style>
  .menubar {
    display: flex;
    gap: 2px;
    padding: 2px 6px;
    background: var(--panel);
    border-bottom: 1px solid var(--border);
  }
  .menubar > div {
    position: relative;
  }
  .menubar > div > button {
    border: none;
    min-height: 28px;
  }
  button[aria-expanded="true"] {
    background: var(--hover);
  }
  .drop {
    position: absolute;
    top: 100%;
    left: 0;
    z-index: 6;
  }
</style>
