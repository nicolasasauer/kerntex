// pdf.js's legacy worker, with the polyfills it needs on old WebViews
// (pdfPolyfills.ts). Built by Vite as its own worker file (pdfjs.ts).
import "./pdfPolyfills";
import "pdfjs-dist/legacy/build/pdf.worker.mjs";
