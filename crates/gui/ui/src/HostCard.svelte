<script lang="ts">
  // What is needed to sign in to the picked host, ready to copy. The password is never here:
  // the backend puts it on the clipboard by itself.
  import { copyPassword, copyValue } from "./lib/actions";
  import { call, type Login, type Session } from "./lib/api";
  import { openSession } from "./lib/store.svelte";

  let { session }: { session: Session } = $props();

  let login = $state<Login | null>(null);

  $effect(() => {
    const id = session.id;
    login = null;
    void call<Login | null>("login", { sessionId: id }).then(
      // A slower answer about the host picked before is not shown under this one.
      (found) => id === session.id && (login = found),
      () => {},
    );
  });

  const username = $derived(login?.identity.username ?? "");
  const domain = $derived(login?.identity.domain ?? "");
</script>

<section class="card" aria-label="Details of {session.name}">
  <header>
    <img src="/icons/{session.protocol}.svg" alt="" width="22" height="22" />
    <h2>{session.name}</h2>
    <button class="primary" onclick={() => openSession(session)}>Open</button>
  </header>
  <dl>
    <dt>Address</dt>
    <dd class="value">{session.host}</dd>
    <dd><button onclick={() => copyValue("Address", session.host)}>Copy</button></dd>

    <dt>Port</dt>
    <dd class="value">{session.port} <small>{session.protocol.toUpperCase()}</small></dd>
    <dd></dd>

    <dt>User</dt>
    <dd class="value">{username || "—"}</dd>
    <dd>
      <button disabled={!username} aria-label="Copy user name" onclick={() => copyValue("User name", username)}>Copy</button>
    </dd>

    {#if domain}
      <dt>Domain</dt>
      <dd class="value">{domain}</dd>
      <dd><button aria-label="Copy domain" onclick={() => copyValue("Domain", domain)}>Copy</button></dd>
    {/if}

    <dt>Password</dt>
    <dd class="value">
      {#if login?.in_keepass}in KeePass{:else if login?.has_password}<span aria-label="saved">••••••••</span>{:else}not saved{/if}
    </dd>
    <dd>
      <button disabled={!login?.has_password} aria-label="Copy password" onclick={() => copyPassword(session)}>Copy</button>
    </dd>
  </dl>
  {#if login?.profile}<p>Login profile: {login.profile}</p>{/if}
  {#if session.notes}<p class="notes">{session.notes}</p>{/if}
</section>

<style>
  .card {
    border: 1px solid var(--border);
    border-radius: 12px;
    background: var(--panel);
    padding: 14px 16px;
    color: var(--text);
    text-align: left;
  }
  header {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  h2 {
    flex: 1;
    min-width: 0;
    margin: 0;
    font-size: 1.05rem;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  dl {
    display: grid;
    grid-template-columns: max-content minmax(0, 1fr) max-content;
    align-items: center;
    gap: 6px 14px;
    margin: 12px 0 0;
  }
  dt {
    color: var(--muted);
  }
  dd {
    margin: 0;
    min-height: 30px;
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .value {
    display: block;
    min-height: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    user-select: text;
  }
  small,
  p {
    color: var(--muted);
  }
  p {
    margin: 10px 0 0;
  }
  .notes {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    max-height: 6em;
    overflow: auto;
  }
</style>
