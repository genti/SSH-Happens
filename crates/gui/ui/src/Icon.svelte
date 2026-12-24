<script lang="ts" module>
  // Outlines on a 24×24 grid, drawn with the colour of the text around them.
  const paths = {
    plus: "M12 5v14M5 12h14",
    user: "M12 4a4 4 0 1 0 0 8a4 4 0 1 0 0-8M4 20a8 6 0 0 1 16 0",
    key: "M8 11a4 4 0 1 0 0 8a4 4 0 1 0 0-8M11 12l9-9M16 7l3 3",
    close: "M6 6l12 12M18 6L6 18",
    search: "M11 4a7 7 0 1 0 0 14a7 7 0 1 0 0-14M20 20l-4-4",
    bolt: "M13 3L5 13h6l-1 8l8-10h-6z",
    folderPlus: "M3 7v11a1 1 0 0 0 1 1h16a1 1 0 0 0 1-1V9a1 1 0 0 0-1-1h-8l-2-3H4a1 1 0 0 0-1 1zM12 11v5M9.5 13.5h5",
    more: "M5 12h.01M12 12h.01M19 12h.01",
    command: "M9 9h6v6H9zM9 9H7a2 2 0 1 1 2-2zM15 9V7a2 2 0 1 1 2 2zM15 15h2a2 2 0 1 1-2 2zM9 15v2a2 2 0 1 1-2-2z",
    lock: "M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3",
    unlock: "M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 6.8-1.2",
    sidebar: "M4 5h16v14H4zM9.5 5v14",
    broadcast: "M12 11v.01M8.5 14.5a5 5 0 0 1 0-7M15.5 7.5a5 5 0 0 1 0 7M5.5 17.5a9 9 0 0 1 0-13M18.5 4.5a9 9 0 0 1 0 13M12 13v8",
    files: "M8 4v13M4.5 13.5L8 17l3.5-3.5M16 20V7M12.5 10.5L16 7l3.5 3.5",
    duplicate: "M9 9h11v11H9zM5 15H4V4h11v1",
    reconnect: "M20 11a8 8 0 1 0-2.3 6.3M20 5v6h-6",
    maximize: "M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5",
    grid: "M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z",
    columns: "M4 5h16v14H4zM12 5v14",
    rows: "M4 5h16v14H4zM4 12h16",
    main: "M4 5h16v14H4zM14 5v14M14 12h6",
    gather: "M4 4l5 5M9 4v5H4M20 4l-5 5M15 4v5h5M4 20l5-5M4 15h5v5M20 20l-5-5M20 15h-5v5",
    chevron: "M9 6l6 6l-6 6",
    link: "M10 14a4 4 0 0 0 6 .5l2.5-2.5a4 4 0 0 0-5.7-5.7L11.5 7.6M14 10a4 4 0 0 0-6-.5L5.5 12a4 4 0 0 0 5.7 5.7l1.3-1.3",
    play: "M8 5l11 7l-11 7z",
    trash: "M5 7h14M10 7V4h4v3M7 7l1 13h8l1-13M10 11v5M14 11v5",
    star: "M12 4l2.4 5l5.6.7l-4.1 3.8l1.1 5.5l-5-2.8l-5 2.8l1.1-5.5L4 9.7L9.600 9z",
  };
  export type IconName = keyof typeof paths;
</script>

<script lang="ts">
  let { name, size = 16 }: { name: IconName; size?: number } = $props();
</script>

<svg width={size} height={size} viewBox="0 0 24 24" aria-hidden="true">
  <path d={paths[name]} />
</svg>

<style>
  svg {
    flex: none;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.8;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
