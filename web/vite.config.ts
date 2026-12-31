import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { defineConfig, type Plugin } from "vite";

/** The browser tests get the policy that `_headers` puts on scripts, so that
 * they run the workers under it. */
const assetPolicy: Plugin = {
  name: "asset-policy",
  configurePreviewServer(server) {
    const headers = readFileSync(resolve(import.meta.dirname, "public/_headers"), "utf8");
    const policy = /^\/assets\/\*$[\s\S]*?^ {2}Content-Security-Policy: (.*)$/m.exec(headers)![1]!;
    server.middlewares.use((request, response, next) => {
      if (request.url?.includes("/assets/")) {
        const set = response.setHeader.bind(response);
        // The preview sets its own headers later: this one stays.
        set("Content-Security-Policy", policy);
        response.setHeader = (name, value) => (name.toLowerCase() === "content-security-policy" ? response : set(name, value));
      }
      next();
    });
  },
};

export default defineConfig({
  // Relative addresses: the built folder works under any path of any host.
  base: "./",
  plugins: [assetPolicy],
  build: {
    // The site of the project goes beside this folder: scripts/build-site.mjs.
    outDir: "dist/app",
    emptyOutDir: true,
    target: "es2022",
    // No data: addresses and no inline script, for the content security policy.
    assetsInlineLimit: 0,
    modulePreload: { polyfill: false },
    chunkSizeWarningLimit: 2000,
    rolldownOptions: {
      input: {
        sign: resolve(import.meta.dirname, "index.html"),
        editor: resolve(import.meta.dirname, "editor.html"),
        paper: resolve(import.meta.dirname, "paper.html"),
      },
    },
  },
  // The worker of paper.html loads its WebAssembly modules when it needs them.
  worker: { format: "es" },
  // The browser tests run on the built pages with the headers of web/README.md.
  preview: {
    headers: {
      "Content-Security-Policy": "frame-ancestors 'none'",
      "X-Content-Type-Options": "nosniff",
      "Referrer-Policy": "no-referrer",
    },
  },
  // The folder to serve is the app itself, which a host can serve alone.
  // The templates of the editor are the sample documents of the repository.
  server: { fs: { allow: [".."] } },
});
