<script lang="ts">
  // A VPN profile: the fields build the command, shown as it will be run.
  import { call, failure } from "./lib/api";
  import { app, refresh, run } from "./lib/store.svelte";
  import { blankVpn, kinds, type Vpn, type VpnKind } from "./lib/vpn";

  let { vpn, onclose }: { vpn: Vpn | null; onclose: () => void } = $props();

  // svelte-ignore state_referenced_locally
  let draft = $state<Vpn>(vpn ? { ...vpn } : blankVpn());
  let preview = $state({ up: "", down: "" });
  let error = $state("");

  const kind = $derived(kinds[draft.kind]);

  $effect(() => {
    const current = $state.snapshot(draft);
    void call<{ up: string; down: string }>("vpn_preview", { vpn: current })
      .then((found) => (preview = found))
      .catch((e) => (error = failure(e).message));
  });

  async function save(event: SubmitEvent) {
    event.preventDefault();
    error = "";
    try {
      await call("save_vpn", { vpn: $state.snapshot(draft) });
      await run(refresh);
      onclose();
    } catch (e) {
      error = failure(e).message;
    }
  }
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && app.dialogs.at(-1)?.kind === "vpn" && onclose()} />

<div class="overlay" role="presentation">
  <div class="dialog" role="dialog" aria-label="VPN profile">
  <form onsubmit={save}>
    <h2>{vpn ? "Edit VPN profile" : "New VPN profile"}</h2>
    <label>Name <input bind:value={draft.name} required /></label>
    <label>
      Type
      <select bind:value={draft.kind}>
        {#each Object.keys(kinds) as key (key)}
          <option value={key}>{kinds[key as VpnKind].label}</option>
        {/each}
      </select>
    </label>
    <ul class="hints">
      {#each kind.hints as hint (hint)}<li>{hint}</li>{/each}
    </ul>
    {#if draft.kind !== "custom"}
      <label>{kind.target} <input bind:value={draft.target} placeholder={kind.example} spellcheck="false" /></label>
      <label>Other options <input bind:value={draft.options} placeholder={kind.options} spellcheck="false" /></label>
    {/if}
    <label>
      Login profile (user and password)
      <select bind:value={draft.profile_id}>
        <option value={null}>(none)</option>
        {#each app.tree.profiles as profile (profile.id)}
          <option value={profile.id}>{profile.name}</option>
        {/each}
      </select>
    </label>
    <label>
      {draft.kind === "custom" ? "Command to connect" : "Command to connect (empty = the one below)"}
      <input bind:value={draft.command} placeholder={preview.up} spellcheck="false" />
    </label>
    <label>
      Command to disconnect
      <input bind:value={draft.down} placeholder={preview.down || "close the client"} spellcheck="false" />
    </label>
    <label>
      Test address (optional)
      <input bind:value={draft.probe} placeholder="host:port that answers only over the VPN" spellcheck="false" />
    </label>
    <p class="run">Will run: <code>{preview.up || "—"}</code></p>
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    <div class="actions">
      <button type="button" onclick={onclose}>Cancel</button>
      <button type="submit" class="primary">Save</button>
    </div>
  </form>
  </div>
</div>

<style>
  label {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin-bottom: 8px;
  }
  .hints {
    margin: 0 0 10px;
    padding-left: 18px;
    color: var(--muted);
    font-size: 0.85rem;
  }
  code {
    overflow-wrap: anywhere;
    user-select: text;
  }
  .error {
    color: var(--danger);
  }
</style>
