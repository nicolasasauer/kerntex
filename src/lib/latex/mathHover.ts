// Hover over a formula in a LaTeX file: it is shown typeset, right above the
// code. KaTeX is loaded the first time this happens.

import { hoverTooltip, EditorView } from "@codemirror/view";
import { mathAt, katexSource } from "./mathRanges";
import { loadMath } from "../math/katex";

export interface MathHoverHost {
  /** The document's own commands (`\newcommand`), as KaTeX macros. */
  macros?(): Record<string, string>;
  /** A line under the formula, e.g. how to edit it. */
  hint?(): string | null;
}

export function mathHover(host: MathHoverHost = {}) {
  return [
    hoverTooltip(
      async (view, pos) => {
        const doc = view.state.doc.toString();
        const r = mathAt(doc, pos);
        if (!r) return null;
        const src = katexSource(doc, r);
        if (!src) return null;
        const { renderFormula } = await loadMath();
        const out = renderFormula(src, { display: r.display, macros: host.macros?.() });
        return {
          pos: r.from,
          end: r.to,
          above: true,
          create() {
            const dom = document.createElement("div");
            dom.className = "kx-math-tip";
            if (out.html) {
              dom.innerHTML = out.html;
              const hint = host.hint?.();
              if (hint) {
                const p = document.createElement("div");
                p.className = "kx-math-hint";
                p.textContent = hint;
                dom.append(p);
              }
            } else {
              dom.classList.add("kx-math-error");
              dom.textContent = `Can't show this formula: ${out.error}`;
            }
            return { dom };
          },
        };
      },
      { hoverTime: 350 },
    ),
    EditorView.theme({
      ".kx-math-tip": { padding: "10px 14px", maxWidth: "min(640px, 80vw)", overflowX: "auto", fontSize: "1.15em", color: "var(--text)" },
      ".kx-math-tip .katex-display": { margin: "0" },
      ".kx-math-hint": { marginTop: "6px", fontFamily: "var(--font-ui)", fontSize: "11px", color: "var(--text-muted)", textAlign: "right" },
      ".kx-math-error": { fontFamily: "var(--font-ui)", fontSize: "12px", color: "var(--text-muted)", maxWidth: "420px" },
    }),
  ];
}
