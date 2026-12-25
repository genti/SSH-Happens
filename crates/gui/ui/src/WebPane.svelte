<script lang="ts">
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";
  import { openKeepass, unlock } from "./lib/actions";
  import { call, failure, type Id } from "./lib/api";
  import { confirm, message, type Status } from "./lib/store.svelte";
  import { reviewed } from "./lib/sync";
  import { certificateQuestion, placement, type Certificate, type Rect } from "./lib/web";

  let {
    paneKey,
    sessionId,
    shown,
    onstatus,
  }: { paneKey: number; sessionId: Id; shown: boolean; onstatus: (status: Status) => void } = $props();

  let area: HTMLDivElement;
  let error = $state("");

  const failed = (e: unknown) => (error = failure(e).message);

  // The page asked for, and whether it is there to be moved around.
  let opened: Promise<unknown> | null = null;
  let ready = false;
  let opening = false;
  // Id of the opening in progress, to be able to give it up.
  let attempt = 0;

  export async function reconnect() {
    // Asked again while still opening, there would be two pages and two tunnels for one pane.
    if (opening) return;
    opening = true;
    try {
      await again();
    } finally {
      // With the page gone, the next frame opens it and takes the flag again.
      opening = false;
    }
  }

  async function again() {
    error = "";
    onstatus("connecting");
    if (ready) {
      let kept = false;
      if (!(await asked(async () => (kept = await call<boolean>("web_reload", { key: paneKey, sessionId })))))
        return;
      if (kept) return;
      // The way to the page is gone or has changed: it is opened anew.
      await call("web_close", { key: paneKey }).catch(failed);
      ready = false;
    }
    // Nothing to reload after a refusal: it is asked for again.
    opened = null;
  }

  /** A session changed by sync is shown to the user before its address is loaded. */
  async function asked(action: () => Promise<unknown>): Promise<boolean> {
    try {
      await action();
      return true;
    } catch (e) {
      const f = failure(e);
      if (f.kind === "locked" && (await unlock())) return asked(action);
      if (f.kind === "review" && (await reviewed(f.session!, f.message))) return asked(action);
      if (f.kind === "keepass" && (await openKeepass(f.path!, f.keyfile))) return asked(action);
      if (f.kind === "hostkey") void message("SERVER IDENTITY HAS CHANGED", f.message, true);
      failed(e);
      onstatus("closed");
      return false;
    }
  }

  async function certificate(asked: Certificate) {
    const text = certificateQuestion(asked);
    if (asked.stored) {
      onstatus("closed");
      return message("SERVER IDENTITY HAS CHANGED", text, true);
    }
    if (await confirm("Server identity", text, "Accept and save"))
      await call("web_trust", { key: paneKey, sessionId }).catch(failed);
    else onstatus("closed");
  }

  onMount(() => {
    const listening = [
      listen<Certificate>("web-certificate", (e) => {
        if (e.payload.key === paneKey) void certificate(e.payload);
      }),
      listen<number>("web-loaded", (e) => {
        if (e.payload === paneKey) onstatus("open");
      }),
    ];
    // The page is not part of this document: it follows the pane frame by frame, also when
    // the pane only moves, which no observer reports.
    let last = "";
    let frame = 0;
    const follow = () => {
      const rect: Rect | null = placement(area.getBoundingClientRect(), shown);
      const now = JSON.stringify(rect);
      if (!opened && !opening && rect) {
        last = now;
        opening = true;
        opened = Promise.all(listening)
          .then(() => {
            attempt = Math.floor(Math.random() * 2 ** 48);
            return asked(() => call("web_open", { key: paneKey, attempt, sessionId, rect }));
          })
          .then((done) => {
            ready = done;
            // The pane may have moved while the user was being asked.
            last = "";
          })
          .finally(() => (opening = false));
      } else if (ready && now !== last) {
        last = now;
        void call("web_place", { key: paneKey, rect }).catch(failed);
      }
      frame = requestAnimationFrame(follow);
    };
    follow();
    return () => {
      cancelAnimationFrame(frame);
      if (!ready) void call("cancel_connect", { attempt });
      for (const l of listening) void l.then((stop) => stop());
      void opened?.then(() => call("web_close", { key: paneKey }));
    };
  });
</script>

<div class="web" bind:this={area}>
  {#if error}<div class="error" role="alert">{error}</div>{/if}
</div>

<style>
  .web {
    width: 100%;
    height: 100%;
  }
  .error {
    padding: 8px;
  }
</style>
