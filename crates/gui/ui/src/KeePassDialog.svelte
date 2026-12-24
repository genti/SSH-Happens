<script lang="ts">
  import { onMount } from "svelte";
  import { call, failure } from "./lib/api";
  import { focus } from "./lib/focus";
  import { groups, visible, type KeePassEntry } from "./lib/keepass";
  import { app, form, notify } from "./lib/store.svelte";

  let { onclose }: { onclose: () => void } = $props();

  interface File {
    path: string;
    entries: KeePassEntry[];
  }

  // Only where the file is, to propose it the next time.
  const REMEMBERED = "keepass-path";

  let files = $state<File[]>([]);
  let path = $state("");
  let group = $state("");
  let search = $state("");

  const file = $derived(files.find((f) => f.path === path) ?? files[0]);
  const tree = $derived(file ? groups(file.entries) : []);
  const rows = $derived(file ? visible(file.entries, group, search) : []);

  async function reload(select = "") {
    files = await call<File[]>("keepass_files");
    path = files.find((f) => f.path === select)?.path ?? files[0]?.path ?? "";
    group = "";
  }

  function open() {
    form({
      title: "Open a KeePass file",
      message: "The file is only read, and is closed when you lock the application.",
      ok: "Open",
      fields: [
        { key: "path", label: ".kdbx file", type: "file" },
        { key: "password", label: "File password", type: "password" },
        { key: "keyfile", label: "Keyfile (optional)", type: "file" },
      ],
      values: { path: localStorage.getItem(REMEMBERED) ?? "", password: "", keyfile: "" },
      submit: async (v) => {
        await call("keepass_open", {
          path: v.path,
          password: v.password,
          keyfile: v.keyfile || null,
        });
        localStorage.setItem(REMEMBERED, String(v.path));
        await reload();
        // The backend may have expanded "~": the last one opened is the one asked for.
        path = files[files.length - 1]?.path ?? "";
      },
    });
  }

  async function copy(entry: KeePassEntry, password: boolean) {
    try {
      const delay = await call<number>("keepass_copy", { path: file.path, uuid: entry.uuid, password });
      const what = password ? "Password" : "User name";
      notify(delay ? `${what} copied, cleared in ${delay} s` : `${what} copied`);
    } catch (error) {
      notify(failure(error).message);
      await reload();
    }
  }

  async function close() {
    await call("keepass_close", { path: file.path });
    await reload();
  }

  onMount(async () => {
    await reload();
    if (!files.length) open();
  });
</script>

<div
  class="overlay"
  role="presentation"
  onkeydown={(e) => e.key === "Escape" && app.dialogs.at(-1)?.kind === "keepass" && onclose()}
>
  <div class="dialog keepass" role="dialog" aria-label="KeePass">
    <header>
      <h2>KeePass</h2>
      {#if files.length > 1}
        <select aria-label="File" bind:value={path} onchange={() => (group = "")}>
          {#each files as f (f.path)}<option value={f.path}>{f.path}</option>{/each}
        </select>
      {:else if file}
        <small>{file.path}</small>
      {/if}
      <input type="search" placeholder="Search" aria-label="Search" bind:value={search} {@attach focus} />
    </header>
    {#if file}
      <div class="browser">
        <ul class="groups" aria-label="Groups">
          <li><button class={{ current: !group && !search }} onclick={() => ((group = ""), (search = ""))}>All</button></li>
          {#each tree as name (name)}
            <li>
              <button
                class={{ current: group === name && !search }}
                style:padding-left="{8 + 14 * (name.split("/").length - 1)}px"
                title={name}
                onclick={() => ((group = name), (search = ""))}>{name.split("/").at(-1)}</button
              >
            </li>
          {/each}
        </ul>
        <div class="entries">
          <table>
            <thead>
              <tr><th scope="col">Title</th><th scope="col">User</th><th scope="col">URL</th><th></th></tr>
            </thead>
            <tbody>
              {#each rows as entry (entry.uuid)}
                <tr>
                  <td title={entry.group}>{entry.title}</td>
                  <td>{entry.username}</td>
                  <td>{entry.url}</td>
                  <td class="buttons">
                    <button disabled={!entry.username} onclick={() => copy(entry, false)}>User</button>
                    <button onclick={() => copy(entry, true)}>Password</button>
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
          {#if !rows.length}<p>No entries.</p>{/if}
        </div>
      </div>
    {:else}
      <p>No file open.</p>
    {/if}
    <div class="actions">
      <button onclick={open}>Open file…</button>
      {#if file}<button onclick={close}>Close file</button>{/if}
      <button class="primary" onclick={onclose}>Done</button>
    </div>
  </div>
</div>

<style>
  .keepass {
    width: min(940px, 96vw);
  }
  header {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  header h2 {
    margin: 0;
  }
  header small {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  header input {
    margin-left: auto;
  }
  .browser {
    display: grid;
    grid-template-columns: 210px 1fr;
    gap: 10px;
    height: 55vh;
    margin: 10px 0;
  }
  .groups,
  .entries {
    overflow: auto;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .groups button {
    width: 100%;
    border: none;
    background: none;
    text-align: left;
  }
  .groups button.current {
    background: var(--accent);
    color: #fff;
  }
  table {
    width: 100%;
    border-collapse: collapse;
  }
  th,
  td {
    max-width: 220px;
    overflow: hidden;
    padding: 5px 6px;
    border-bottom: 1px solid var(--border);
    text-align: left;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .buttons {
    max-width: none;
    text-align: right;
  }
</style>
