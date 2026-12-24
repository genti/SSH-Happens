import { beforeEach, describe, expect, it, vi } from "vitest";

vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {} });
const store = await import("./store.svelte");
const { app } = store;

const pane = (key: number) => ({ key, sessionId: 1, status: "open" as const });

describe("broadcast", () => {
  beforeEach(() => {
    app.tree.sessions = [{ id: 1, protocol: "ssh" }] as typeof app.tree.sessions;
    app.tabs = [
      { key: 100, name: "", panes: [pane(101), pane(102)], focused: 0, layout: "grid", sizes: null, zoomed: false },
      { key: 200, name: "", panes: [pane(201)], focused: 0, layout: "grid", sizes: null, zoomed: false },
    ];
    app.active = 100;
    app.groups = [];
    app.live = null;
    app.target = 0;
  });

  it("starts from the shells picked one by one", () => {
    store.toggleReceiver(101);
    store.toggleReceiver(201);
    expect(store.receiving()).toEqual([101, 201]);
    store.toggleReceiver(101);
    store.toggleReceiver(201);
    expect(app.live).toBeNull();
  });

  it("starts with the shells in view, never silently with every one", () => {
    store.toggleBroadcast();
    expect(store.receiving()).toEqual([101, 102]);
    store.toggleBroadcast();
    expect(app.live).toBeNull();
  });

  it("leaves one shell out of a broadcast to all", () => {
    store.startBroadcast(0);
    store.toggleReceiver(102);
    expect(store.receiving()).toEqual([101, 201]);
  });

  it("stops when the last receiver closes", () => {
    store.toggleReceiver(201);
    store.closePane(201);
    expect(app.live).toBeNull();
  });
});

describe("drag and drop", () => {
  beforeEach(() => {
    app.tabs = [
      { key: 100, name: "", panes: [pane(101)], focused: 0, layout: "grid", sizes: null, zoomed: false },
      { key: 200, name: "", panes: [pane(201)], focused: 0, layout: "grid", sizes: null, zoomed: false },
    ];
    app.active = 100;
  });

  it("puts a terminal on the chosen side of another", () => {
    store.dropPanes([201], 101, "left");
    expect(app.tabs).toHaveLength(1);
    expect(app.tabs[0].panes.map((p) => p.key)).toEqual([201, 101]);
    expect(app.tabs[0].layout).toBe("columns");
    store.dropPanes([201], 101, "bottom");
    expect(app.tabs[0].panes.map((p) => p.key)).toEqual([101, 201]);
    expect(app.tabs[0].layout).toBe("rows");
  });

  it("ignores a terminal dropped on itself", () => {
    store.dropPanes([101], 101, "right");
    expect(app.tabs).toHaveLength(2);
  });
});
