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
  return line.includes("&") ? line : line.replace(/(?<![<>!:])=/, "&=");
}

/** What KaTeX can't show and doesn't need for the picture: labels and numbering commands. */
export function cleanForPreview(code: string): string {
  return code.replace(/\\(label|tag\*?)\{[^}]*\}|\\(nonumber|notag)\b/g, "");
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
