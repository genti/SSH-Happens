<script lang="ts">
  import { Channel } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import { openKeepass, unlock } from "./lib/actions";
  import { reviewed } from "./lib/sync";
  import { call, failure, type Id } from "./lib/api";
  import { remotePoint, scancode } from "./lib/keyboard";
  import { message, quickOf, type Status } from "./lib/store.svelte";

  let {
    sessionId,
    focused,
    covered,
    onstatus,
    onlogout,
  }: {
    sessionId: Id;
    focused: boolean;
    covered: boolean;
    onstatus: (status: Status) => void;
    onlogout: () => void;
  } = $props();

  type Note =
    | { type: "size"; width: number; height: number }
    | { type: "closed"; reason: string | null };

  let area: HTMLDivElement;
  let canvas: HTMLCanvasElement;
  let text = $state("");
  let closed = $state(false);
  let connection: number | null = null;
  let attempt = 0;
  let opening: number | null = null;
  // Events are sent one after the other, so they arrive in order.
  let queue: Promise<unknown> = Promise.resolve();
  let pointer: { x: number; y: number } | null = null;

  function send(event: Record<string, unknown>) {
    const id = connection;
    if (id !== null) queue = queue.then(() => call("desktop_input", { id, event })).catch(() => {});
  }

  /** Offers the local clipboard, in order with the keys: a paste finds it already there. */
  function share() {
    const id = connection;
    if (id !== null) queue = queue.then(() => call("desktop_clipboard", { id })).catch(() => {});
  }

  function draw(buffer: ArrayBuffer) {
    const [x, y, width, height] = new Uint16Array(buffer, 0, 4);
    const pixels = new Uint8ClampedArray(buffer, 8);
    canvas.getContext("2d")?.putImageData(new ImageData(pixels, width, height), x, y);
  }

  async function connect() {
    closed = false;
    onstatus("connecting");
    text = "Connecting…";
    const mine = ++attempt;
    const ticket = Math.floor(Math.random() * 2 ** 48);
    const output = new Channel<Note | ArrayBuffer>();
    // The picture can arrive before `desktop_open` returns the id to confirm it with.
    let waiting = 0;
    let remote: number | null = null;
    const confirm = () => {
      for (; remote !== null && waiting > 0; waiting--) void call("desktop_drawn", { id: remote });
    };
    output.onmessage = (event) => {
      if (mine !== attempt) return;
      if (event instanceof ArrayBuffer) {
        draw(event);
        waiting++;
        confirm();
      } else if (event.type === "size") {
        canvas.width = event.width;
        canvas.height = event.height;
        text = "";
      } else {
        connection = null;
        closed = true;
        text = event.reason ?? "Session closed.";
        onstatus("closed");
        // Without a reason it was not an error: the user signed out.
        if (event.reason === null) onlogout();
      }
    };
    opening = ticket;
    try {
      // The remote screen is as large as the pane is now.
      const scale = window.devicePixelRatio || 1;
      const id = await call<number>("desktop_open", {
        sessionId,
        quick: quickOf(sessionId),
        attempt: ticket,
        width: Math.round(area.clientWidth * scale),
        height: Math.round(area.clientHeight * scale),
        output,
      });
      if (mine !== attempt) await call("desktop_close", { id });
      else {
        connection = remote = id;
        onstatus("open");
        confirm();
        share();
      }
    } catch (error) {
      if (mine !== attempt) return;
      const f = failure(error);
      if (f.kind === "locked" && (await unlock())) return connect();
      if (f.kind === "review" && (await reviewed(f.session!, f.message))) return connect();
      if (f.kind === "keepass" && (await openKeepass(f.path!, f.keyfile))) return connect();
      if (f.kind === "hostkey") message("SERVER IDENTITY HAS CHANGED", f.message, true);
      text = f.message;
      closed = true;
      onstatus("closed");
    }
  }

  async function disconnect() {
    attempt++;
    if (opening !== null) void call("cancel_connect", { attempt: opening });
    opening = null;
    const id = connection;
    connection = null;
    if (id !== null) await call("desktop_close", { id });
  }

  export async function reconnect() {
    await disconnect();
    await connect();
  }

  function move(event: MouseEvent) {
    const point = remotePoint(event.clientX, event.clientY, canvas.getBoundingClientRect(), canvas);
    if (point.x === pointer?.x && point.y === pointer.y) return;
    pointer = point;
    send({ type: "move", ...point });
  }

  function button(event: PointerEvent, down: boolean) {
    if (event.button > 2) return;
    event.preventDefault();
    canvas.focus();
    if (down) canvas.setPointerCapture(event.pointerId);
    move(event);
    send({ type: "button", button: event.button, down });
  }

  function wheel(event: WheelEvent) {
    event.preventDefault();
    move(event);
    // A notch is 120 units; up and right are positive.
    if (event.deltaY) send({ type: "wheel", vertical: true, units: event.deltaY < 0 ? 120 : -120 });
    if (event.deltaX) send({ type: "wheel", vertical: false, units: event.deltaX > 0 ? 120 : -120 });
  }

  function key(event: KeyboardEvent, down: boolean) {
    const found = scancode(event.code);
    if (!found || (event.ctrlKey && event.shiftKey && down)) return;
    event.preventDefault();
    send({ type: "key", ...found, down });
  }

  onMount(() => {
    canvas.addEventListener("wheel", wheel, { passive: false });
    void connect();
    return () => void disconnect();
  });

  $effect(() => {
    if (focused && !covered) canvas?.focus();
  });
</script>

<!-- Coming back from another program, where something may have been copied. -->
<svelte:window onfocus={() => document.activeElement === canvas && share()} />

<div class="desktop" bind:this={area}>
  <canvas
    bind:this={canvas}
    tabindex="0"
    aria-label="Remote desktop"
    onpointermove={move}
    onpointerenter={share}
    onfocus={share}
    onpointerdown={(e) => button(e, true)}
    onpointerup={(e) => button(e, false)}
    onkeydown={(e) => key(e, true)}
    onkeyup={(e) => key(e, false)}
    onblur={() => send({ type: "release" })}
    oncontextmenu={(e) => e.preventDefault()}
  ></canvas>
  {#if text}
    <div class="note" role="status">
      <p>{text}</p>
      {#if closed}<button onclick={() => void connect()}>Reconnect</button>{/if}
    </div>
  {/if}
</div>

<style>
  .desktop {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    background: #000;
  }
  canvas {
    max-width: 100%;
    max-height: 100%;
    outline: none;
  }
  .note {
    position: absolute;
    max-width: 80%;
    padding: 10px 16px;
    border-radius: 8px;
    background: var(--panel);
    text-align: center;
    overflow-wrap: anywhere;
  }
</style>
