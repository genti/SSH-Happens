<script lang="ts">
  import { open, save } from "@tauri-apps/plugin-dialog";
  import { failure } from "./lib/api";
  import { closeDialog, unlocking, type Dialog, type Field } from "./lib/store.svelte";

  let { dialog }: { dialog: Extract<Dialog, { kind: "form" }> } = $props();

  let error = $state("");
  let busy = $state(false);
  let element: HTMLFormElement;

  const fields = $derived(dialog.fields.filter((f) => !f.visible || f.visible(dialog.values)));

  $effect(() => {
    // First control of the dialog. A bare question defaults to "cancel": a stray Enter must
    // not accept a server identity or delete something.
    (
      element.querySelector<HTMLElement>("input, select") ??
      element.querySelector<HTMLElement>(".actions button")
    )?.focus();
  });

  async function browse(field: Field) {
    const path =
      field.type === "savefile"
        ? await save()
        : await open({ multiple: false, directory: field.type === "folder" });
    if (typeof path === "string") dialog.values[field.key] = path;
  }

  async function submit(event: Event) {
    event.preventDefault();
    if (busy) return;
    busy = true;
    error = "";
    try {
      await unlocking(async () => dialog.submit(dialog.values));
      closeDialog(dialog);
    } catch (e) {
      error = e instanceof Error ? e.message : failure(e).message;
    } finally {
      busy = false;
    }
  }

  // Enter on a list does not submit by itself.
  function enter(event: KeyboardEvent) {
    if (event.key === "Enter" && event.target instanceof HTMLSelectElement) {
      event.preventDefault();
      element.requestSubmit();
    }
  }

  function cancel() {
    closeDialog(dialog);
    dialog.dismiss();
  }
</script>

<div class="overlay" role="presentation" onkeydown={(e) => e.key === "Escape" && cancel()}>
  <form class={["dialog", { danger: dialog.danger }]} bind:this={element} onsubmit={submit}>
    <h2>{dialog.title}</h2>
    {#if dialog.message}<p>{dialog.message}</p>{/if}
    {#each fields as field (field.key)}
      <label class="row">
        <span>{field.label}</span>
        {#if field.type === "select"}
          <select bind:value={dialog.values[field.key]} onkeydown={enter}>
            {#each field.options ?? [] as option (option.value)}
              <option value={option.value}>{option.label}</option>
            {/each}
          </select>
        {:else if field.type === "checkbox"}
          <input type="checkbox" bind:checked={dialog.values[field.key] as boolean} />
        {:else if field.type === "file" || field.type === "savefile" || field.type === "folder"}
          <span class="with-button">
            <input type="text" bind:value={dialog.values[field.key]} />
            <button type="button" onclick={() => browse(field)}>Browse…</button>
          </span>
        {:else}
          <input
            type={field.type === "password" ? "password" : "text"}
            inputmode={field.type === "number" ? "numeric" : undefined}
            autocomplete="off"
            spellcheck="false"
            bind:value={dialog.values[field.key]}
          />
        {/if}
      </label>
    {/each}
    {#if error}<div class="error" role="alert">{error}</div>{/if}
    <div class="actions">
      {#if dialog.cancel}<button type="button" onclick={cancel}>{dialog.cancel}</button>{/if}
      <button type="submit" class="primary" disabled={busy}>{dialog.ok}</button>
    </div>
  </form>
</div>
