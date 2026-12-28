import { svelte } from "@sveltejs/vite-plugin-svelte";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";

const web = fileURLToPath(new URL("../web", import.meta.url));
// The workshop server also gives the API and the machine model files.
const backend = process.env.MILLROOM_URL || "http://127.0.0.1:8791";
const files = ["/api", "/elite.json", "/elite.bin", "/reference.json", "/reference.bin", "/setup-geometry.json", "/table-frame.json", "/rotary-box.json", "/guide.md", "/sources.json"];

// Fixed file names: the server sends no-store, and each deploy then replaces the files of the last one.
const names = {
  entryFileNames: "assets/[name].js",
  chunkFileNames: "assets/[name].js",
  assetFileNames: "assets/[name][extname]",
};

export default defineConfig({
  base: "/next/",
  plugins: [svelte()],
  resolve: { alias: { $web: web } },
  build: {
    outDir: "../web/next",
    emptyOutDir: true,
    target: "es2022",
    chunkSizeWarningLimit: 1500,
    rollupOptions: { output: names },
  },
  worker: { format: "es", rollupOptions: { output: names } },
  server: {
    fs: { allow: ["..", web] },
    // The server only answers its own host and origin.
    proxy: Object.fromEntries(files.map((path) => [path, {
      target: backend,
      changeOrigin: true,
      configure: (proxy) => proxy.on("proxyReq", (req) => req.removeHeader("origin")),
    }])),
  },
});
