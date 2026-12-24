<script lang="ts">
  import { focus } from "./lib/focus";
  import { open } from "@tauri-apps/plugin-dialog";
  import { call, failure, type ImportResult } from "./lib/api";
  import { message, refresh, unlocking } from "./lib/store.svelte";

  let { onclose }: { onclose: () => void } = $props();

  let path = $state("");
  let policy = $state("skip");
  let result = $state<ImportResult | null>(null);
  let mapping = $state<Record<string, number | null> | null>(null);
  let error = $state("");

  async function preview() {
    error = "";
    try {
      result = await unlocking(() =>
        call<ImportResult>("import_csv", { path, mapping, policy, dryRun: true }),
      );
      mapping = Object.fromEntries(result.mapping);
    } catch (e) {
      result = null;
      error = failure(e).message;
    }
  }

  async function browse() {
    const chosen = await open({ multiple: false, filters: [{ name: "CSV", extensions: ["csv"] }] });
    if (typeof chosen === "string") {
      path = chosen;
      mapping = null;
      await preview();
    }
  }

  async function confirm() {
    try {
      const done = await unlocking(() =>
        call<ImportResult>("import_csv", { path, mapping, policy, dryRun: false }),
      );
      await refresh();
      onclose();
      message(
        "Import",
        `${done.created} new, ${done.updated} updated, ${done.skipped} skipped, ${done.errors.length} errors` +
          done.errors.map(([line, text]) => `\nline ${line}: ${text}`).join(""),
      );
    } catch (e) {
      error = failure(e).message;
    }
  }
</script>

<div class="overlay" role="presentation" onkeydown={(e) => e.key === "Escape" && onclose()}>
  <div class="dialog wide" role="dialog" aria-label="Import CSV">
    <h2>Import CSV</h2>
    <label class="row">
      <span>File</span>
      <span class="with-button">
        <input {@attach focus} bind:value={path} onchange={() => ((mapping = null), preview())} />
        <button onclick={browse}>Browse…</button>
      </span>
    </label>
    <label class="row">
      <span>Duplicates</span>
      <select bind:value={policy} onchange={() => result && preview()}>
        <option value="skip">Skip</option>
        <option value="overwrite">Overwrite</option>
        <option value="both">Keep both</option>
      </select>
    </label>
    {#if result && mapping}
      <h3>Columns</h3>
      <div class="mapping">
        {#each Object.keys(mapping) as field (field)}
          <label>
            {field}
            <select bind:value={mapping[field]} onchange={preview}>
              <option value={null}>—</option>
              {#each result.headers as header, i (i)}<option value={i}>{header}</option>{/each}
            </select>
          </label>
        {/each}
      </div>
      <h3>Preview ({result.rows} rows)</h3>
      <div class="table">
        <table>
          <thead><tr>{#each result.headers as header, i (i)}<th>{header}</th>{/each}</tr></thead>
          <tbody>
            {#each result.preview as line, i (i)}
              <tr>{#each line as cell, j (j)}<td>{cell}</td>{/each}</tr>
            {/each}
          </tbody>
        </table>
      </div>
      <p>
        {result.created} nuove, {result.updated} aggiornate, {result.skipped} saltate,
        {result.errors.length} errori
      </p>
      {#each result.errors.slice(0, 50) as [line, text] (line + text)}
        <div class="error">line {line}: {text}</div>
      {/each}
    {/if}
    {#if error}<div class="error" role="alert">{error}</div>{/if}
    <div class="actions">
      <button onclick={onclose}>Cancel</button>
      <button
        class="primary"
        disabled={!result || result.created + result.updated === 0}
        onclick={confirm}>Import</button
      >
    </div>
  </div>
</div>

<style>
  .wide {
    width: min(900px, 96vw);
  }
  .mapping {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
    gap: 8px;
  }
  .table {
    overflow: auto;
    max-height: 200px;
  }
  table {
    border-collapse: collapse;
    white-space: nowrap;
  }
  td,
  th {
    border: 1px solid var(--border);
    padding: 2px 8px;
  }
</style>
