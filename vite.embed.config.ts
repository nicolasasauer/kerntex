// Builds the editor page of the Flutter shell (src/embed/ → mobile/assets/editor/):
// one classic script and one stylesheet next to a static index.html.
import { defineConfig } from "vite";

export default defineConfig({
  publicDir: "src/embed/static",
  build: {
    outDir: "mobile/assets/editor",
    // Keeps .gitkeep (the folder is listed in mobile/pubspec.yaml).
    emptyOutDir: false,
    target: "es2022",
    lib: {
      entry: "src/embed/editor.ts",
      formats: ["iife"],
      name: "KernTeXEditor",
      fileName: () => "editor.js",
      cssFileName: "editor",
    },
    chunkSizeWarningLimit: 1500,
  },
});
