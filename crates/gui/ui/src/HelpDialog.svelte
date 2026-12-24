<script lang="ts">
  import { focus } from "./lib/focus";
  import { shortcuts, topics } from "./lib/help";
  import { app } from "./lib/store.svelte";

  let { onclose }: { onclose: () => void } = $props();
</script>

<div
  class="overlay"
  role="presentation"
  onkeydown={(e) => e.key === "Escape" && app.dialogs.at(-1)?.kind === "help" && onclose()}
>
  <div class="dialog guide" role="dialog" aria-label="User guide">
    <h2>User guide</h2>
    <div class="text">
      {#each topics as topic (topic.title)}
        <h3>{topic.title}</h3>
        <ul>
          {#each topic.lines as line (line)}<li>{line}</li>{/each}
        </ul>
      {/each}
      <h3>Shortcuts</h3>
      <dl>
        {#each shortcuts as [keys, action] (keys)}
          <dt><kbd>{keys}</kbd></dt>
          <dd>{action}</dd>
        {/each}
      </dl>
    </div>
    <div class="actions">
      <button class="primary" {@attach focus} onclick={onclose}>Close</button>
    </div>
  </div>
</div>

<style>
  .guide {
    width: min(720px, 94vw);
  }
  .text {
    max-height: 65vh;
    overflow: auto;
    user-select: text;
  }
  h3 {
    margin: 14px 0 4px;
    font-size: 1em;
  }
  ul {
    margin: 0;
    padding-left: 20px;
  }
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 4px 14px;
  }
  dd {
    margin: 0;
  }
</style>
