<script lang="ts">
  import { Channel } from "@tauri-apps/api/core";
  import { open } from "@tauri-apps/plugin-dialog";
  import { onMount } from "svelte";
  import { openKeepass, unlock } from "./lib/actions";
  import { reviewed } from "./lib/sync";
  import { call, failure, type Id, type Listing, type RemoteEntry, type Step } from "./lib/api";
  import { ask, confirm } from "./lib/store.svelte";

  let { sessionId, title, onclose }: { sessionId: Id; title: string; onclose: () => void } = $props();

  let id = $state<number | null>(null);
  let listing = $state<Listing>({ path: "", entries: [] });
  let path = $state("");
  let local = $state(localStorage.getItem("download-folder") ?? "~");
  let selected = $state<string | null>(null);
  let status = $state("Connecting…");
  let error = $state("");
  let busy = $state(false);
  let step = $state<Step | null>(null);
  let closed = false;
  const ticket = Math.floor(Math.random() * 2 ** 48);

  const chosen = $derived(listing.entries.find((e) => e.name === selected) ?? null);
  const join = (dir: string, name: string) => `${dir.replace(/\/$/, "")}/${name}`;
  const size = (bytes: number) => {
    const units = ["B", "KB", "MB", "GB", "TB"];
    const i = bytes ? Math.min(Math.floor(Math.log2(bytes) / 10), units.length - 1) : 0;
    return `${(bytes / 1024 ** i).toFixed(i ? 1 : 0)} ${units[i]}`;
  };

  function show(next: Listing) {
    listing = next;
    path = next.path;
    selected = null;
  }

  async function connect(): Promise<void> {
    try {
      const opened = await call<{ id: number; listing: Listing }>("files_open", { sessionId, attempt: ticket });
      if (closed) return void call("files_close", { id: opened.id });
      id = opened.id;
      show(opened.listing);
      status = "";
    } catch (e) {
      if (closed) return;
      const f = failure(e);
      if (f.kind === "locked" && (await unlock())) return connect();
      if (f.kind === "review" && (await reviewed(f.session!, f.message))) return connect();
      if (f.kind === "keepass" && (await openKeepass(f.path!, f.keyfile))) return connect();
      status = "";
      error = f.message;
    }
  }

  async function go(to: string) {
    if (id === null || busy) return;
    error = "";
    try {
      show(await call<Listing>("files_list", { id, path: to }));
    } catch (e) {
      error = failure(e).message;
    }
  }

  /** Runs a copy, asking before anything is replaced, then reads the folder again. */
  async function transfer(command: string, args: Record<string, unknown>) {
    if (id === null || busy) return;
    busy = true;
    error = "";
    status = "Copying…";
    const steps = new Channel<Step>();
    steps.onmessage = (s) => (step = s);
    const attempt = (overwrite: boolean) => call<string>(command, { ...args, id, overwrite, steps });
    try {
      try {
        status = await attempt(false);
      } catch (e) {
        const f = failure(e);
        if (f.kind !== "exists" || !(await confirm("Overwrite?", `${f.message}.\nReplace the existing files?`)))
          throw e;
        status = await attempt(true);
      }
    } catch (e) {
      status = "";
      error = failure(e).message;
    } finally {
      busy = false;
      step = null;
      if (id !== null) listing = await call<Listing>("files_list", { id, path: listing.path }).catch(() => listing);
    }
  }

  function download(entry: RemoteEntry) {
    localStorage.setItem("download-folder", local);
    void transfer("files_download", { remote: join(listing.path, entry.name), into: local });
  }

  async function upload(directory: boolean) {
    const picked = await open({ multiple: false, directory });
    if (typeof picked === "string") await transfer("files_upload", { local: picked, into: listing.path });
  }

  async function newFolder() {
    const name = await ask("New remote folder", "Name", false);
    if (!name || id === null) return;
    try {
      await call("files_mkdir", { id, path: join(listing.path, name) });
      await go(listing.path);
    } catch (e) {
      error = failure(e).message;
    }
  }

  async function close() {
    if (busy && !(await confirm("Close?", "The copy in progress will be stopped."))) return;
    onclose();
  }

  onMount(() => {
    void connect();
    return () => {
      closed = true;
      if (id === null) void call("cancel_connect", { attempt: ticket });
      else void call("files_close", { id });
    };
  });
</script>

<div class="overlay" role="presentation" onkeydown={(e) => e.key === "Escape" && void close()}>
  <div class="dialog files" role="dialog" aria-label="Files of {title}">
    <h2>File · {title}</h2>
    <form
      class="line"
      onsubmit={(e) => {
        e.preventDefault();
        void go(path);
      }}
    >
      <button type="button" title="Parent folder" onclick={() => void go(join(listing.path, ".."))}>↑</button>
      <input type="text" aria-label="Remote folder" spellcheck="false" bind:value={path} />
    </form>
    <ul>
      {#each listing.entries as entry (entry.name)}
        <li>
          <button
            class={{ selected: entry.name === selected }}
            onclick={() => (selected = entry.name)}
            ondblclick={() => (entry.dir ? void go(join(listing.path, entry.name)) : download(entry))}
          >
            <span>{entry.dir ? "📁" : "📄"} {entry.name}</span>
            <small>{entry.dir ? "" : size(entry.size)}</small>
          </button>
        </li>
      {/each}
    </ul>
    <label class="line">
      <span>Download to</span>
      <input type="text" spellcheck="false" bind:value={local} />
      <button
        type="button"
        onclick={async () => {
          const picked = await open({ directory: true });
          if (typeof picked === "string") local = picked;
        }}>Browse…</button
      >
    </label>
    <div class="line">
      <button disabled={!chosen || busy} onclick={() => chosen && download(chosen)}>Download</button>
      <button disabled={id === null || busy} onclick={() => void upload(false)}>Upload files…</button>
      <button disabled={id === null || busy} onclick={() => void upload(true)}>Upload folder…</button>
      <button disabled={id === null || busy} onclick={() => void newFolder()}>New folder</button>
      <span class="spacer"></span>
      {#if busy}<button onclick={() => void call("files_cancel", { id })}>Stop</button>{/if}
      <button onclick={() => void close()}>Close</button>
    </div>
    <div role="status">
      {#if step}{step.name}: {size(step.done)} of {size(step.size)}{:else}{status}{/if}
    </div>
    {#if error}<div class="error" role="alert">{error}</div>{/if}
  </div>
</div>

<style>
  .files {
    width: min(760px, 94vw);
  }
  .line {
    display: flex;
    gap: 6px;
    align-items: center;
    margin-bottom: 8px;
  }
  .line input {
    flex: 1;
  }
  .spacer {
    flex: 1;
  }
  ul {
    list-style: none;
    margin: 0 0 8px;
    padding: 0;
    height: 45vh;
    overflow: auto;
    border: 1px solid var(--border);
    border-radius: 6px;
  }
  li button {
    display: flex;
    justify-content: space-between;
    width: 100%;
    border: none;
    border-radius: 0;
    text-align: left;
  }
  li button.selected {
    background: var(--accent);
    color: var(--accent-text);
  }
</style>
