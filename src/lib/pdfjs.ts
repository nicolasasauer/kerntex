// pdf.js is ~1 MB: load it once, only when the first PDF is shown.
import { platform } from "./platform.svelte";

type Pdfjs = typeof import("pdfjs-dist");
let pdfjs: Promise<Pdfjs> | null = null;

/**
 * pdf.js uses JavaScript that only recent browsers have. Android's WebView
 * is updated separately from the app and can be years old, so the app uses
 * pdf.js's "legacy" build there (and wherever the WebView lacks newer features).
 * The legacy build still assumes a few newer functions; pdfPolyfills.ts adds
 * them, in the page and in the worker.
 */
function needsLegacy(): boolean {
  return platform.mobile || typeof (Promise as unknown as { withResolvers?: unknown }).withResolvers !== "function";
}

export function loadPdfjs(): Promise<Pdfjs> {
  pdfjs ??= (
    needsLegacy()
      ? // The polyfills first: pdf.js 6's legacy build no longer brings all it uses.
        import("./pdfPolyfills").then(() =>
          Promise.all([import("pdfjs-dist/legacy/build/pdf.mjs"), import("./pdfWorkerLegacy?worker&url")]),
        )
      : Promise.all([import("pdfjs-dist"), import("pdfjs-dist/build/pdf.worker.min.mjs?url")])
  ).then(([lib, worker]) => {
    lib.GlobalWorkerOptions.workerSrc = worker.default;
    return lib as Pdfjs;
  });
  return pdfjs;
}
