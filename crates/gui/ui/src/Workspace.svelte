<script lang="ts">
  import { mottos, nextMotto } from "./lib/mottos";
  // Every pane of every tab is a child of this element and only moves by changing its
  // position: moving it between tabs never drops its connection.
  import BroadcastBar from "./BroadcastBar.svelte";
  import DesktopPane from "./DesktopPane.svelte";
  import HostCard from "./HostCard.svelte";
  import NewsPanel from "./NewsPanel.svelte";
  import Icon from "./Icon.svelte";
  import TerminalPane from "./TerminalPane.svelte";
  import { loggedOut } from "./lib/logout";
  import WebPane from "./WebPane.svelte";
  import { copyPassword, copyUserName, quickForm, sessionForm } from "./lib/actions";
  import type { Session } from "./lib/api";
  import { ALL, members, recipients } from "./lib/broadcast";
  import { compute, dropSide, resize, type Gutter, type Side } from "./lib/layout";
  import {
    app, askClose, closePane, split, duplicate, liveColor, openFiles, dropPanes, receiving as receivers, sessionOf, shells,
    openSession, movePane, startBroadcast, stopBroadcast, tabOf, toggleReceiver, zoom, type Pane, type TabData,
  } from "./lib/store.svelte";

  let {
    covered,
    dark,
    picked,
    onpalette,
  }: { covered: boolean; dark: boolean; picked: Session | null; onpalette: () => void } = $props();

  // Shortcuts to the favourite sessions, shown while nothing is open.
  const favorites = $derived(app.tree.sessions.filter((s) => s.favorite).slice(0, 6));

  const refs: Record<number, ReturnType<typeof TerminalPane>> = {};
  const desktops: Record<number, ReturnType<typeof DesktopPane>> = {};
  const pages: Record<number, ReturnType<typeof WebPane>> = {};
  let area: HTMLDivElement;
  /** While a title is dragged, the page under the pointer must not hide where it lands. */
  let dragging = $state(false);

  export function reconnect(key: number) {
    void refs[key]?.reconnect();
    void desktops[key]?.reconnect();
    void pages[key]?.reconnect();
  }

  // A fixed order: elements are never moved in the document.
  let motto = $state(nextMotto(0));
  $effect(() => {
    const timer = setInterval(() => (motto = nextMotto(motto)), 8000);
    return () => clearInterval(timer);
  });

  const all = $derived(app.tabs.flatMap((t) => t.panes).sort((a, b) => a.key - b.key));
  const active = $derived(app.tabs.find((t) => t.key === app.active) ?? null);
  const geometry = $derived(active ? compute(active.layout, active.panes.length, active.sizes) : null);

  // Where a dragged terminal or tab would land.
  let landing = $state<{ key: number; side: Side } | null>(null);

  function sideOf(pane: Element, x: number, y: number, dragged: number | null) {
    const box = pane.getBoundingClientRect();
    const title = pane.querySelector("header")!.getBoundingClientRect();
    const tab = app.tabs.find((t) => t.key === app.active);
    return dropSide((x - box.left) / box.width, (y - box.top) / box.height, {
      sameTab: tab?.panes.some((p) => p.key === dragged) ?? false,
      panes: tab?.panes.length ?? 0,
      header: y <= title.bottom,
    });
  }

  // Panes are moved with pointer events, not with the browser's drag and drop: WebKitGTK
  // ignores the press that follows a native drag, so every other attempt did nothing.
  function grab(event: PointerEvent, key: number) {
    const title = event.currentTarget as HTMLElement;
    if (event.button !== 0 || (event.target as Element).closest("button")) return;
    let moving = false;
    let tab: HTMLElement | null = null;
    const over = (element: HTMLElement | null) => {
      tab?.removeAttribute("data-drop");
      tab = element;
      tab?.setAttribute("data-drop", "");
    };
    const under = (e: PointerEvent) => document.elementFromPoint(e.clientX, e.clientY);
    const end = () => {
      title.onpointermove = title.onpointerup = title.onlostpointercapture = null;
      dragging = false;
      over(null);
      landing = null;
    };
    title.setPointerCapture(event.pointerId);
    title.onpointermove = (e) => {
      // A click that trembles is still a click.
      moving ||= Math.hypot(e.clientX - event.clientX, e.clientY - event.clientY) > 6;
      if (!moving) return;
      dragging = true;
      const found = under(e);
      const pane = found?.closest<HTMLElement>("[data-pane]");
      const target = Number(pane?.dataset.pane);
      landing = pane && target !== key ? { key: target, side: sideOf(pane, e.clientX, e.clientY, key) } : null;
      over(found?.closest<HTMLElement>("[data-tab], [data-newtab]") ?? null);
    };
    title.onpointerup = () => {
      const [onPane, onTab] = [landing, tab];
      end();
      if (onPane) dropPanes([key], onPane.key, onPane.side);
      else if (onTab) movePane(key, onTab.dataset.tab ? Number(onTab.dataset.tab) : null);
    };
    title.onlostpointercapture = end;
  }

  const percent = (value: number) => `${value * 100}%`;

  function place(tab: TabData, pane: Pane) {
    const index = tab.panes.indexOf(pane);
    if (tab !== active || !geometry || (tab.zoomed && index !== tab.focused)) return null;
    return tab.zoomed ? { x: 0, y: 0, w: 1, h: 1 } : geometry.rects[index];
  }

  function typed(pane: Pane, data: string) {
    const to = recipients(app.groups, app.live, shells(), pane.key, data);
    for (const key of to) refs[key]?.send(data);
  }

  /** Writes `text` to the chosen group; returns how many shells received it. */
  function send(text: string) {
    return members(app.groups, app.target, shells()).filter((key) => refs[key]?.send(text)).length;
  }

  function drag(event: PointerEvent, gutter: Gutter) {
    const tab = active;
    const start = geometry?.sizes;
    if (!tab || !start) return;
    // Otherwise a text selection or a pane drag starts together with the resize.
    event.preventDefault();
    const box = area.getBoundingClientRect();
    const origin = gutter.axis === "x" ? event.clientX : event.clientY;
    const length = gutter.axis === "x" ? box.width : box.height;
    const target = event.currentTarget as HTMLElement;
    target.setPointerCapture(event.pointerId);
    target.onpointermove = (e) => {
      const at = gutter.axis === "x" ? e.clientX : e.clientY;
      tab.sizes = resize(start, gutter, (at - origin) / length);
    };
    target.onpointerup = () => (target.onpointermove = target.onpointerup = null);
  }

  const marks = (key: number) => app.groups.filter((g) => g.members.includes(key));
  const color = $derived(liveColor());
  const receiving = $derived(receivers());
  const names = $derived(
    all.filter((p) => receiving.includes(p.key)).map((p) => sessionOf(p)?.name ?? ""),
  );
  const elsewhere = $derived(receiving.filter((k) => !active?.panes.some((p) => p.key === k)).length);
  const statusLabel = { connecting: "connecting", open: "connected", closed: "closed" };
</script>

<svelte:window ondragend={() => (landing = null)} />

<div class="workspace">
  <div class="area" bind:this={area}>
    {#each all as pane (pane.key)}
      {const tab = $derived(tabOf(pane.key)!)}
      {const at = $derived(place(tab, pane))}
      {const index = $derived(tab.panes.indexOf(pane))}
      {const session = $derived(sessionOf(pane))}
      <div
        class={["pane", { focused: index === tab.focused && tab.panes.length > 1 }]}
        role="group"
        aria-label={session?.name}
        data-pane={pane.key}
        style:display={at ? "flex" : "none"}
        style:left={at && percent(at.x)}
        style:top={at && percent(at.y)}
        style:width={at && percent(at.w)}
        style:height={at && percent(at.h)}
        style:--live={receiving.includes(pane.key) ? color : null}
        onfocusin={() => (tab.focused = index)}
        onpointerdown={() => (tab.focused = index)}
        ondragover={(e) => {
          if (!e.dataTransfer?.types.includes("application/x-pane")) return;
          e.preventDefault();
          landing = { key: pane.key, side: sideOf(e.currentTarget, e.clientX, e.clientY, null) };
        }}
        ondragleave={(e) => {
          if (!e.currentTarget.contains(e.relatedTarget as Node | null)) landing = null;
        }}
        ondrop={(e) => {
          e.preventDefault();
          landing = null;
          const keys = e.dataTransfer?.getData("application/x-pane").split(",").map(Number) ?? [];
          dropPanes(keys, pane.key, sideOf(e.currentTarget, e.clientX, e.clientY, null));
        }}
      >
        {#if landing?.key === pane.key}
          <div class={["landing", landing.side]}></div>
        {/if}
        <header
          class="title"
          onpointerdown={(e) => grab(e, pane.key)}
          ondblclick={zoom}
          role="toolbar"
          tabindex="-1"
          title="Drag onto another terminal to swap them; double-click to zoom"
        >
          <span class={["dot", pane.status]} title={statusLabel[pane.status]}></span>
          <span class="name">{session?.name}</span>
          <small>{session?.host}</small>
          {#each marks(pane.key) as group (group.id)}
            <span class="mark" style:background={group.color} title={group.name}></span>
          {/each}
          <span class="spacer"></span>
          {#if session?.protocol === "ssh"}
            <!-- The keyboard stays in the terminal: otherwise Enter would press the button again. -->
            <button
              class={{ on: receiving.includes(pane.key) }}
              title={receiving.includes(pane.key)
                ? "Remove from broadcast"
                : "Type in this shell too (broadcast)"}
              aria-pressed={receiving.includes(pane.key)}
              onmousedown={(e) => e.preventDefault()}
              onclick={() => toggleReceiver(pane.key)}><Icon name="broadcast" /></button
            >
          {/if}
          {#if session?.protocol === "ssh" && session.id > 0}
            <button title="File (SFTP)" aria-label="File (SFTP)" onclick={() => openFiles(session)}><Icon name="files" size={15} /></button>
          {/if}
          {#if session?.protocol === "web" && session.id > 0}
            <!-- To paste in the page: its login fields are filled by hand. -->
            <button title="Copy user name" aria-label="Copy user name" onclick={() => copyUserName(session)}><Icon name="user" size={15} /></button>
            <button title="Copy password" aria-label="Copy password" onclick={() => copyPassword(session)}><Icon name="key" size={15} /></button>
          {/if}
          <button class="extra" title="Duplicate in a new tab (Ctrl+Shift+T)" aria-label="Duplicate in a new tab (Ctrl+Shift+T)" onclick={() => duplicate(pane)}><Icon name="duplicate" size={15} /></button>
          {#if session?.protocol === "ssh"}
            <button class="extra" title="Search in the terminal (Ctrl+Shift+S)" aria-label="Search in the terminal (Ctrl+Shift+S)" onclick={() => refs[pane.key]?.search()}><Icon name="search" size={15} /></button>
          {/if}
          <button class="extra" title="Reconnect (Ctrl+Shift+R)" aria-label="Reconnect (Ctrl+Shift+R)" onclick={() => reconnect(pane.key)}><Icon name="reconnect" size={15} /></button>
          <button class="extra" title="Zoom (Ctrl+Shift+Enter)" aria-label="Zoom (Ctrl+Shift+Enter)" onclick={zoom}><Icon name="maximize" size={15} /></button>
          <button title="Close (Ctrl+Shift+W)" aria-label="Close (Ctrl+Shift+W)" onclick={() => askClose([pane.key])}><Icon name="close" size={15} /></button>
        </header>
        <div class="body">
          {#if session?.protocol === "web"}
            <WebPane
              bind:this={pages[pane.key]}
              paneKey={pane.key}
              sessionId={pane.sessionId}
              shown={at !== null && !covered && !dragging}
              onstatus={(status) => (pane.status = status)}
            />
          {:else if pane.desktop}
            <DesktopPane
              bind:this={desktops[pane.key]}
              sessionId={pane.sessionId}
              focused={at !== null && index === tab.focused}
              {covered}
              onstatus={(status) => (pane.status = status)}
              onlogout={() => closePane(pane.key)}
            />
          {:else}
            <TerminalPane
              bind:this={refs[pane.key]}
              sessionId={pane.sessionId}
              visible={at !== null}
              focused={index === tab.focused}
              {covered}
              {dark}
              fontSize={app.fontSize}
              actions={[
                {
                  label: "File transfer (SFTP)…",
                  disabled: session?.protocol !== "ssh" || session.id < 0,
                  run: () => session && openFiles(session),
                },
                "separator",
                { label: "Split right", keys: "Ctrl+Shift+D", run: () => split("columns") },
                { label: "Split down", keys: "Ctrl+Shift+E", run: () => split("rows") },
                { label: "Duplicate in a new tab", keys: "Ctrl+Shift+T", run: () => duplicate(pane) },
                { label: "Reconnect", keys: "Ctrl+Shift+R", run: () => reconnect(pane.key) },
                "separator",
                { label: "Close pane", keys: "Ctrl+Shift+W", run: () => askClose([pane.key]) },
              ]}
              onstatus={(status) => (pane.status = status)}
              oninput={(data) => typed(pane, data)}
              onended={(code, typed) => {
                if (session && loggedOut(session.protocol, code, typed)) closePane(pane.key);
              }}
            />
          {/if}
        </div>
      </div>
    {/each}
    {#if active && !active.zoomed}
      {#each geometry?.gutters ?? [] as gutter (`${gutter.group}-${gutter.index}-${gutter.axis}`)}
        <div
          class={["gutter", gutter.axis]}
          role="separator"
          aria-orientation={gutter.axis === "x" ? "vertical" : "horizontal"}
          style:left={percent(gutter.x)}
          style:top={percent(gutter.y)}
          style:width={gutter.axis === "x" ? null : percent(gutter.w)}
          style:height={gutter.axis === "y" ? null : percent(gutter.h)}
          onpointerdown={(e) => drag(e, gutter)}
          ondblclick={() => active && (active.sizes = null)}
        ></div>
      {/each}
    {/if}
    {#if !app.tabs.length}
      <div class="empty">
        <div class={["home", { picked }]}>
          <div class="about">
            <div class="claim">
              <img src="/logo.svg" alt="" width="56" height="56" />
              <div>
                <h1>{mottos[motto]}</h1>
                <p>Pick a host from the list to see its details; double-click or press Enter to open it.</p>
              </div>
            </div>
            {#if picked}<HostCard session={picked} />{/if}
            {#if favorites.length}
              <h2>Favorites</h2>
              <div class="favorites">
                {#each favorites as session (session.id)}
                  <button onclick={() => openSession(session)}>
                    <img src="/icons/{session.protocol}.svg" alt="" width="18" height="18" />
                    <strong>{session.name}</strong><small>{session.host}</small>
                  </button>
                {/each}
              </div>
            {/if}
            {#if app.news && !picked}<NewsPanel />{/if}
          </div>
          <div class="cards">
            <button onclick={quickForm}>
              <Icon name="bolt" size={20} /><strong>Quick connection</strong><kbd>Ctrl+Shift+K</kbd>
            </button>
            <button onclick={() => sessionForm(null, null)}>
              <Icon name="plus" size={20} /><strong>New session</strong><kbd>Ctrl+Shift+N</kbd>
            </button>
            <button onclick={onpalette}>
              <Icon name="command" size={20} /><strong>Find an action</strong><kbd>Ctrl+Shift+P</kbd>
            </button>
          </div>
        </div>
      </div>
    {/if}
  </div>
  <!-- Below the panes, so that their titles do not move while shells are being picked. -->
  {#if app.live !== null}
    <div class="strip" role="alert" style:--live={color}>
      {#if receiving.length > 1}
        <strong>⚠ Broadcast on in {receiving.length} shells</strong>
        <span class="who" title={names.join(", ")}>
          type in one, it goes to all (passwords included): {names.join(", ")}
          {#if elsewhere}({elsewhere} in other tabs){/if}
        </span>
      {:else}
        <strong><Icon name="broadcast" /> Broadcast</strong>
        <span class="who">press the Broadcast button of at least one more shell to type together</span>
      {/if}
      <select aria-label="Broadcast to" value={app.live} onchange={(e) => startBroadcast(Number(e.currentTarget.value))}>
        <option value={ALL}>All shells</option>
        {#each app.groups as group (group.id)}
          <option value={group.id}>{group.name}</option>
        {/each}
      </select>
      <button title="Ctrl+Shift+M" onclick={stopBroadcast}>Stop</button>
    </div>
  {/if}
  {#if app.broadcast}<BroadcastBar {send} />{/if}
</div>

<style>
  .workspace {
    display: flex;
    flex-direction: column;
    height: 100%;
  }
  .strip {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 4px 8px;
    flex: none;
    background: var(--panel);
    border-top: 3px solid var(--live);
    color: var(--warning);
    white-space: nowrap;
    container-type: inline-size;
  }
  .strip strong {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .strip button {
    flex: none;
  }
  /* The full list of names is in the tooltip of the titles; stopping must stay visible. */
  @container (max-width: 620px) {
    .who {
      display: none;
    }
    .strip select {
      margin-left: auto;
    }
  }
  .strip select {
    width: auto;
    flex: none;
  }
  .who {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .title {
    user-select: none;
    touch-action: none;
  }
  .area {
    flex: 1;
    min-height: 0;
    position: relative;
  }
  .pane {
    position: absolute;
    overflow: hidden;
    flex-direction: column;
    border: 1px solid var(--border);
    background: var(--bg);
  }
  .pane.focused {
    border-color: var(--accent);
  }
  .pane[style*="--live"] {
    border: 2px solid var(--live);
  }
  /* Preview of the drop: never in the way of the pointer. */
  .landing {
    position: absolute;
    inset: 0;
    z-index: 4;
    pointer-events: none;
    background: color-mix(in srgb, var(--accent) 30%, transparent);
    border: 2px solid var(--accent);
  }
  .landing.left {
    right: 50%;
  }
  .landing.right {
    left: 50%;
  }
  .landing.top {
    bottom: 50%;
  }
  .landing.bottom {
    top: 50%;
  }
  header {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 4px 0 8px;
    height: 34px;
    flex: none;
    background: var(--panel);
    border-bottom: 1px solid var(--border);
    white-space: nowrap;
    overflow: hidden;
    cursor: var(--cursor-grab);
    container-type: inline-size;
  }
  .focused header {
    background: var(--selected);
  }
  /* A shell that receives what is typed elsewhere is unmistakable from its title. */
  .pane[style*="--live"] header {
    background: var(--live);
    color: var(--live-text);
  }
  .pane[style*="--live"] header :is(small, button:not(.on)) {
    color: inherit;
  }
  .pane[style*="--live"] header button:not(.on):hover {
    background: rgb(255 255 255 / 0.4);
  }
  .pane[style*="--live"] header .dot {
    box-shadow: 0 0 0 2px #fff;
  }
  .pane[style*="--live"] header .mark {
    display: none;
  }
  .name {
    font-weight: 600;
    min-width: 40px;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  /* Narrow panes keep the name; closing must always be within reach. The other actions are
     also in the menus, and maximising on a double click of the title. */
  @container (max-width: 380px) {
    header small {
      display: none;
    }
    header button {
      min-width: 22px;
      padding: 2px;
    }
  }
  @container (max-width: 270px) {
    header .extra {
      display: none;
    }
  }
  header small {
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
  }
  header button {
    border: none;
    background: transparent;
    min-width: 28px;
    min-height: 26px;
    padding: 2px 4px;
    color: var(--muted);
  }
  header button:hover {
    color: var(--text);
  }
  header button.on {
    background: var(--accent);
    color: var(--accent-text);
  }
  .spacer {
    flex: 1;
  }
  .dot {
    width: 8px;
    height: 8px;
    flex: none;
    border-radius: 50%;
    background: var(--warning);
  }
  .dot.open {
    background: var(--success);
  }
  .dot.closed {
    background: var(--danger);
  }
  .mark {
    width: 10px;
    height: 10px;
    flex: none;
    border-radius: 3px;
  }
  .body {
    background: var(--terminal);
    flex: 1;
    min-height: 0;
    position: relative;
  }
  .gutter {
    position: absolute;
    z-index: 3;
  }
  .gutter.x {
    width: 9px;
    margin-left: -4px;
    cursor: var(--cursor-col-resize);
  }
  .gutter.y {
    height: 9px;
    margin-top: -4px;
    cursor: var(--cursor-row-resize);
  }
  .gutter:hover {
    background: var(--accent);
    opacity: 0.6;
  }
  /* Scrolls in small windows: centring with margins never cuts off the top. */
  .empty {
    height: 100%;
    overflow: auto;
    padding: 24px;
    color: var(--muted);
    container-type: inline-size;
  }
  .home {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 220px;
    align-items: start;
    gap: 24px;
    max-width: 860px;
    margin: 0 auto;
  }
  .about {
    display: flex;
    flex-direction: column;
    gap: 16px;
    min-width: 0;
  }
  .claim {
    display: flex;
    align-items: center;
    gap: 16px;
  }
  .claim img {
    flex: none;
  }
  .empty h1 {
    margin: 0;
    color: var(--text);
    font-size: 1.5rem;
    letter-spacing: -0.02em;
  }
  .claim p {
    margin: 4px 0 0;
  }
  .about > h2 {
    margin: 8px 0 -8px;
    font-size: 0.75rem;
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }
  .cards {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .favorites {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(190px, 1fr));
    gap: 10px;
  }
  .cards button {
    flex-direction: column;
    padding: 16px 10px;
    color: var(--text);
    border-radius: 12px;
  }
  .cards button:hover {
    border-color: var(--accent);
  }
  .favorites button {
    justify-content: flex-start;
    padding: 8px 12px;
    color: var(--text);
    min-width: 0;
    white-space: nowrap;
  }
  .favorites strong {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .favorites small {
    margin-left: auto;
    color: var(--muted);
  }
  /* Too narrow for two columns: the actions go on top, so that they stay in sight. */
  @container (max-width: 560px) {
    .home {
      grid-template-columns: minmax(0, 1fr);
      gap: 16px;
    }
    .cards {
      order: -1;
    }
    /* With a host picked, its details are what must stay in sight. */
    .home.picked .cards {
      order: 0;
    }
    .picked .claim p {
      display: none;
    }
  }
  /* Short or narrow: compact buttons. */
  @media (max-height: 600px), (max-width: 900px) {
    .claim img {
      display: none;
    }
    .empty h1 {
      font-size: 1.2rem;
    }
    .cards {
      gap: 6px;
    }
    .cards button {
      flex-direction: row;
      justify-content: flex-start;
      padding: 8px 12px;
    }
    .cards kbd {
      display: none;
    }
  }
</style>
