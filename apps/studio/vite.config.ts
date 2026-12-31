import { fileURLToPath } from "node:url";
import react from "@vitejs/plugin-react";
import type { Plugin } from "vite";
import { defineConfig } from "vitest/config";

const POLICY =
  "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; connect-src 'self'; worker-src 'self'; " +
  "frame-src 'self'; img-src 'self' data: blob:; base-uri 'none'; form-action 'none'";

/** Static hosts send no policy, so the page carries it. The local server sends its own. */
const website: Plugin = {
  name: "metabiblos-website",
  transformIndexHtml: {
    order: "post",
    handler: (html) => ({
      html: html.replace("<title>Metabiblos Studio</title>", "<title>Metabiblos: book to HTML</title>"),
      tags: [
        { tag: "meta", attrs: { "http-equiv": "Content-Security-Policy", content: POLICY }, injectTo: "head-prepend" },
        { tag: "meta", attrs: { name: "referrer", content: "no-referrer" }, injectTo: "head" },
        {
          tag: "meta",
          attrs: { name: "description", content: "Turn a book into a web page you can edit, style and read anywhere. Your file never leaves your computer." },
          injectTo: "head",
        },
      ],
    }),
  },
};

// `--mode web` builds the website, where the tab does the server's work. `apps/web/build.py` runs it.
export default defineConfig(({ mode }) => {
  const web = mode === "web";
  return {
    plugins: [react(), ...(web ? [website] : [])],
    base: web ? "./" : "/",
    resolve: { alias: { "#backend": fileURLToPath(new URL(web ? "./src/browser.ts" : "./src/server.ts", import.meta.url)) } },
    // The content security policy forbids inline scripts and data: modules.
    build: { modulePreload: { polyfill: false }, assetsInlineLimit: 0, ...(web ? { outDir: "../web/dist", emptyOutDir: true } : {}) },
    worker: { format: "es" as const },
    test: { environment: "jsdom", include: ["src/**/*.test.ts"] },
  };
});
