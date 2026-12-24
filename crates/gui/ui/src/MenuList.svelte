<script lang="ts">
  import MenuList from "./MenuList.svelte";
  import type { MenuItem } from "./lib/menu";

  let {
    items,
    onclose,
    onback,
    autofocus = false,
  }: {
    items: MenuItem[];
    /** An entry was chosen or the menu dismissed. */
    onclose: () => void;
    /** Left arrow in a submenu. */
    onback?: () => void;
    autofocus?: boolean;
  } = $props();

  let open = $state<number | null>(null);
  let byKeyboard = $state(false);
  let list: HTMLUListElement;

  const buttons = () => [...list.querySelectorAll<HTMLButtonElement>(":scope > li > button:not(:disabled)")];

  $effect(() => {
    if (autofocus) buttons()[0]?.focus();
  });

  /** Keeps the menu inside the window. */
  function place(element: HTMLElement) {
    const box = element.getBoundingClientRect();
    if (box.right > window.innerWidth) element.classList.add("leftwards");
    const low = box.bottom - window.innerHeight + 8;
    if (low > 0) element.style.marginTop = `${-Math.min(low, box.top)}px`;
  }

  function choose(item: Exclude<MenuItem, "separator">, index: number) {
    if (item.items) {
      open = index;
      return;
    }
    onclose();
    void item.run?.();
  }

  function key(event: KeyboardEvent) {
    const all = buttons();
    const at = all.indexOf(document.activeElement as HTMLButtonElement);
    if (at < 0) return;
    const index = Number(all[at].dataset.index);
    const item = items[index];
    if (event.key === "ArrowDown") all[(at + 1) % all.length].focus();
    else if (event.key === "ArrowUp") all[(at - 1 + all.length) % all.length].focus();
    else if (event.key === "Escape") onclose();
    else if (event.key === "ArrowRight" && item !== "separator" && item.items) {
      byKeyboard = true;
      open = index;
    } else if (event.key === "ArrowLeft" && onback) onback();
    else return;
    event.preventDefault();
    event.stopPropagation();
  }
</script>

<ul class="menu" role="menu" bind:this={list} onkeydown={key} {@attach place}>
  {#each items as item, i (i)}
    {#if item === "separator"}
      <li role="separator"></li>
    {:else}
      <li role="none">
        <button
          role="menuitem"
          data-index={i}
          disabled={item.disabled}
          aria-haspopup={item.items ? "menu" : undefined}
          aria-expanded={item.items ? open === i : undefined}
          onpointerenter={() => {
            byKeyboard = false;
            open = item.items && !item.disabled ? i : null;
          }}
          onclick={(e) => {
            e.stopPropagation();
            byKeyboard = e.detail === 0;
            choose(item, i);
          }}
        >
          <span class="tick">{item.checked ? "✓" : ""}</span>
          <span class="label">{item.label}</span>
          <small>{item.items ? "▸" : (item.keys ?? "")}</small>
        </button>
        {#if item.items && open === i}
          <div class="sub">
            <MenuList
              items={item.items}
              {onclose}
              autofocus={byKeyboard}
              onback={() => {
                open = null;
                list.querySelector<HTMLButtonElement>(`[data-index="${i}"]`)?.focus();
              }}
            />
          </div>
        {/if}
      </li>
    {/if}
  {/each}
</ul>

<style>
  .menu {
    list-style: none;
    margin: 0;
    padding: 4px;
    min-width: 240px;
    background: var(--panel);
    border: 1px solid var(--control-border);
    border-radius: 8px;
    box-shadow: 0 10px 30px rgb(0 0 0 / 0.3);
    white-space: nowrap;
  }
  li {
    position: relative;
  }
  li[role="separator"] {
    border-top: 1px solid var(--border);
    margin: 4px 8px;
  }
  button {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    border: none;
    text-align: left;
  }
  button[aria-expanded="true"] {
    background: var(--hover);
  }
  .tick {
    width: 12px;
  }
  .label {
    flex: 1;
  }
  small {
    color: var(--muted);
  }
  .sub {
    position: absolute;
    top: -5px;
    left: 100%;
    z-index: 1;
  }
  .sub:has(> :global(.leftwards)) {
    left: auto;
    right: 100%;
  }
</style>
