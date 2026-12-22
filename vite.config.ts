import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

// Tauri expects a fixed port; the window loads it in `tauri dev`.
export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,
  server: { port: 1420, strictPort: true, watch: { ignored: ["**/src-tauri/**", "**/.testhome/**", "**/shots/**"] } },
  build: { target: "es2022", cssMinify: true, chunkSizeWarningLimit: 600, rolldownOptions: { input: ["index.html", "editor.html"] } },
});
