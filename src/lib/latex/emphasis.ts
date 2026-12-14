// Bold and italic (Mod+B, Mod+I): the selection goes into \textbf{…} or
// \emph{…} (Typst: *…* and _…_); pressed again on the same text, the
// command comes off. Text only, so it can be tested without an editor.

export type Emphasis = "bold" | "italic";

/** What goes before and after the text, or null for a file type without such markup. */
export function emphasisMarks(path: string, kind: Emphasis): [string, string] | null {
  if (/\.(tex|ltx|sty|cls)$/i.test(path)) return kind === "bold" ? ["\\textbf{", "}"] : ["\\emph{", "}"];
  if (/\.typ$/i.test(path)) return kind === "bold" ? ["*", "*"] : ["_", "_"];
  return null;
}

export interface EmphasisEdit {
  /** Replace [from, to) with `insert` … */
  from: number;
  to: number;
  insert: string;
  /** … and select this afterwards (the text without its marks). */
  selFrom: number;
  selTo: number;
}

/**
 * Wraps `doc[from, to)` in the marks, or takes them off when they are there
 * already: around the selection, or as its first and last part. Nothing
 * selected: the empty marks, with the cursor between them.
 */
export function toggleEmphasis(doc: string, from: number, to: number, [open, close]: [string, string]): EmphasisEdit {
  const sel = doc.slice(from, to);
  if (from >= open.length && doc.slice(from - open.length, from) === open && doc.slice(to, to + close.length) === close && balanced(sel)) {
    return { from: from - open.length, to: to + close.length, insert: sel, selFrom: from - open.length, selTo: to - open.length };
  }
  if (sel.length >= open.length + close.length && sel.startsWith(open) && sel.endsWith(close)) {
    const inner = sel.slice(open.length, sel.length - close.length);
    if (balanced(inner)) return { from, to, insert: inner, selFrom: from, selTo: from + inner.length };
  }
  return { from, to, insert: open + sel + close, selFrom: from + open.length, selTo: to + open.length };
}

/** No brace closes before it opens: `a} and {b` between marks belongs to two commands, not one. */
function balanced(text: string): boolean {
  let depth = 0;
  for (let i = 0; i < text.length; i++) {
    if (text[i] === "\\") i++;
    else if (text[i] === "{") depth++;
    else if (text[i] === "}" && --depth < 0) return false;
  }
  return depth === 0;
}
