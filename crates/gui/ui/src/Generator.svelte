<script lang="ts">
  import { focus } from "./lib/focus";
  import { call, failure } from "./lib/api";
  import { notify } from "./lib/store.svelte";

  let { onclose }: { onclose: () => void } = $props();

  const options = $state({
    mode: "password",
    length: 20,
    lowercase: true,
    uppercase: true,
    digits: true,
    symbols: true,
    exclude_ambiguous: false,
    words: 6,
    separator: "-",
    capitalize: false,
    digit: false,
  });
  let value = $state("");
  let bits = $state(0);
  let error = $state("");

  async function generate() {
    try {
      const result = await call<{ value: string; entropy_bits: number }>("generate", {
        options: { ...options },
      });
      value = result.value;
      bits = result.entropy_bits;
      error = "";
    } catch (e) {
      value = "";
      error = failure(e).message;
    }
  }

  async function copy() {
    const delay = await call<number>("copy_text", { text: value });
    notify(delay ? `Copied: clipboard cleared in ${delay} s` : "Copied");
  }

  $effect(() => {
    void generate();
  });
</script>

<div class="overlay" role="presentation" onkeydown={(e) => e.key === "Escape" && onclose()}>
  <div class="dialog" role="dialog" aria-label="Password generator">
    <h2>Password generator</h2>
    <label class="row">
      <span>Type</span>
      <select {@attach focus} bind:value={options.mode}>
        <option value="password">Password</option>
        <option value="passphrase">Passphrase</option>
      </select>
    </label>
    {#if options.mode === "password"}
      <label class="row">
        <span>Length</span>
        <input type="number" min="4" max="256" bind:value={options.length} />
      </label>
      <label class="row"><span>Lowercase</span><input type="checkbox" bind:checked={options.lowercase} /></label>
      <label class="row"><span>Uppercase</span><input type="checkbox" bind:checked={options.uppercase} /></label>
      <label class="row"><span>Digits</span><input type="checkbox" bind:checked={options.digits} /></label>
      <label class="row"><span>Symbols</span><input type="checkbox" bind:checked={options.symbols} /></label>
      <label class="row">
        <span>Exclude ambiguous</span><input type="checkbox" bind:checked={options.exclude_ambiguous} />
      </label>
    {:else}
      <label class="row"><span>Words</span><input type="number" min="3" max="20" bind:value={options.words} /></label>
      <label class="row"><span>Separator</span><input bind:value={options.separator} /></label>
      <label class="row">
        <span>Capitalize words</span><input type="checkbox" bind:checked={options.capitalize} />
      </label>
      <label class="row"><span>One digit</span><input type="checkbox" bind:checked={options.digit} /></label>
    {/if}
    {#if error}
      <div class="error">{error}</div>
    {:else}
      <p><code>{value}</code></p>
      <p>Entropy: {Math.round(bits)} bits</p>
    {/if}
    <div class="actions">
      <button onclick={onclose}>Close</button>
      <button onclick={generate}>Regenerate</button>
      <button class="primary" disabled={!value} onclick={copy}>Copy</button>
    </div>
  </div>
</div>
