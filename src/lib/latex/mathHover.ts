// Hover over a formula in a LaTeX file: it is shown typeset, right above the
// code. KaTeX is loaded the first time this happens.

import { hoverTooltip, EditorView } from "@codemirror/view";
import { mathAt, katexSource } from "./mathRanges";
import { loadMath } from "../math/katex";

export interface MathHoverHost {
  /** The document's own commands (`\newcommand`), as KaTeX macros. */
  macros?(): Record<string, string>;
  /** Opens the formula builder on the formula at `pos`; the shortcut is shown beside the button. */
  edit?: { run(view: EditorView, pos: number): void; shortcut: string };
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
              const edit = host.edit;
              if (edit) {
                const row = document.createElement("div");
                row.className = "kx-math-edit";
                const btn = document.createElement("button");
                btn.type = "button";
                btn.textContent = "Edit in formula builder";
                // Keep the editor's focus until the builder opens.
                btn.onmousedown = (e) => e.preventDefault();
                btn.onclick = () => edit.run(view, r.innerFrom);
                const key = document.createElement("kbd");
                key.textContent = edit.shortcut;
                row.append(btn, key);
                dom.append(row);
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
      ".kx-math-edit": { display: "flex", alignItems: "center", justifyContent: "flex-end", gap: "6px", marginTop: "8px", fontFamily: "var(--font-ui)", fontSize: "11.5px", color: "var(--text-muted)" },
      ".kx-math-edit button": {
        padding: "2px 8px",
        border: "1px solid var(--border)",
        borderRadius: "var(--radius-sm)",
        background: "var(--surface)",
        color: "var(--accent)",
        font: "inherit",
        cursor: "pointer",
      },
      ".kx-math-edit button:hover": { background: "var(--hover)" },
      ".kx-math-edit kbd": { fontFamily: "var(--font-ui)", fontSize: "inherit" },
      ".kx-math-error": { fontFamily: "var(--font-ui)", fontSize: "12px", color: "var(--text-muted)", maxWidth: "420px" },
    }),
  ];
}
