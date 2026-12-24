/// <reference types="vitest/config" />
import { readFileSync } from "node:fs";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig } from "vite";

// The version is written only in the workspace Cargo.toml.
const cargo = readFileSync(new URL("../../../Cargo.toml", import.meta.url), "utf8");
const version = /^version = "([^"]+)"/m.exec(cargo)![1];

export default defineConfig({
  plugins: [
    svelte(),
    { name: "app-version", transformIndexHtml: (html) => html.replaceAll("%APP_VERSION%", version) },
  ],
  define: { __APP_VERSION__: JSON.stringify(version) },
  clearScreen: false,
  server: { port: 5173, strictPort: true },
  build: { target: "es2022", chunkSizeWarningLimit: 700 },
  // The theme test reads the stylesheet.
  test: { css: true },
});
