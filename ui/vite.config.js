import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { bundledNotices } from "./build-notices.mjs";

export default defineConfig({
  plugins: [
    svelte(),
    {
      name: "fluo-notices",
      apply: "build",
      generateBundle(_, bundle) {
        this.emitFile({ type: "asset", fileName: "NOTICES.txt", source: bundledNotices(bundle) });
      },
    },
  ],
  build: {
    rollupOptions: {
      output: {
        // Keep the shared dictionary bundled locally and separate from the application code.
        manualChunks(id) {
          if (id.endsWith("/src/messages.json")) return "translations";
        },
      },
    },
  },
});
