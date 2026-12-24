<script lang="ts">
  // Vulnerabilities being used in attacks, on the home page.
  import { onMount } from "svelte";
  import { call } from "./lib/api";
  import { app, loadNews } from "./lib/store.svelte";

  onMount(() => void loadNews());
</script>

<section aria-label="Security news">
  <h2>Exploited vulnerabilities <small>latest in the CISA catalogue</small></h2>
  {#if app.newsList}
    <ul>
      {#each app.newsList as item (item.id)}
        <li>
          <button title={item.summary} onclick={() => call("open_cve", { id: item.id })}>
            <span class="when">{item.added}</span>
            <span class="what"><strong>{item.product}</strong> {item.title}</span>
            <small>{item.id}</small>
          </button>
        </li>
      {/each}
    </ul>
  {:else if app.newsError}
    <p>News not available. <button class="ghost" onclick={() => loadNews(true)}>Try again</button></p>
  {:else}
    <p>Loading…</p>
  {/if}
</section>

<style>
  h2 small {
    font-weight: normal;
    text-transform: none;
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  li button {
    display: grid;
    grid-template-columns: 6.5em minmax(0, 1fr) auto;
    gap: 10px;
    width: 100%;
    text-align: left;
    color: var(--text);
  }
  .what {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .when,
  li small {
    color: var(--muted);
  }
</style>
