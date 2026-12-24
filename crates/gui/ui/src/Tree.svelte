<script lang="ts">
  // Virtualized: only the rows on screen are rendered, so thousands of sessions stay fluid.
  import Icon from "./Icon.svelte";
  import { call, type Id } from "./lib/api";
  import type { Row } from "./lib/rows";
  import { run, app, availabilityOf } from "./lib/store.svelte";

  const HEIGHT = 32;

  let {
    rows,
    selected = $bindable(),
    marked = $bindable(),
    onopen,
    ontoggle,
    onaction,
    onmenu,
  }: {
    rows: Row[];
    selected: string | null;
    /** Sessions picked together, to change them at once. */
    marked: Id[];
    onopen: (row: Row) => void;
    ontoggle: (id: Id, open: boolean) => void;
    onaction: (action: "edit" | "delete" | "duplicate", row: Row) => void;
    onmenu: (row: Row, x: number, y: number) => void;
  } = $props();

  let viewport: HTMLDivElement;
  let scrollTop = $state(0);
  let height = $state(600);
  let dragged: Row | null = null;
  let target = $state<string | null>(null);

  const first = $derived(Math.max(0, Math.floor(scrollTop / HEIGHT) - 5));
  const shown = $derived(rows.slice(first, first + Math.ceil(height / HEIGHT) + 10));
  const index = $derived(rows.findIndex((r) => r.key === selected));

  function select(i: number) {
    const row = rows[Math.max(0, Math.min(rows.length - 1, i))];
    if (!row) return;
    selected = row.key;
    const top = rows.indexOf(row) * HEIGHT;
    if (top < viewport.scrollTop) viewport.scrollTop = top;
    else if (top + HEIGHT > viewport.scrollTop + height) viewport.scrollTop = top + HEIGHT - height;
  }

  const isMarked = (row: Row) => row.kind === "session" && marked.includes(row.session.id);

  /** Ctrl adds or removes one session, Shift takes all those from the cursor to here. */
  function mark(row: Row, range: boolean) {
    if (row.kind !== "session") return;
    const cursor = rows[index];
    // The session already under the cursor is part of what is being picked.
    const start = marked.length || cursor?.kind !== "session" ? marked : [cursor.session.id];
    if (range && index >= 0) {
      const [from, to] = [index, rows.indexOf(row)].sort((a, b) => a - b);
      const span = rows.slice(from, to + 1).flatMap((r) => (r.kind === "session" ? [r.session.id] : []));
      marked = [...new Set([...start, ...span])];
      return;
    }
    const id = row.session.id;
    marked = start.includes(id) ? start.filter((m) => m !== id) : [...start, id];
    selected = row.key;
  }

  export function focus() {
    viewport.focus();
  }

  function parentIndex(i: number) {
    for (let j = i - 1; j >= 0; j--) if (rows[j].depth < rows[i].depth) return j;
    return i;
  }

  function key(event: KeyboardEvent) {
    const row = rows[index];
    const page = Math.floor(height / HEIGHT);
    const moves: Record<string, number> = {
      ArrowDown: index + 1,
      ArrowUp: index - 1,
      PageDown: index + page,
      PageUp: index - page,
      Home: 0,
      End: rows.length - 1,
    };
    if (event.key === " " && event.ctrlKey && row) mark(row, false);
    else if (event.shiftKey && (event.key === "ArrowDown" || event.key === "ArrowUp")) {
      const next = rows[moves[event.key]];
      if (next) {
        mark(next, true);
        select(moves[event.key]);
      }
    } else if (event.key === "Escape" && marked.length) marked = [];
    else if (event.key in moves) select(moves[event.key]);
    else if (!row) return;
    else if (event.key === "Enter") onopen(row);
    else if (event.key === "ArrowRight" && row.kind === "folder") ontoggle(row.folder.id, true);
    else if (event.key === "ArrowLeft") {
      if (row.kind === "folder" && row.open) ontoggle(row.folder.id, false);
      else select(parentIndex(index));
    } else if (event.key === "F2") onaction("edit", row);
    else if (event.key === "Delete") onaction("delete", row);
    else if (event.key === "d" && event.ctrlKey) onaction("duplicate", row);
    else if (event.key === "ContextMenu" || (event.key === "F10" && event.shiftKey)) {
      const box = viewport.getBoundingClientRect();
      onmenu(row, box.left + 40, box.top + index * HEIGHT - viewport.scrollTop + HEIGHT);
    } else return;
    event.preventDefault();
  }

  // Dropping on a session targets its folder; on empty space, the root.
  const folderOf = (row: Row | null) =>
    !row ? null : row.kind === "folder" ? row.folder.id : row.session.folder_id;

  async function drop(event: DragEvent, row: Row | null) {
    event.preventDefault();
    event.stopPropagation();
    target = null;
    const source = dragged;
    dragged = null;
    if (!source || source === row) return;
    const folder = folderOf(row);
    if (source.kind === "session") {
      // Dragging one of the picked sessions takes them all.
      const ids = isMarked(source) ? [...marked] : [source.session.id];
      await run(async () => {
        for (const id of ids) await call("move_session", { id, folderId: folder });
      });
    } else await run(() => call("move_folder", { id: source.folder.id, parentId: folder }));
    if (folder !== null) ontoggle(folder, true);
  }
</script>

<div
  class={["tree", { marking: marked.length > 0 }]}
  aria-multiselectable="true"
  role="tree"
  tabindex="0"
  aria-label="Sessions"
  bind:this={viewport}
  bind:clientHeight={height}
  onscroll={() => (scrollTop = viewport.scrollTop)}
  onkeydown={key}
  ondragover={(e) => e.preventDefault()}
  ondrop={(e) => drop(e, null)}
>
  <div style:height="{rows.length * HEIGHT}px">
    <div style:transform="translateY({first * HEIGHT}px)">
      {#each shown as row (row.key)}
        <div
          class={[
            "item",
            {
              selected: marked.length ? isMarked(row) : row.key === selected,
              cursor: row.key === selected,
              target: row.key === target,
            },
          ]}
          role="treeitem"
          tabindex="-1"
          aria-selected={marked.length ? isMarked(row) : row.key === selected}
          aria-expanded={row.kind === "folder" ? row.open : undefined}
          style:padding-left="{6 + row.depth * 16}px"
          draggable="true"
          ondragstart={(e) => {
            dragged = row;
            e.dataTransfer?.setData("text/plain", row.key);
          }}
          ondragover={(e) => {
            e.preventDefault();
            target = row.key;
          }}
          ondragleave={() => (target = null)}
          ondrop={(e) => drop(e, row)}
          onmousedown={(e) => e.shiftKey && e.preventDefault()}
          onclick={(e) => {
            if (row.kind === "session" && (e.ctrlKey || e.metaKey || e.shiftKey)) {
              mark(row, e.shiftKey);
              viewport.focus();
              return;
            }
            marked = [];
            selected = row.key;
            viewport.focus();
            if (row.kind === "folder") ontoggle(row.folder.id, !row.open);
          }}
          ondblclick={() => row.kind === "session" && onopen(row)}
          oncontextmenu={(e) => {
            e.preventDefault();
            // The menu of a marked session is about all of them.
            if (!isMarked(row)) marked = [];
            selected = row.key;
            onmenu(row, e.clientX, e.clientY);
          }}
          onkeydown={() => {}}
        >
          {#if row.kind === "folder"}
            <span class={["icon", { open: row.open }]}><Icon name="chevron" size={12} /></span>
            <img class="logo" src={row.folder.logo ?? "/icons/folder.svg"} alt="" draggable="false" />
            <span class="name folder">{row.folder.name}</span>
            {#if app.shared.some((r) => r.folder_id === row.folder.id)}
              <span class="shared" title="Synced"><Icon name="files" size={14} /></span>
            {/if}
          {:else}
            {const found = $derived(availabilityOf(row.session))}
            <!-- In the column of the chevron: names stay where they are. -->
            <span class="icon">
              <!-- Always there, grey until checked. -->
              <span
                class={["dot", found?.state]}
                role="img"
                title={found?.detail ?? "not checked"}
                aria-label={found?.detail ?? "not checked"}
              ></span>
            </span>
            <img class="logo" src="/icons/{row.session.protocol}.svg" alt="" draggable="false" />
            <span class="name">{row.session.name}</span>
            {#if row.session.favorite}<span class="star" title="Favorite">★</span>{/if}
            <small title="{row.session.protocol} {row.session.host}">{row.session.host}</small>
          {/if}
        </div>
      {/each}
    </div>
  </div>
</div>

<style>
  .tree {
    flex: 1;
    overflow: auto;
    min-height: 0;
    padding: 0 6px;
  }
  .item {
    height: 32px;
    display: flex;
    align-items: center;
    gap: 8px;
    padding-right: 8px;
    border-radius: var(--radius);
    white-space: nowrap;
    overflow: hidden;
  }
  .item:hover {
    background: var(--hover);
  }
  .item.selected {
    background: var(--selected);
    box-shadow: inset 3px 0 0 var(--accent);
  }
  .marking .item.cursor {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .item.target {
    outline: 2px dashed var(--accent);
    outline-offset: -2px;
  }
  .icon {
    display: grid;
    place-items: center;
    width: 12px;
    flex: none;
    color: var(--muted);
  }
  .icon.open {
    transform: rotate(90deg);
  }
  .dot {
    width: 9px;
    height: 9px;
    border-radius: 50%;
    background: var(--muted);
    opacity: 0.45;
  }
  .dot:is(.up, .down, .checking, .unknown) {
    opacity: 1;
  }
  .dot.up {
    background: var(--success);
  }
  .dot.down {
    background: var(--danger);
  }
  .dot.checking {
    background: transparent;
    border: 2px solid var(--muted);
  }
  .logo {
    width: 20px;
    height: 20px;
    flex: none;
    object-fit: contain;
  }
  .name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .folder {
    font-weight: 600;
  }
  .shared {
    display: grid;
    flex: none;
    color: var(--muted);
  }
  .star {
    color: var(--warning);
    flex: none;
  }
  small {
    margin-left: auto;
    min-width: 0;
    flex-shrink: 4;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    font-variant-numeric: tabular-nums;
  }
</style>
