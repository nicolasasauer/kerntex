// Document outline: headings (and optionally figures and tables) of a LaTeX
// or Typst document, following \input / \include / #include into other files.
//
// Pure functions without Svelte, so `node --test` can run them directly
// (scripts/outline.test.mjs). Parsing runs in the frontend rather than in the
// Rust core because the outline follows the editor buffer while the user
// types: a 5,000-line chapter parses in a few milliseconds here, while a round
// trip through the backend for every keystroke would add IPC latency and copy
// the whole text each time.

export type OutlineKind =
  | "part" | "chapter" | "section" | "subsection" | "subsubsection" | "paragraph" | "subparagraph"
  | "heading" | "figure" | "table";

export interface OutlineEntry {
  kind: OutlineKind;
  /** Nesting depth: part 0, chapter 1, section 2 … subparagraph 6; Typst `=` is 1. Figures and tables: 99 (always leaves). */
  level: number;
  title: string;
  /** `\section*{…}`, KOMA's `\addsec`, or a Typst heading with `outlined: false`. */
  starred: boolean;
  /** Project-relative path of the file the entry is in. */
  file: string;
  /** 1-based line of the command. */
  line: number;
  label: string | null;
}

/** Inclusion of another file found while parsing. */
export interface OutlineInclude {
  /** Candidate project-relative paths, best first (the caller picks the first that exists). */
  candidates: string[];
  line: number;
}

export interface ParsedFile {
  entries: OutlineEntry[];
  includes: OutlineInclude[];
  /** Entries and includes in document order (an include's position decides where its file's entries go). */
  order: ({ entry: OutlineEntry } | { include: OutlineInclude })[];
}

const SECTION_LEVEL: Record<string, number> = {
  part: 0, chapter: 1, section: 2, subsection: 3, subsubsection: 4, paragraph: 5, subparagraph: 6,
};

/** KOMA-Script's unnumbered headings that still go into the table of contents. */
const KOMA: Record<string, OutlineKind> = { addpart: "part", addchap: "chapter", addsec: "section" };

/** Environments whose content is not LaTeX: nothing inside counts. */
const VERBATIM = /^(verbatim\*?|Verbatim\*?|lstlisting|minted|comment|filecontents\*?|BVerbatim|LVerbatim)$/;

const FLOATS: Record<string, "figure" | "table"> = {
  figure: "figure", "figure*": "figure", wrapfigure: "figure", SCfigure: "figure", sidewaysfigure: "figure", subfigure: "figure",
  table: "table", "table*": "table", wraptable: "table", SCtable: "table", sidewaystable: "table",
};

export const FLOAT_LEVEL = 99;

/** `text` with comments blanked out (same length, line breaks kept), so offsets still map to lines. */
export function blankLatexComments(text: string): string {
  if (!text.includes("%")) return text;
  let out = "";
  let i = 0;
  while (i < text.length) {
    const c = text[i];
    if (c === "\\") {
      // An escaped character, \% included, is kept as is.
      out += text.slice(i, i + 2);
      i += 2;
      continue;
    }
    if (c === "%") {
      let j = text.indexOf("\n", i);
      if (j < 0) j = text.length;
      out += " ".repeat(j - i);
      i = j;
      continue;
    }
    out += c;
    i++;
  }
  return out;
}

function lineStarts(text: string): number[] {
  const starts = [0];
  for (let i = text.indexOf("\n"); i >= 0; i = text.indexOf("\n", i + 1)) starts.push(i + 1);
  return starts;
}

/** 1-based line of `offset` (binary search in `starts`). */
function lineAt(starts: number[], offset: number): number {
  let lo = 0, hi = starts.length - 1;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (starts[mid] <= offset) lo = mid;
    else hi = mid - 1;
  }
  return lo + 1;
}

/** Skips spaces, tabs and at most one line break (TeX ends an argument search at a blank line). */
function skipSpace(text: string, i: number): number {
  let newlines = 0;
  while (i < text.length) {
    const c = text[i];
    if (c === " " || c === "\t" || c === "\r") i++;
    else if (c === "\n" && newlines === 0) {
      newlines++;
      i++;
    } else break;
  }
  return i;
}

/** The balanced group starting at `text[i] === open`: its content and the index after it, or null. */
function group(text: string, i: number, open: string, close: string, limit = 4000): { body: string; end: number } | null {
  if (text[i] !== open) return null;
  let depth = 0;
  const stop = Math.min(text.length, i + limit);
  for (let j = i; j < stop; j++) {
    const c = text[j];
    if (c === "\\") {
      j++;
      continue;
    }
    if (c === open) depth++;
    else if (c === close && --depth === 0) return { body: text.slice(i + 1, j), end: j + 1 };
    // A blank line ends a paragraph: an unclosed title is not one.
    else if (c === "\n" && text[j + 1] === "\n" && open === "{") return null;
  }
  return null;
}

/** Plain text of a LaTeX title: commands dropped, their arguments kept. */
export function cleanLatexTitle(raw: string): string {
  let s = raw;
  // Labels, footnotes and index entries don't belong to the title.
  s = s.replace(/\\(label|footnote|index|footnotemark|thanks|protect)\b\s*(\[[^\]]*\])?\s*(\{(?:[^{}]|\{[^{}]*\})*\})?/g, "");
  s = s.replace(/\\\\(\[[^\]]*\])?/g, " ");
  s = s.replace(/~/g, " ");
  s = s.replace(/\\(?:&|%|\$|#|_|\{|\})/g, (m) => m.slice(1));
  s = s.replace(/\\(LaTeX|TeX)\b\s*(\{\})?/g, "$1");
  s = s.replace(/\\(?:ldots|dots)\b\s*(\{\})?/g, "…");
  // Commands like \emph{…}: keep the argument; bare commands (\centering): drop.
  s = s.replace(/\\[a-zA-Z@]+\*?\s*(\[[^\]]*\])?/g, "");
  s = s.replace(/\$([^$]*)\$/g, "$1");
  s = s.replace(/[{}]/g, "");
  return s.replace(/\s+/g, " ").trim();
}

function texPath(raw: string): string {
  let p = raw.trim().replace(/^"(.*)"$/, "$1").replace(/\\/g, "/");
  if (p.startsWith("./")) p = p.slice(2);
  return p;
}

/** `dir/name` normalized (`a/../b` → `b`); null if it would leave the project. */
export function joinRel(dir: string, name: string): string | null {
  const parts: string[] = [];
  for (const seg of (dir ? dir + "/" + name : name).split("/")) {
    if (seg === "" || seg === ".") continue;
    if (seg === "..") {
      if (parts.length === 0) return null;
      parts.pop();
    } else parts.push(seg);
  }
  return parts.join("/");
}

export function dirOf(path: string): string {
  const i = path.lastIndexOf("/");
  return i < 0 ? "" : path.slice(0, i);
}

function texCandidates(dirs: string[], name: string): string[] {
  const out: string[] = [];
  const withExt = /\.[a-zA-Z0-9]+$/.test(name) ? [name, name + ".tex"] : [name + ".tex", name];
  for (const d of dirs) {
    for (const n of withExt) {
      const p = joinRel(d, n);
      if (p != null && !out.includes(p)) out.push(p);
    }
  }
  return out;
}

const DEFINITION_BEFORE = /\\(?:(?:re)?newcommand|providecommand|DeclareRobustCommand)\*?\s*\{?\s*$|\\(?:let|def|gdef|edef|xdef)\s*(?:\\[a-zA-Z@]+\s*=?\s*)?$/;

const LATEX_TOKEN =
  /\\(part|chapter|section|subsection|subsubsection|paragraph|subparagraph|addpart|addchap|addsec|begin|end|input|include|subfile|import|subimport|inputfrom|includefrom|subinputfrom|subincludefrom|caption|label)\b/g;

/**
 * Parses one LaTeX file. `file` is its project path; `mainDir` the folder of
 * the main document, which `\input` paths are relative to.
 */
export function parseLatex(text: string, file: string, mainDir = dirOf(file)): ParsedFile {
  // \verb|\section{x}| is text, not a heading.
  const src = blankLatexComments(text).replace(/\\verb\*?([^a-zA-Z\s*])[^\n]*?\1/g, (m) => " ".repeat(m.length));
  const starts = lineStarts(src);
  const entries: OutlineEntry[] = [];
  const includes: OutlineInclude[] = [];
  const order: ParsedFile["order"] = [];
  const fileDir = dirOf(file);
  /** Open floats (innermost last): their entry, to fill in caption and label. */
  const floats: { env: string; entry: OutlineEntry }[] = [];
  /** The last heading, while a \label right after it may still belong to it. */
  let lastHeading: { entry: OutlineEntry; end: number } | null = null;

  LATEX_TOKEN.lastIndex = 0;
  let m: RegExpExecArray | null;
  while ((m = LATEX_TOKEN.exec(src))) {
    const cmd = m[1];
    let i = m.index + m[0].length;
    const line = lineAt(starts, m.index);

    if (cmd === "begin" || cmd === "end") {
      const g = group(src, skipSpace(src, i), "{", "}", 200);
      if (!g) continue;
      const env = g.body.trim();
      if (cmd === "begin" && VERBATIM.test(env)) {
        // Jump to the matching \end{env}; nothing in between is LaTeX.
        const close = src.indexOf(`\\end{${env}}`, g.end);
        LATEX_TOKEN.lastIndex = close < 0 ? src.length : close + 6 + env.length;
        continue;
      }
      const kind = FLOATS[env];
      if (!kind) continue;
      if (cmd === "begin") {
        const entry: OutlineEntry = { kind, level: FLOAT_LEVEL, title: "", starred: env.endsWith("*"), file, line, label: null };
        floats.push({ env, entry });
        entries.push(entry);
        order.push({ entry });
      } else {
        const k = floats.map((f) => f.env).lastIndexOf(env);
        if (k >= 0) floats.splice(k);
      }
      continue;
    }

    if (cmd === "caption") {
      const f = floats[floats.length - 1];
      if (!f || f.entry.title) continue;
      i = skipSpace(src, i);
      let short: string | null = null;
      const opt = group(src, i, "[", "]", 1000);
      if (opt) {
        short = opt.body;
        i = skipSpace(src, opt.end);
      }
      const g = group(src, i, "{", "}");
      if (g) f.entry.title = cleanLatexTitle(g.body) || cleanLatexTitle(short ?? "");
      continue;
    }

    if (cmd === "label") {
      const g = group(src, skipSpace(src, i), "{", "}", 300);
      if (!g) continue;
      const label = g.body.trim();
      const f = floats[floats.length - 1];
      if (f) {
        if (!f.entry.label) f.entry.label = label;
      } else if (lastHeading && !lastHeading.entry.label && /^\s*$/.test(src.slice(lastHeading.end, m.index))) {
        lastHeading.entry.label = label;
      }
      continue;
    }

    if (cmd in SECTION_LEVEL || cmd in KOMA) {
      // \renewcommand\section{…}, \let\oldsection\section: a definition, not a heading.
      if (DEFINITION_BEFORE.test(src.slice(Math.max(0, m.index - 40), m.index))) continue;
      i = skipSpace(src, i);
      let starred = cmd in KOMA;
      if (src[i] === "*") {
        starred = true;
        i = skipSpace(src, i + 1);
      }
      let short: string | null = null;
      const opt = group(src, i, "[", "]", 1000);
      if (opt) {
        short = opt.body;
        i = skipSpace(src, opt.end);
      }
      const g = group(src, i, "{", "}");
      // \paragraph without an argument (e.g. in a macro definition) isn't a heading.
      if (!g) continue;
      const kind = (KOMA[cmd] ?? cmd) as OutlineKind;
      const title = cleanLatexTitle(g.body) || cleanLatexTitle(short ?? "");
      // A \label inside the title belongs to it too.
      const inner = /\\label\s*\{([^{}]*)\}/.exec(g.body);
      const entry: OutlineEntry = { kind, level: SECTION_LEVEL[kind], title, starred, file, line, label: inner ? inner[1].trim() : null };
      entries.push(entry);
      order.push({ entry });
      lastHeading = { entry, end: g.end };
      LATEX_TOKEN.lastIndex = g.end;
      continue;
    }

    // Includes.
    i = skipSpace(src, i);
    let candidates: string[] = [];
    if (cmd === "input" || cmd === "include" || cmd === "subfile") {
      const g = group(src, i, "{", "}", 400);
      let name: string | null = g ? g.body : null;
      // Plain TeX syntax: \input chapters/intro
      if (!g && cmd === "input") name = /^[^\s{}\\%]+/.exec(src.slice(i, i + 400))?.[0] ?? null;
      if (!name || !name.trim()) continue;
      const p = texPath(name);
      candidates = texCandidates(cmd === "subfile" ? [fileDir, mainDir] : [mainDir, fileDir], p);
    } else {
      // \import{dir}{file}, \subimport{dir}{file} (import package; subimport is relative to this file).
      const a = group(src, i, "{", "}", 400);
      if (!a) continue;
      const b = group(src, skipSpace(src, a.end), "{", "}", 400);
      if (!b) continue;
      const dir = texPath(a.body);
      const name = texPath(b.body);
      const relative = cmd.startsWith("sub");
      const base = relative ? joinRel(fileDir, dir) : joinRel(mainDir, dir);
      candidates = base == null ? [] : texCandidates([base], name);
    }
    if (candidates.length === 0) continue;
    const inc: OutlineInclude = { candidates, line };
    includes.push(inc);
    order.push({ include: inc });
  }
  return { entries, includes, order };
}

/** Typst source with line and block comments and raw text blanked out (offsets kept). */
export function blankTypstNoise(text: string): string {
  const out = text.split("");
  const blank = (from: number, to: number) => {
    for (let k = from; k < to; k++) if (out[k] !== "\n") out[k] = " ";
  };
  let i = 0;
  while (i < text.length) {
    const c = text[i];
    if (c === "\\") {
      i += 2;
      continue;
    }
    let stop = -1;
    if (c === "`") {
      // ``` blocks span lines; `x` stays on one.
      const fence = text.startsWith("```", i) ? "```" : "`";
      const end = text.indexOf(fence, i + fence.length);
      stop = end < 0 ? text.length : end + fence.length;
    } else if (c === "/" && text[i + 1] === "/" && text[i - 1] !== ":") {
      // (Not the `//` of a URL.)
      stop = text.indexOf("\n", i);
      if (stop < 0) stop = text.length;
    } else if (c === "/" && text[i + 1] === "*") {
      const end = text.indexOf("*/", i + 2);
      stop = end < 0 ? text.length : end + 2;
    }
    if (stop < 0) {
      i++;
      continue;
    }
    blank(i, stop);
    i = stop;
  }
  return out.join("");
}

/** Plain text of a Typst heading: markup and trailing label dropped. */
export function cleanTypstTitle(raw: string): string {
  return raw
    .replace(/<[\w:.-]+>\s*$/, "")
    .replace(/#[a-zA-Z][\w.-]*(\([^()]*\))?(\[([^\]]*)\])?/g, (_m, _args, _b, body) => body ?? "")
    .replace(/[*_]/g, "")
    .replace(/\$([^$]*)\$/g, "$1")
    .replace(/\\(.)/g, "$1")
    .replace(/\s+/g, " ")
    .trim();
}

/** Parses one Typst file. */
export function parseTypst(text: string, file: string): ParsedFile {
  const src = blankTypstNoise(text);
  const starts = lineStarts(src);
  const entries: OutlineEntry[] = [];
  const includes: OutlineInclude[] = [];
  const order: ParsedFile["order"] = [];
  const fileDir = dirOf(file);
  const re = /^([ \t]*)(=+)[ \t]+(.*)$|#heading\s*\(|#include\s+"([^"]+)"|#figure\s*\(/gm;
  let m: RegExpExecArray | null;
  while ((m = re.exec(src))) {
    const line = lineAt(starts, m.index);
    if (m[2]) {
      const raw = m[3];
      const label = /<([\w:.-]+)>\s*$/.exec(raw)?.[1] ?? null;
      const entry: OutlineEntry = { kind: "heading", level: m[2].length, title: cleanTypstTitle(raw), starred: false, file, line, label };
      entries.push(entry);
      order.push({ entry });
    } else if (m[0].startsWith("#heading")) {
      const open = m.index + m[0].length - 1;
      const args = group(src, open, "(", ")");
      if (!args) continue;
      let end = args.end;
      let body: string | null = null;
      const content = group(text, end, "[", "]");
      if (content) {
        body = content.body;
        end = content.end;
      } else {
        const b = /body:\s*\[([^\]]*)\]/.exec(args.body);
        body = b ? b[1] : null;
      }
      if (body == null) continue;
      const level = Number(/level:\s*(\d)/.exec(args.body)?.[1] ?? 1);
      const label = /^\s*<([\w:.-]+)>/.exec(src.slice(end, end + 200))?.[1] ?? null;
      const entry: OutlineEntry = {
        kind: "heading", level, title: cleanTypstTitle(body), starred: /outlined:\s*false/.test(args.body), file, line, label,
      };
      entries.push(entry);
      order.push({ entry });
      re.lastIndex = end;
    } else if (m[4]) {
      const p = joinRel(fileDir, texPath(m[4]));
      if (p == null) continue;
      const inc: OutlineInclude = { candidates: [p], line };
      includes.push(inc);
      order.push({ include: inc });
    } else {
      const open = m.index + m[0].length - 1;
      const args = group(text, open, "(", ")", 20000);
      if (!args) continue;
      const caption = /caption:\s*\[((?:[^\[\]]|\[[^\]]*\])*)\]/.exec(args.body);
      const kind = /^\s*table\s*\(|kind:\s*table/.test(args.body) ? "table" : "figure";
      const label = /^\s*<([\w:.-]+)>/.exec(src.slice(args.end, args.end + 200))?.[1] ?? null;
      const entry: OutlineEntry = { kind, level: FLOAT_LEVEL, title: caption ? cleanTypstTitle(caption[1]) : "", starred: false, file, line, label };
      entries.push(entry);
      order.push({ entry });
      // Keep scanning inside: a figure may hold no headings, but #include lines after it matter.
      re.lastIndex = open + 1;
    }
  }
  return { entries, includes, order };
}

export function isTypstPath(path: string): boolean {
  return /\.typ$/i.test(path);
}

export interface OutlineSource {
  /** Text of a project file (editor buffer or disk), or null if unknown / not loaded yet. */
  text(path: string): string | null;
  /** Whether the project has this file. */
  exists(path: string): boolean;
  /** Parsed form of a file; lets the caller cache by text. Defaults to parsing every time. */
  parse?(path: string, text: string, mainDir: string): ParsedFile;
}

/** A place in the document and the last entry before it (index into `entries`, -1 if none). */
export interface OutlineMark {
  file: string;
  line: number;
  index: number;
}

export interface Outline {
  entries: OutlineEntry[];
  /** Files the outline went through (main file first). */
  files: string[];
  /** Included files that are part of the project but not loaded yet. */
  pending: string[];
  /** Where each file starts and where each include ends, for `currentIndex`. */
  marks: OutlineMark[];
}

const MAX_DEPTH = 16;

/** Entries of `main` and every file it includes, in document order. */
export function buildOutline(main: string, src: OutlineSource): Outline {
  const entries: OutlineEntry[] = [];
  const files: string[] = [];
  const pending: string[] = [];
  const marks: OutlineMark[] = [];
  const mainDir = dirOf(main);
  const parse = src.parse ?? ((path: string, text: string, dir: string) => (isTypstPath(path) ? parseTypst(text, path) : parseLatex(text, path, dir)));
  const visit = (path: string, depth: number) => {
    if (files.includes(path) || depth > MAX_DEPTH) return; // \input loops: each file once
    const text = src.text(path);
    if (text == null) {
      if (!pending.includes(path)) pending.push(path);
      return;
    }
    files.push(path);
    marks.push({ file: path, line: 0, index: entries.length - 1 });
    for (const item of parse(path, text, mainDir).order) {
      if ("entry" in item) entries.push(item.entry);
      else {
        const target = item.include.candidates.find((c) => src.exists(c));
        if (!target) continue;
        visit(target, depth + 1);
        // After the included file, the cursor is in its last entry.
        marks.push({ file: path, line: item.include.line, index: entries.length - 1 });
      }
    }
  };
  visit(main, 0);
  return { entries, files, pending, marks };
}

export interface OutlineNode {
  entry: OutlineEntry;
  /** Position in the flat list (stable key, and what `currentIndex` returns). */
  index: number;
  children: OutlineNode[];
}

/** Nests the flat list by level; a deeper entry belongs to the nearest shallower one before it. */
export function nestOutline(entries: OutlineEntry[]): OutlineNode[] {
  const roots: OutlineNode[] = [];
  const stack: OutlineNode[] = [];
  entries.forEach((entry, index) => {
    const node: OutlineNode = { entry, index, children: [] };
    while (stack.length && stack[stack.length - 1].entry.level >= entry.level) stack.pop();
    if (stack.length) stack[stack.length - 1].children.push(node);
    else roots.push(node);
    // Figures and tables never get children.
    if (entry.level !== FLOAT_LEVEL) stack.push(node);
  });
  return roots;
}

/**
 * Index of the entry the cursor is in: the last one at or before (`file`,
 * `line`) in document order, so the top of an included chapter file (before
 * its first heading) still counts as the section that includes it. -1 if
 * the file isn't part of the outline or nothing comes before. With
 * `headingsOnly`, figures and tables are passed over.
 */
export function currentIndex(outline: Pick<Outline, "entries" | "marks">, file: string, line: number, headingsOnly = true): number {
  let best = -1;
  let found = false;
  for (const m of outline.marks) {
    if (m.file === file && m.line <= line) {
      found = true;
      best = Math.max(best, m.index);
    }
  }
  if (!found) return -1;
  outline.entries.forEach((e, k) => {
    if (e.file === file && e.line <= line) best = Math.max(best, k);
  });
  if (headingsOnly) while (best >= 0 && outline.entries[best].level === FLOAT_LEVEL) best--;
  return best;
}
