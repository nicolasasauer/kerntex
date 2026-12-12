// Formulas drawn with KaTeX, for the formula builder and the preview on hover.
// Loaded on first use (see katex.ts), so KaTeX and its fonts don't slow down
// the start of the app. Everything stays offline: the fonts come with the app.

import katex from "katex";
import "katex/dist/katex.min.css";

export interface Rendered {
  /** null when KaTeX can't read the formula. */
  html: string | null;
  /** KaTeX's message, without its "KaTeX parse error: " prefix. */
  error: string | null;
}

export interface RenderOptions {
  display?: boolean;
  /** `\newcommand`s of the document, as KaTeX macros (`\R` → `\mathbb{R}`). */
  macros?: Record<string, string>;
  /**
   * Allow `\htmlClass` and `\htmlData` (the builder's clickable empty places and
   * pieces); nothing else from KaTeX's trust list.
   */
  slots?: boolean;
}

export function renderFormula(src: string, opts: RenderOptions = {}): Rendered {
  try {
    const html = katex.renderToString(src, {
      displayMode: opts.display ?? true,
      throwOnError: true,
      strict: "ignore",
      // Copies: KaTeX adds \def'd macros to the object it is given.
      macros: { ...(opts.macros ?? {}) },
      trust: opts.slots ? (ctx) => ctx.command === "\\htmlClass" || ctx.command === "\\htmlData" : false,
      maxExpand: 500,
    });
    return { html, error: null };
  } catch (e) {
    const msg = e instanceof Error ? e.message : String(e);
    return { html: null, error: msg.replace(/^KaTeX parse error:\s*/, "") };
  }
}
