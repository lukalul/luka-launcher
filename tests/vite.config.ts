// Builds the editor's tests for Node; `npm test` runs them.
import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";
export default defineConfig({ plugins: [svelte()], build: { ssr: true, rolldownOptions: { input: ["tests/editor/time.ts", "tests/editor/people.ts", "tests/editor/sync.ts", "tests/editor/points.ts", "tests/editor/export.ts"] }, outDir: "node_modules/.cache/tests", emptyOutDir: true } });
