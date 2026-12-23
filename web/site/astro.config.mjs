import { defineConfig } from "astro/config";
import tailwindcss from "@tailwindcss/vite";
import sitemap from "@astrojs/sitemap";

export default defineConfig({
  site: "https://capink.pro",
  integrations: [sitemap()],
  // The served CSP is style-src-elem 'self': an inlined <style> is blocked and
  // its rules are silently lost, so every stylesheet must be a file.
  build: { inlineStylesheets: "never" },
  vite: {
    plugins: [tailwindcss()],
  },
});
