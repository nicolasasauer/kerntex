// The formula builder's logic, apart from the dialog: finding building blocks,
// putting one into the formula, moving between the empty places (□), and the
// text that finally goes into the document.
//
// Free of imports apart from types, so scripts/formula.test.mjs can load it.

import type { Block } from "./catalog";

export const SLOT = "□";

// ---------- Search ----------

/** Lower case, without accents (ä → a, ß → ss), so "Ungefaehr" or "ungefahr" find "ungefähr". */
export function fold(s: string): string {
  return s
    .toLowerCase()
    .replace(/ß/g, "ss")
    .replace(/ä/g, "a").replace(/ö/g, "o").replace(/ü/g, "u")
    .normalize("NFD")
    .replace(/[̀-ͯ]/g, "")
    .replace(/ae/g, "a").replace(/oe/g, "o").replace(/ue/g, "u");
}

function words(s: string): string[] {
  return fold(s).split(/[^a-z0-9\\]+/).filter(Boolean);
}

/**
 * Blocks matching every word of the query, best first: a match in the name
 * beats one in the other words, a word that starts with the query beats one
 * that only contains it, and typing the command itself (`\frac`, `frac`) works too.
 */
export function searchBlocks(query: string, blocks: Block[]): Block[] {
  const q = words(query);
  if (q.length === 0) return blocks;
  const scored: [Block, number][] = [];
  for (const [i, b] of blocks.entries()) {
    const name = words(b.name);
    const kw = words(b.keywords);
    const cmds = (b.latex.match(/\\[a-zA-Z]+/g) ?? []).map((c) => fold(c));
    let score = 0;
    let all = true;
    for (const w of q) {
      const bare = w.replace(/^\\/, "");
      let best = 0;
      if (name.some((n) => n === w)) best = 10;
      else if (name.some((n) => n.startsWith(w))) best = 8;
      else if (cmds.some((c) => c === "\\" + bare)) best = 9;
      else if (cmds.some((c) => c.startsWith("\\" + bare))) best = 6;
      else if (kw.some((k) => k === w)) best = 7;
      else if (kw.some((k) => k.startsWith(w))) best = 5;
      else if (w.length >= 3 && [...name, ...kw].some((k) => k.includes(w))) best = 2;
      if (best === 0) { all = false; break; }
      score += best;
    }
    // Ties keep the catalogue's order, which puts the common blocks first.
    if (all) scored.push([b, score * 1000 - i]);
  }
  return scored.sort((a, b) => b[1] - a[1]).map(([b]) => b);
}

/**
 * A block's name split into pieces, the searched words marked. Only the name:
 * the keywords may be another language (German searches work), the app shows English.
 */
export function matchHint(query: string, b: Block): { text: string; hit: boolean }[] {
  const q = words(query).map((w) => w.replace(/^\\/, "")).filter(Boolean);
  const lower = b.name.toLowerCase();
  const marks: [number, number][] = [];
  for (const w of q) {
    // At the start of one of the name's words.
    for (let i = lower.indexOf(w); i >= 0; i = lower.indexOf(w, i + 1)) {
      if (i === 0 || !/[a-z0-9]/i.test(lower[i - 1])) { marks.push([i, i + w.length]); break; }
    }
  }
  marks.sort((x, y) => x[0] - y[0]);
  const name: { text: string; hit: boolean }[] = [];
  let pos = 0;
  for (const [a, z] of marks) {
    if (a < pos) continue;
    if (a > pos) name.push({ text: b.name.slice(pos, a), hit: false });
    name.push({ text: b.name.slice(a, z), hit: true });
    pos = z;
  }
  if (pos < b.name.length) name.push({ text: b.name.slice(pos), hit: false });
  return name;
}

// ---------- Empty places ----------

/** Offsets of every □ in the formula. */
export function slots(code: string): number[] {
  const out: number[] = [];
  for (let i = code.indexOf(SLOT); i >= 0; i = code.indexOf(SLOT, i + 1)) out.push(i);
  return out;
}

/** The next □ after `pos` (or before it, backwards), as a selection; null if there is none. */
export function nextSlot(code: string, pos: number, backward = false): number | null {
  const all = slots(code);
  if (backward) {
    const before = all.filter((i) => i < pos);
    return before.length ? before[before.length - 1] : null;
  }
  return all.find((i) => i >= pos) ?? null;
}

export interface Edit {
  code: string;
  /** The selection afterwards. */
  from: number;
  to: number;
}

/**
 * Puts a block into the formula. Selected □: the block takes its place.
 * Other selected text: it goes into the block's first □ (select `x`, choose
 * Square root, get `\sqrt{x}`). Afterwards the first □ of the block is
 * selected, so the next block or the next typed character fills it.
 */
export function insertBlock(code: string, from: number, to: number, template: string): Edit {
  const selected = code.slice(from, to);
  let insert = template;
  if (selected && selected !== SLOT && template.includes(SLOT)) insert = template.replace(SLOT, () => selected);
  const before = code.slice(0, from);
  const after = code.slice(to);
  // An exponent or index without braces (`b^2`) takes one token: anything longer
  // put in its place needs them (`b^{\sqrt{2}}`, not `b^\sqrt{2}`).
  if (/[\^_]\s*$/.test(before) && !/^(\\[a-zA-Z]+|\\.|[^\\\s])$/.test(insert)) insert = `{${insert}}`;
  // `\pi` followed by `x` would become `\pix`: keep commands apart from letters.
  if (/\\[a-zA-Z]+$/.test(before) && /^[a-zA-Z]/.test(insert)) insert = " " + insert;
  if (/\\[a-zA-Z]+$/.test(insert) && /^[a-zA-Z]/.test(after)) insert = insert + " ";
  const next = before + insert + after;
  // The first □ of the block, skipping the one now filled with the selection.
  const start = before.length;
  const firstSlot = next.indexOf(SLOT, start);
  if (firstSlot >= 0 && firstSlot < start + insert.length) return { code: next, from: firstSlot, to: firstSlot + 1 };
  const end = start + insert.length;
  return { code: next, from: end, to: end };
}

/**
 * What a block dropped on (from, to) does: the edit (on the formula with the braces
 * `script` asks for), and the formula with the new block marked (`\htmlClass{kx-new}`) for the preview shown while dragging.
 */
export function dropResult(code: string, from: number, to: number, template: string, script?: [number, number]): { edit: Edit; marked: string } {
  // Dropped into an exponent or index without braces (`b^2`, the 2 at [a, b)): it gets
  // its braces first, so a block before or after the 2 stays in the exponent (`b^{√□2}`).
  if (script) {
    const [a, b] = script;
    const shift = (p: number) => (p < a ? p : p <= b ? p + 1 : p + 2);
    code = code.slice(0, a) + "{" + code.slice(a, b) + "}" + code.slice(b);
    from = shift(from);
    to = shift(to);
  }
  const edit = insertBlock(code, from, to, template);
  const start = from;
  const end = edit.code.length - (code.length - to);
  const inner = edit.code.slice(start, end);
  // A block with line breaks or columns can't go inside a group: then it isn't marked.
  // Right after ^ or _ the mark needs braces of its own (KaTeX takes no command with arguments there).
  const head = edit.code.slice(0, start);
  const mark = /[\^_]\s*$/.test(head) ? `{\\htmlClass{kx-new}{${inner}}}` : `\\htmlClass{kx-new}{${inner}}`;
  const marked = /\\\\|&/.test(inner) ? edit.code : head + mark + edit.code.slice(end);
  return { edit, marked };
}

// ---------- Preview ----------

/**
 * The formula for KaTeX: each □ becomes a box the dialog can click
 * (`\htmlClass` needs KaTeX's `trust` for that command only). `active` is the
 * index of the □ that is selected, drawn highlighted.
 */
export function previewSource(code: string, active: number | null = null): string {
  let n = 0;
  const src = code.replace(/□/g, () => {
    const cls = n === active ? "kx-slot kx-slot-active" : "kx-slot";
    n++;
    return `\\htmlClass{${cls}}{\\phantom{X}}`;
  });
  return hasLines(code) ? `\\begin{aligned}${src}\\end{aligned}` : src;
}

/** Commands whose arguments are formulas (and so can be clicked in the preview), with how many. */
const MATH_ARGS: Record<string, number> = {
  frac: 2, dfrac: 2, tfrac: 2, cfrac: 2, binom: 2, dbinom: 2, tbinom: 2, overset: 2, underset: 2, stackrel: 2,
  sqrt: 1, underbrace: 1, overbrace: 1, vec: 1, hat: 1, widehat: 1, bar: 1, overline: 1, underline: 1, tilde: 1,
  widetilde: 1, dot: 1, ddot: 1, overrightarrow: 1, overleftarrow: 1, boxed: 1, cancel: 1, xrightarrow: 1, xleftarrow: 1,
};

/** A part of a formula that can be clicked, selected and removed as one. */
export interface Piece {
  from: number;
  to: number;
  /** "arg": what is inside the braces of an argument (removing it leaves an empty box);
   *  "block": a command with its arguments, an environment, or an exponent/index with its ^/_
   *  (removing it removes all of it). */
  kind: "arg" | "block";
}

/**
 * The preview's source, where a click can be traced back to the code: the
 * empty places are boxes (as in previewSource), and every argument of a
 * formula command (fraction parts, exponents, indices, roots …), every such
 * command as a whole and every environment carries the place of its text in
 * `code` (`data-kxf`/`data-kxt` in the HTML). The part selected right now
 * (`picked`) is outlined. Labels and numbering commands are left out, they
 * mean nothing in a preview. Also returns all those parts, plus exponents and
 * indices with their ^ or _, for selecting a larger part and for removing one.
 */
export function mapFormula(code: string, active: number | null = null, picked: { from: number; to: number } | null = null): { src: string; pieces: Piece[] } {
  let slot = 0;
  const pieces: Piece[] = [];
  const closing = (open: number): number => {
    const close = code[open] === "[" ? "]" : "}";
    let depth = 0;
    for (let i = open; i < code.length; i++) {
      const c = code[i];
      if (c === "\\") { i++; continue; }
      if (c === code[open]) depth++;
      else if (c === close && --depth === 0) return i;
    }
    return -1;
  };
  const mark = (a: number, b: number, inner: string, kind: Piece["kind"]): string => {
    pieces.push({ from: a, to: b, kind });
    const data = `\\htmlData{kxf=${a}, kxt=${b}}{${inner}}`;
    return picked && picked.from === a && picked.to === b ? `\\htmlClass{kx-picked}{${data}}` : data;
  };
  const wrap = (a: number, b: number): string => {
    const inner = walk(a, b);
    if (a === b || code.slice(a, b).trim() === SLOT) {
      if (a < b) pieces.push({ from: a, to: b, kind: "arg" });
      return inner;
    }
    return mark(a, b, inner, "arg");
  };
  /** An argument at `i` (after spaces): a group, written with its place; or null. */
  const arg = (i: number, end: number, open = "{"): [string, number] | null => {
    let j = i;
    while (j < end && /\s/.test(code[j])) j++;
    if (code[j] !== open) return null;
    const k = closing(j);
    if (k < 0 || k >= end) return null;
    return [code.slice(i, j) + code[j] + wrap(j + 1, k) + code[k], k + 1];
  };
  /** The \end{name} that closes the \begin{name} whose body starts at `i`, or -1. */
  const envEnd = (name: string, i: number, end: number): [number, number] => {
    const re = new RegExp(`\\\\(begin|end)\\{${name.replace("*", "\\*")}\\}`, "g");
    re.lastIndex = i;
    let depth = 1;
    for (let m; (m = re.exec(code)) && m.index < end; ) {
      if (m[1] === "begin") depth++;
      else if (--depth === 0) return [m.index, m.index + m[0].length];
    }
    return [-1, -1];
  };
  function walk(start: number, end: number): string {
    let out = "";
    let i = start;
    while (i < end) {
      const c = code[i];
      if (c === SLOT) {
        const cls = slot === active ? "kx-slot kx-slot-active" : "kx-slot";
        slot++;
        out += `\\htmlClass{${cls}}{\\phantom{X}}`;
        i++;
      } else if (c === "%") {
        const nl = code.indexOf("\n", i);
        i = nl < 0 || nl > end ? end : nl;
      } else if (c === "\\") {
        const m = /^\\([a-zA-Z]+\*?|.)/.exec(code.slice(i, end));
        if (!m) { out += c; i++; continue; }
        const name = m[1];
        const at = i;
        i += m[0].length;
        if (name === "label" || name === "tag" || name === "tag*") {
          const a = arg(i, end);
          if (a) i = a[1];
          continue;
        }
        if (name === "nonumber" || name === "notag") continue;
        if (name === "begin") {
          const env = /^\{([a-zA-Z*]+)\}/.exec(code.slice(i, end));
          const [close, after] = env ? envEnd(env[1], i + env[0].length, end) : [-1, -1];
          if (env && close >= 0) {
            const body = `\\begin{${env[1]}}` + walk(i + env[0].length, close) + `\\end{${env[1]}}`;
            out += mark(at, after, body, "block");
            i = after;
            continue;
          }
        }
        let n = MATH_ARGS[name] ?? 0;
        let text = m[0];
        if (name === "sqrt" || name === "xrightarrow" || name === "xleftarrow") {
          const opt = arg(i, end, "[");
          if (opt) { text += opt[0]; i = opt[1]; }
        }
        for (; n > 0; n--) {
          const a = arg(i, end);
          if (!a) break;
          text += a[0];
          i = a[1];
        }
        out += MATH_ARGS[name] ? mark(at, i, text, "block") : text;
      } else if (c === "^" || c === "_") {
        const at = i;
        out += c;
        i++;
        while (i < end && code[i] === " ") out += code[i++];
        const a = arg(i, end);
        if (a) {
          out += a[0];
          i = a[1];
          pieces.push({ from: at, to: i, kind: "block" });
          continue;
        }
        // One token as exponent or index: made a group so it can carry its place.
        const m = /^(\\[a-zA-Z]+|[^\s{}\\□])/.exec(code.slice(i, end));
        if (m && !(m[1].slice(1) in MATH_ARGS)) {
          out += `{${wrap(i, i + m[0].length)}}`;
          i += m[0].length;
          pieces.push({ from: at, to: i, kind: "block" });
        } else if (code[i] === SLOT) {
          pieces.push({ from: at, to: i + 1, kind: "block" });
        }
      } else if (c === "{") {
        const k = closing(i);
        if (k < 0 || k >= end) { out += code.slice(i, end); i = end; continue; }
        out += "{" + walk(i + 1, k) + "}";
        i = k + 1;
      } else {
        out += c;
        i++;
      }
    }
    return out;
  }
  const src = walk(0, code.length);
  return { src: hasLines(code) ? `\\begin{aligned}${src}\\end{aligned}` : src, pieces };
}

export function previewSourceMapped(code: string, active: number | null = null, picked: { from: number; to: number } | null = null): string {
  return mapFormula(code, active, picked).src;
}

/** The smallest part that holds [from, to] and is larger than it; null when there is none. */
export function enclosingPiece(code: string, from: number, to: number): Piece | null {
  let best: Piece | null = null;
  for (const p of mapFormula(code).pieces) {
    if (p.from <= from && p.to >= to && p.to - p.from > to - from && (!best || p.to - p.from < best.to - best.from)) best = p;
  }
  return best;
}

/**
 * Removes the selection [from, to]. An argument's text becomes an empty box
 * (so a fraction stays a fraction, ready to be filled again); a whole block,
 * or any other selection, goes, with the space it leaves tidied up. Returns
 * the code and what to select afterwards.
 */
export function removePiece(code: string, from: number, to: number): { code: string; from: number; to: number } {
  if (to <= from) return { code, from, to };
  const { pieces } = mapFormula(code);
  const piece = pieces.find((p) => p.from === from && p.to === to);
  if (piece?.kind === "arg" && code.slice(from, to).trim() !== SLOT) {
    return { code: code.slice(0, from) + SLOT + code.slice(to), from, to: from + 1 };
  }
  // An empty box on its own: the block around it goes if all its boxes are empty;
  // otherwise the block is selected first, so a second removal shows what it takes.
  if (code.slice(from, to) === SLOT) {
    const block = pieces
      .filter((p) => p.kind === "block" && p.from < from && p.to > to)
      .sort((x, y) => x.to - x.from - (y.to - y.from))[0];
    if (block) {
      const args = pieces.filter((p) => p.kind === "arg" && p.from >= block.from && p.to <= block.to);
      if (!args.every((p) => code.slice(p.from, p.to).trim() === SLOT)) return { code, from: block.from, to: block.to };
      return removePiece(code, block.from, block.to);
    }
  }
  let a = from;
  let b = to;
  // Don't leave two spaces where the part was.
  if (/\s/.test(code[a - 1] ?? "") && /\s/.test(code[b] ?? "")) b++;
  else if (a > 0 && /\s/.test(code[a - 1]) && (b === code.length || code[b] === "}")) a--;
  const out = code.slice(0, a) + code.slice(b);
  return { code: out, from: a, to: a };
}

/** Several lines (`\\`) or alignment points (`&`) outside any environment: shown as an aligned block. */
export function hasLines(code: string): boolean {
  let s = code.replace(/\\[&%$#{}]/g, "");
  // Drop the environments, innermost first, so a matrix's & and \\ don't count.
  for (let prev = ""; prev !== s; ) {
    prev = s;
    s = s.replace(/\\begin\{([a-zA-Z*]+)\}(?:(?!\\begin\{)[\s\S])*?\\end\{\1\}/g, "");
  }
  return /&|\\\\/.test(s);
}

/** Index of the □ the selection is on (or right before), or null. */
export function activeSlot(code: string, from: number, to: number): number | null {
  const all = slots(code);
  const i = all.findIndex((s) => s === from && (to === from || to === from + 1));
  return i >= 0 ? i : null;
}

// ---------- Into the document ----------

export type InsertMode = "inline" | "display" | "numbered" | "lines" | "raw";

export interface Inserted {
  text: string;
  /** Where the cursor goes, relative to the start of `text`: the first place left empty, else the end. */
  cursor: number;
}

/**
 * The text for the document. Empty places are left empty (`\frac{}{}` still
 * compiles), and the cursor goes to the first of them so it can be filled in
 * the editor. `before` / `after`: the rest of the cursor's line, so display
 * formulas get lines of their own.
 */
export function formulaText(code: string, mode: InsertMode, opts: { label?: string; before?: string; after?: string } = {}): Inserted {
  const lines = splitLines(code);
  // Several lines inside one formula need an aligned block (only `align` takes them as they are).
  const several = mode !== "lines" && mode !== "raw" && hasLines(code);
  const body = several ? `\\begin{aligned}\n${lines.map((l) => "  " + l).join(" \\\\\n")}\n\\end{aligned}` : code.trim();
  const label = opts.label?.trim() ? `\n  \\label{${opts.label.trim()}}` : "";
  const indent = (s: string) => s.split("\n").map((l) => "  " + l.trimEnd()).join("\n");
  let text: string;
  switch (mode) {
    case "raw": text = body; break;
    case "inline": text = `$${body.replace(/\n\s*/g, " ")}$`; break;
    case "display": text = `\\[\n${indent(body)}\n\\]`; break;
    case "numbered": text = `\\begin{equation}\n${indent(body)}${label}\n\\end{equation}`; break;
    case "lines": {
      // Without an & the lines are centred in align; line them up at the first =.
      const aligned = lines.map(alignAtEquals);
      text = `\\begin{align}\n${aligned.map((l) => "  " + l).join(" \\\\\n")}${label}\n\\end{align}`;
      break;
    }
  }
  const block = mode === "display" || mode === "numbered" || mode === "lines";
  if (block) {
    if (opts.before?.trim()) text = "\n" + text;
    if (opts.after?.trim()) text = text + "\n";
  }
  const first = text.indexOf(SLOT);
  return { text: text.replace(/□/g, ""), cursor: first >= 0 ? first : text.replace(/□/g, "").length };
}

/** The formula's lines (split at `\\` outside environments), trimmed. */
export function splitLines(code: string): string[] {
  const out: string[] = [];
  let depth = 0;
  let start = 0;
  for (let i = 0; i < code.length; i++) {
    if (code.startsWith("\\begin{", i)) depth++;
    else if (code.startsWith("\\end{", i)) depth--;
    else if (depth === 0 && code.startsWith("\\\\", i)) {
      out.push(code.slice(start, i));
      start = i + 2;
      i++;
    } else if (code[i] === "\\") i++;
  }
  out.push(code.slice(start));
  return out.map((l) => l.trim()).filter(Boolean);
}

/** `eq:quadratic-formula`, or with -2, -3 … when the project has that label already. */
export function suggestLabel(name: string | null, existing: Iterable<string>): string {
  const taken = new Set(existing);
  const slug = fold(name ?? "")
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .split("-")
    .slice(0, 3)
    .join("-");
  const base = `eq:${slug || "formula"}`;
  if (!taken.has(base)) return base;
  for (let i = 2; ; i++) if (!taken.has(`${base}-${i}`)) return `${base}-${i}`;
}

/** A line without an alignment point gets one at its first `=` (align would centre it otherwise). */
export function alignAtEquals(line: string): string {
  if (line.includes("&")) return line;
  // Only an = of the line itself: not the one in \sum_{i=1}, \frac{a=b}{c} or a matrix.
  let depth = 0;
  for (let i = 0; i < line.length; i++) {
    const ch = line[i];
    if (line.startsWith("\\begin{", i)) depth++;
    else if (line.startsWith("\\end{", i)) depth--;
    if (ch === "\\") i++;
    else if (ch === "{" || ch === "[" || ch === "(") depth++;
    else if (ch === "}" || ch === "]" || ch === ")") depth = Math.max(0, depth - 1);
    else if (ch === "=" && depth === 0 && !/[<>!:]/.test(line[i - 1] ?? "")) return line.slice(0, i) + "&" + line.slice(i);
  }
  return line;
}

/**
 * A piece that goes into an existing formula as it is: with a space where it
 * would grow together with its neighbour. LaTeX: `\alpha` + `x` would be the
 * unknown command `\alphax`. Typst: letters side by side are one name (`xfrac`).
 * `shift`: how far the text moved to the right.
 */
export function padPiece(text: string, before: string, after: string, typst: boolean): { text: string; shift: number } {
  const letter = /[A-Za-z]/;
  const glued = (left: string, right: string) =>
    letter.test(right[0] ?? "") && (typst ? letter.test(left.at(-1) ?? "") : /\\[A-Za-z]+$/.test(left));
  const lead = glued(before, text) ? " " : "";
  const trail = glued(text, after) ? " " : "";
  return { text: lead + text + trail, shift: lead.length };
}

/** Whether `pos` is before `\begin{document}`: a formula there would be code in the preamble. */
export function inPreamble(doc: string, pos: number): boolean {
  const m = /^[^%\n]*\\begin\s*\{document\}/m.exec(doc);
  return m != null && pos < m.index + m[0].length;
}

/**
 * An existing formula's inside, for editing: without the space and the
 * indentation around it, and a way to put an edited version back the same way.
 */
export function editableInner(inner: string): { code: string; restore: (code: string) => string } {
  const lead = /^\s*/.exec(inner)![0];
  const trail = /\s*$/.exec(inner.slice(lead.length))![0];
  const body = inner.slice(lead.length, inner.length - trail.length);
  const indent = lead.includes("\n") ? lead.slice(lead.lastIndexOf("\n") + 1) : "";
  const lines = body.split("\n");
  const code = [lines[0], ...lines.slice(1).map((l) => (indent && l.startsWith(indent) ? l.slice(indent.length) : l))].join("\n");
  return { code, restore: (c) => lead + c.trim().split("\n").join("\n" + indent) + trail };
}
