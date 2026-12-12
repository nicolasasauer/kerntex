// Where the formulas in a LaTeX document are: `$…$`, `$$…$$`, `\(…\)`,
// `\[…\]` and the math environments (equation, align …). Used for the
// formula preview on hover and by the formula builder (is the cursor inside
// a formula?). Comments, escaped dollars and verbatim text are skipped.
//
// Free of imports, so scripts/formula.test.mjs can load it.

export interface MathRange {
  /** The whole formula, delimiters included. */
  from: number;
  to: number;
  /** Only what is between the delimiters. */
  innerFrom: number;
  innerTo: number;
  display: boolean;
  /** The environment (`align*` …), or null for `$`, `\(` and `\[`. */
  env: string | null;
}

const MATH_ENVS = new Set([
  "equation", "equation*", "align", "align*", "alignat", "alignat*", "gather", "gather*",
  "multline", "multline*", "flalign", "flalign*", "eqnarray", "eqnarray*", "math", "displaymath",
]);
const VERBATIM_ENVS = new Set(["verbatim", "verbatim*", "lstlisting", "minted", "comment", "Verbatim"]);

/** Every formula in `doc`, in order. A formula that is never closed is left out. */
export function mathRanges(doc: string): MathRange[] {
  const out: MathRange[] = [];
  const n = doc.length;
  let i = 0;
  while (i < n) {
    const c = doc[i];
    if (c === "%") {
      const nl = doc.indexOf("\n", i);
      i = nl < 0 ? n : nl + 1;
      continue;
    }
    if (c === "\\") {
      const next = doc[i + 1];
      if (next === "(" || next === "[") {
        const close = next === "(" ? "\\)" : "\\]";
        const end = findClose(doc, i + 2, close);
        if (end < 0) { i += 2; continue; }
        out.push({ from: i, to: end + 2, innerFrom: i + 2, innerTo: end, display: next === "[", env: null });
        i = end + 2;
        continue;
      }
      const begin = /^\\begin\{([a-zA-Z*]+)\}/.exec(doc.slice(i, i + 40));
      if (begin) {
        const env = begin[1];
        const endTag = `\\end{${env}}`;
        if (VERBATIM_ENVS.has(env)) {
          const end = doc.indexOf(endTag, i + begin[0].length);
          i = end < 0 ? n : end + endTag.length;
          continue;
        }
        if (MATH_ENVS.has(env)) {
          const innerFrom = i + begin[0].length;
          const end = findClose(doc, innerFrom, endTag);
          if (end < 0) { i = innerFrom; continue; }
          out.push({ from: i, to: end + endTag.length, innerFrom, innerTo: end, display: env !== "math", env });
          i = end + endTag.length;
          continue;
        }
      }
      // \verb|…|: skip its argument.
      const verb = /^\\verb\*?(.)/.exec(doc.slice(i, i + 7));
      if (verb) {
        const end = doc.indexOf(verb[1], i + verb[0].length);
        i = end < 0 ? n : end + 1;
        continue;
      }
      i += 2; // \$, \%, \\ and any other command: never a delimiter
      continue;
    }
    if (c === "$") {
      const double = doc[i + 1] === "$";
      const open = double ? 2 : 1;
      const end = findClose(doc, i + open, double ? "$$" : "$");
      if (end < 0) { i += open; continue; }
      out.push({ from: i, to: end + open, innerFrom: i + open, innerTo: end, display: double, env: null });
      i = end + open;
      continue;
    }
    i++;
  }
  return out;
}

/** Offset of `close` after `from`, skipping escapes and comments; -1 if missing. Inline `$` ends at a blank line. */
function findClose(doc: string, from: number, close: string): number {
  for (let i = from; i < doc.length; i++) {
    const c = doc[i];
    if (c === "\\") {
      if (doc.startsWith(close, i)) return i;
      i++;
      continue;
    }
    if (c === "%") {
      const nl = doc.indexOf("\n", i);
      if (nl < 0) return -1;
      i = nl;
      continue;
    }
    if (close === "$" && c === "\n" && /^\n[ \t]*\n/.test(doc.slice(i, i + 40))) return -1;
    if (doc.startsWith(close, i)) return i;
  }
  return -1;
}

/** The formula `pos` is in (delimiters count as inside), or null. */
export function mathAt(doc: string, pos: number): MathRange | null {
  for (const r of mathRanges(doc)) {
    if (r.from > pos) break;
    if (pos >= r.from && pos <= r.to) return r;
  }
  return null;
}

/**
 * The formula's source in a form KaTeX shows: labels and numbering commands
 * removed, and the multi-line environments turned into their inline forms
 * (`align` → `aligned`).
 */
export function katexSource(doc: string, r: MathRange): string {
  let s = doc.slice(r.innerFrom, r.innerTo);
  s = s.replace(/(^|[^\\])%.*$/gm, "$1"); // comments
  s = s.replace(/\\(label|tag\*?)\{[^}]*\}|\\(nonumber|notag)\b/g, "");
  const env = r.env?.replace("*", "") ?? null;
  if (env === "align" || env === "flalign" || env === "eqnarray") s = `\\begin{aligned}${s}\\end{aligned}`;
  else if (env === "alignat") s = `\\begin{alignedat}${s}\\end{alignedat}`;
  else if (env === "gather" || env === "multline") s = `\\begin{gathered}${s}\\end{gathered}`;
  return s.trim();
}

/**
 * The formulas of a Typst document: `$…$`, display when there is space just
 * inside both dollars. Skips `\$`, comments, raw text and strings inside a formula.
 */
export function typstMathRanges(doc: string): MathRange[] {
  const out: MathRange[] = [];
  const n = doc.length;
  for (let i = 0; i < n; i++) {
    const c = doc[i];
    if (c === "\\") { i++; continue; }
    if (c === "/" && doc[i + 1] === "/") { const nl = doc.indexOf("\n", i); i = nl < 0 ? n : nl; continue; }
    if (c === "/" && doc[i + 1] === "*") { const e = doc.indexOf("*/", i + 2); i = e < 0 ? n : e + 1; continue; }
    if (c === "`") {
      const ticks = /^`+/.exec(doc.slice(i))![0];
      const e = doc.indexOf(ticks, i + ticks.length);
      i = e < 0 ? n : e + ticks.length - 1;
      continue;
    }
    if (c !== "$") continue;
    let j = i + 1;
    for (; j < n; j++) {
      if (doc[j] === "\\") { j++; continue; }
      if (doc[j] === '"') { const e = doc.indexOf('"', j + 1); j = e < 0 ? n : e; continue; }
      if (doc[j] === "$") break;
    }
    if (j >= n) break;
    const inner = doc.slice(i + 1, j);
    out.push({ from: i, to: j + 1, innerFrom: i + 1, innerTo: j, display: /^\s/.test(inner) && /\s$/.test(inner), env: null });
    i = j;
  }
  return out;
}
