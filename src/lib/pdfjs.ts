// pdf.js is ~1 MB: load it once, only when the first PDF is shown.
import { platform } from "./platform.svelte";

type Pdfjs = typeof import("pdfjs-dist");
let pdfjs: Promise<Pdfjs> | null = null;

/**
 * pdf.js 5 uses JavaScript that only recent browsers have. Android's WebView
 * is updated separately from the app and can be years old, so the app uses
 * pdf.js's "legacy" build there (and wherever the WebView lacks newer features).
 */
function needsLegacy(): boolean {
  return platform.mobile || typeof (Promise as unknown as { withResolvers?: unknown }).withResolvers !== "function";
}

export function loadPdfjs(): Promise<Pdfjs> {
  pdfjs ??= (
    needsLegacy()
      ? Promise.all([import("pdfjs-dist/legacy/build/pdf.mjs"), import("pdfjs-dist/legacy/build/pdf.worker.min.mjs?url")])
      : Promise.all([import("pdfjs-dist"), import("pdfjs-dist/build/pdf.worker.min.mjs?url")])
  ).then(([lib, worker]) => {
    lib.GlobalWorkerOptions.workerSrc = worker.default;
    return lib as Pdfjs;
  });
  return pdfjs;
}
