// LaTeX formulas in Typst's math syntax, for the formula builder in .typ
// files: `\frac{a}{b}` → `frac(a, b)`, `\mathbb{R}` → `RR`, `cases` →
// `cases(…)`. Covers the builder's blocks and the common commands around
// them; a command it doesn't know is written by its name and reported.
// Symbol names are Typst 0.15's (codex 0.3).
//
// Free of imports, so scripts/formula.test.mjs can load it.

const SYMBOLS: Record<string, string> = {
  // Greek
  alpha: "alpha", beta: "beta", gamma: "gamma", delta: "delta", epsilon: "epsilon.alt", varepsilon: "epsilon",
  zeta: "zeta", eta: "eta", theta: "theta", vartheta: "theta.alt", iota: "iota", kappa: "kappa", lambda: "lambda",
  mu: "mu", nu: "nu", xi: "xi", pi: "pi", varpi: "pi.alt", rho: "rho", varrho: "rho.alt", sigma: "sigma",
  varsigma: "sigma.alt", tau: "tau", upsilon: "upsilon", phi: "phi.alt", varphi: "phi", chi: "chi", psi: "psi", omega: "omega",
  Gamma: "Gamma", Delta: "Delta", Theta: "Theta", Lambda: "Lambda", Xi: "Xi", Pi: "Pi", Sigma: "Sigma",
  Upsilon: "Upsilon", Phi: "Phi", Psi: "Psi", Omega: "Omega",
  // Operators and big operators
  pm: "plus.minus", mp: "minus.plus", times: "times", cdot: "dot.op", div: "div", ast: "ast", circ: "compose",
  oplus: "plus.o", otimes: "times.o", cdots: "dots.h.c", ldots: "dots.h", dots: "dots.h", vdots: "dots.v", ddots: "dots.down",
  sum: "sum", prod: "product", coprod: "product.co", int: "integral", iint: "integral.double", iiint: "integral.triple",
  oint: "integral.cont", bigcup: "union.big", bigcap: "inter.big",
  infty: "infinity", partial: "partial", nabla: "nabla", hbar: "planck", ell: "ell", aleph: "aleph", Re: "Re", Im: "Im",
  // Relations
  neq: "!=", ne: "!=", leq: "<=", le: "<=", geq: ">=", ge: ">=", approx: "approx", sim: "tilde.op", simeq: "tilde.eq",
  cong: "tilde.equiv", equiv: "equiv", propto: "prop", ll: "<<", gg: ">>", parallel: "parallel", perp: "perp", mid: "|",
  in: "in", notin: "in.not", ni: "in.rev", subset: "subset", subseteq: "subset.eq", supset: "supset", supseteq: "supset.eq",
  cup: "union", cap: "inter", setminus: "without", emptyset: "emptyset", varnothing: "emptyset",
  forall: "forall", exists: "exists", nexists: "exists.not", neg: "not", lnot: "not", land: "and", wedge: "and",
  lor: "or", vee: "or", therefore: "therefore", because: "because",
  // Arrows
  to: "->", rightarrow: "->", gets: "<-", leftarrow: "<-", leftrightarrow: "<->", mapsto: "|->",
  Rightarrow: "=>", Leftarrow: "arrow.l.double", Leftrightarrow: "<=>", implies: "==>", impliedby: "<==", iff: "<==>",
  uparrow: "arrow.t", downarrow: "arrow.b", longrightarrow: "-->", longleftarrow: "<--", rightleftharpoons: "harpoons.rtlb",
  // Functions (upright names)
  sin: "sin", cos: "cos", tan: "tan", cot: "cot", sec: "sec", csc: "csc", arcsin: "arcsin", arccos: "arccos", arctan: "arctan",
  sinh: "sinh", cosh: "cosh", tanh: "tanh", log: "log", ln: "ln", lg: "lg", exp: "exp", max: "max", min: "min",
  sup: "sup", inf: "inf", lim: "lim", limsup: "limsup", liminf: "liminf", det: "det", dim: "dim", ker: "ker",
  gcd: "gcd", deg: "deg", arg: "arg", Pr: "Pr", bmod: "mod", mod: "mod",
  // Spacing and odds
  ",": "thin", ":": "med", ";": "thick", "!": "", quad: "quad", qquad: "wide", " ": "space",
  "%": "%", "#": "\\#", $: "\\$", "&": "amp", _: "\\_", "{": "\\{", "}": "\\}", "|": "||", colon: "colon", langle: "chevron.l", rangle: "chevron.r",
  lfloor: "floor.l", rfloor: "floor.r", lceil: "ceil.l", rceil: "ceil.r", lvert: "|", rvert: "|", vert: "|", Vert: "||",
  prime: "prime", angle: "angle", square: "square", Box: "square", triangle: "triangle", star: "star", dagger: "dagger",
};

/** One-argument commands that are Typst functions of the same shape. */
const WRAP: Record<string, string> = {
  sqrt: "sqrt", vec: "arrow", hat: "hat", widehat: "hat", bar: "macron", overline: "overline", underline: "underline",
  tilde: "tilde", widetilde: "tilde", dot: "dot", ddot: "dot.double", overrightarrow: "arrow", mathcal: "cal", mathscr: "scr",
  mathbf: "bold", boldsymbol: "bold", bm: "bold", mathit: "italic", mathsf: "sans", mathtt: "mono", mathfrak: "frak",
  cancel: "cancel", displaystyle: "display",
};

const DOUBLE_STRUCK = new Set(["R", "N", "Z", "Q", "C"]);

type Node =
  | { t: "cmd"; name: string; space?: boolean }
  | { t: "group"; body: Node[] }
  | { t: "char"; c: string }
  | { t: "env"; name: string; body: Node[] };

/** LaTeX → tokens → a tree of groups and environments. */
function parse(src: string): Node[] {
  let i = 0;
  const read = (until: string | null): Node[] => {
    const out: Node[] = [];
    while (i < src.length) {
      const c = src[i];
      if (c === "}" && until === "}") { i++; return out; }
      if (c === "{") { i++; out.push({ t: "group", body: read("}") }); continue; }
      if (c === "%") { while (i < src.length && src[i] !== "\n") i++; continue; }
      if (c === "\\") {
        const m = /^\\([a-zA-Z]+|.)/.exec(src.slice(i));
        if (!m) { i++; continue; }
        i += m[0].length;
        if (m[1] === "begin") {
          const env = /^\s*\{([a-zA-Z*]+)\}/.exec(src.slice(i));
          if (env) {
            i += env[0].length;
            out.push({ t: "env", name: env[1], body: read(`\\end{${env[1]}}`) });
            continue;
          }
        }
        if (m[1] === "end" && until?.startsWith("\\end{")) {
          const env = /^\s*\{([a-zA-Z*]+)\}/.exec(src.slice(i));
          if (env) i += env[0].length;
          return out;
        }
        // Letters of a command name end at the first non-letter; the space after it isn't
        // an argument, but is kept as a space in the output (`\leq b` → `<= b`).
        let space = false;
        if (/^[a-zA-Z]/.test(m[1])) while (src[i] === " ") { i++; space = true; }
        out.push({ t: "cmd", name: m[1], space });
        continue;
      }
      out.push({ t: "char", c });
      i++;
    }
    return out;
  };
  return read(null);
}

class Writer {
  unknown = new Set<string>();
  /** Inside a function's arguments, where `,` and `;` separate arguments. */
  depth = 0;

  nodes(list: Node[]): string {
    const parts: string[] = [];
    for (let k = 0; k < list.length; k++) {
      const n = list[k];
      const take = () => list[++k];
      // Several letters in a row: one variable each (Typst reads `ab` as one name).
      parts.push(this.node(n, take, () => list[k + 1]));
    }
    return join(parts);
  }

  /** An argument: a group's content, or a single token. */
  arg(n: Node | undefined): string {
    if (!n) return "";
    this.depth++;
    const s = n.t === "group" ? this.nodes(n.body) : this.node(n, () => undefined, () => undefined);
    this.depth--;
    return s;
  }

  /** A script (^, _): parentheses when it is more than one piece. */
  script(n: Node | undefined): string {
    if (!n) return '""';
    if (n.t === "cmd" && n.name === "circ") return "compose";
    const s = n.t === "group" ? this.nodes(n.body) : this.node(n, () => undefined, () => undefined);
    if (s === "") return '""';
    return /^([a-zA-Z]+(\.[a-zA-Z]+)*|\d+|\S)$/.test(s) || /^[a-zA-Z.]+\(.*\)$/.test(s) && balanced(s) ? s : `(${s})`;
  }

  node(n: Node, take: () => Node | undefined, peek: () => Node | undefined): string {
    switch (n.t) {
      case "group": return this.nodes(n.body);
      case "env": return this.env(n.name, n.body);
      case "char": return this.char(n.c, take, peek);
      case "cmd": return this.cmd(n.name, take, peek) + (n.space && n.name in SYMBOLS ? " " : "");
    }
  }

  char(c: string, take: () => Node | undefined, peek: () => Node | undefined): string {
    if (c === "^" || c === "_") {
      const next = take();
      // ^\circ is a degree sign.
      if (c === "^" && next?.t === "cmd" && next.name === "circ") return "degree";
      return c + this.script(next);
    }
    if (c === "/") return "\\/";
    if (c === "~") return "space";
    if (c === '"') return '\\"';
    if ((c === "," || c === ";") && this.depth > 0) return "\\" + c;
    if (c === "&") return "&";
    if (c === "'") return "'";
    if (c === "□") return "□";
    void peek;
    return c;
  }

  cmd(name: string, take: () => Node | undefined, peek: () => Node | undefined): string {
    if (name === "\\") return "\\\n";
    if (name === "frac" || name === "dfrac" || name === "tfrac" || name === "cfrac") {
      const s = `frac(${this.arg(take())}, ${this.arg(take())})`;
      return name === "dfrac" ? `display(${s})` : s;
    }
    if (name === "binom") return `binom(${this.arg(take())}, ${this.arg(take())})`;
    if (name === "sqrt") {
      const next = peek();
      if (next?.t === "char" && next.c === "[") {
        take();
        const idx: Node[] = [];
        for (let n = take(); n && !(n.t === "char" && n.c === "]"); n = take()) idx.push(n);
        this.depth++;
        const index = this.nodes(idx);
        this.depth--;
        return `root(${index}, ${this.arg(take())})`;
      }
      return `sqrt(${this.arg(take())})`;
    }
    if (name === "text" || name === "textrm" || name === "mbox" || name === "textit" || name === "textbf") {
      const n = take();
      return JSON.stringify(n?.t === "group" ? plain(n.body) : n ? plain([n]) : "");
    }
    if (name === "mathrm" || name === "operatorname" || name === "mathup") {
      let star = false;
      if (name === "operatorname" && peek()?.t === "char" && (peek() as { c: string }).c === "*") { take(); star = true; }
      const n = take();
      const inner = n?.t === "group" ? n.body : n ? [n] : [];
      const word = plain(inner).replace(/\s+/g, " ").trim();
      if (name === "operatorname") return star ? `op(${JSON.stringify(word)}, limits: #true)` : `op(${JSON.stringify(word)})`;
      // A single letter stays a letter (upright d, e, i); words become text.
      if (/^[a-zA-Z]$/.test(word)) return `upright(${word})`;
      if (/^[a-zA-Z]+$/.test(word)) return `upright(${JSON.stringify(word)})`;
      return `upright(${this.arg({ t: "group", body: inner })})`;
    }
    if (name === "mathbb") {
      const n = take();
      const s = this.arg(n);
      return DOUBLE_STRUCK.has(s) ? s + s : `bb(${s})`;
    }
    if (name === "overset" || name === "underset" || name === "stackrel") {
      const top = this.arg(take());
      const base = this.arg(take());
      return `limits(${base})${name === "underset" ? "_" : "^"}(${top})`;
    }
    if (name === "underbrace" || name === "overbrace") {
      const body = this.arg(take());
      const next = peek();
      if (next?.t === "char" && (next.c === "_" || next.c === "^")) {
        take();
        return `${name}(${body}, ${this.arg(take())})`;
      }
      return `${name}(${body})`;
    }
    if (name === "boxed") return `#box(stroke: 0.5pt, inset: 3pt, $${this.arg(take())}$)`;
    if (name === "xrightarrow" || name === "xleftarrow") return `stretch(${name === "xrightarrow" ? "->" : "<-"})^(${this.arg(take())})`;
    if (name === "left" || name === "right" || name === "bigl" || name === "bigr" || name === "Bigl" || name === "Bigr" || name === "big" || name === "Big" || name === "bigg" || name === "Bigg") {
      // Typst sizes brackets by itself; keep the bracket, drop the sizing.
      const d = take();
      if (!d) return "";
      if (d.t === "char") return d.c === "." ? "" : d.c === "|" ? "|" : d.c;
      if (d.t === "cmd") return SYMBOLS[d.name] ?? d.name;
      return "";
    }
    if (name in WRAP) {
      const fn = WRAP[name];
      if (fn === "display") return "";
      return `${fn}(${this.arg(take())})`;
    }
    if (name in SYMBOLS) return SYMBOLS[name];
    if (name === "label" || name === "nonumber" || name === "notag" || name === "tag") {
      if (name === "label" || name === "tag") take();
      return "";
    }
    this.unknown.add("\\" + name);
    return /^[a-zA-Z]+$/.test(name) ? name : name;
  }

  env(name: string, body: Node[]): string {
    const rows = splitRows(body).map((cells) => cells.map((c) => { this.depth++; const s = this.nodes(c).trim(); this.depth--; return s; }));
    const base = name.replace("*", "");
    if (base === "cases") return `cases(${rows.map((r) => r.join(" & ")).join(", ")})`;
    const delim: Record<string, string | null> = { pmatrix: null, bmatrix: '"["', Bmatrix: '"{"', vmatrix: '"|"', Vmatrix: '"||"', matrix: "#none", smallmatrix: "#none" };
    if (base in delim) {
      const d = delim[base];
      return `mat(${d ? `delim: ${d}, ` : ""}${rows.map((r) => r.join(", ")).join("; ")})`;
    }
    // aligned, align, gathered, split …: lines with their alignment points.
    return rows.map((r) => r.join(" & ")).join(" \\\n");
  }
}

/** Rows (split at \\) of cells (split at &), outside nested groups. */
function splitRows(body: Node[]): Node[][][] {
  const rows: Node[][][] = [[[]]];
  for (const n of body) {
    const row = rows[rows.length - 1];
    if (n.t === "cmd" && n.name === "\\") rows.push([[]]);
    else if (n.t === "char" && n.c === "&") row.push([]);
    else row[row.length - 1].push(n);
  }
  // A trailing \\ leaves an empty last row.
  const last = rows[rows.length - 1];
  if (rows.length > 1 && last.length === 1 && last[0].every((n) => n.t === "char" && /\s/.test(n.c))) rows.pop();
  return rows;
}

/** The text of a \text{…} argument. */
function plain(nodes: Node[]): string {
  return nodes
    .map((n) => (n.t === "char" ? n.c : n.t === "group" ? plain(n.body) : n.t === "cmd" ? (n.name === "," || n.name === " " || n.name === "quad" ? " " : /^[a-zA-Z]+$/.test(n.name) ? "" : n.name) : ""))
    .join("");
}

function balanced(s: string): boolean {
  let d = 0;
  for (let i = 0; i < s.length; i++) {
    if (s[i] === "\\") { i++; continue; }
    if (s[i] === "(") d++;
    if (s[i] === ")" && --d === 0 && i < s.length - 1) return false;
  }
  return d === 0;
}

/**
 * Joins pieces: letters and names next to each other need a space between
 * them (`a b`, `2 pi`), other pieces don't, and runs of space shrink to one.
 */
function join(parts: string[]): string {
  let out = "";
  for (const p of parts) {
    if (p === "") continue;
    if (/^\s+$/.test(p)) {
      if (out && !/\s$/.test(out)) out += " ";
      continue;
    }
    // □ is an empty place that will hold a letter or a name: it needs space like one.
    if (/\d$/.test(out) && /^\d/.test(p)) out += p; // digits stay one number
    else if (/[a-zA-Z0-9□]$/.test(out) && /^[a-zA-Z0-9□]/.test(p)) out += " " + p;
    else out += p;
  }
  return out.replace(/[ \t]+/g, " ").replace(/ ?\n ?/g, "\n");
}

export interface TypstResult {
  text: string;
  /** Commands that have no Typst counterpart here; written by their name. */
  unknown: string[];
}

/** The formula in Typst math syntax (without the surrounding `$`). */
export function latexToTypst(latex: string): TypstResult {
  const w = new Writer();
  const text = w.nodes(parse(latex)).trim();
  return { text, unknown: [...w.unknown] };
}

export type TypstMode = "inline" | "display" | "numbered" | "lines" | "raw";

/**
 * The text for a .typ file. `lines` are the formula's lines, already in Typst.
 * Empty places become `""` (an empty argument is an error in Typst), and the
 * first one is selected afterwards, so typing replaces it.
 */
export function typstFormulaText(lines: string[], mode: TypstMode, opts: { label?: string; before?: string; after?: string } = {}): { text: string; from: number; to: number } {
  const body = lines.join(" \\\n  ");
  const label = opts.label?.trim() && (mode === "numbered" || mode === "lines") ? ` <${opts.label.trim()}>` : "";
  let text: string;
  if (mode === "raw") text = body;
  else if (mode === "inline") text = `$${body.replace(/\s*\n\s*/g, " ")}$`;
  else text = lines.length > 1 ? `$\n  ${body}\n$${label}` : `$ ${body} $${label}`;
  if (mode !== "inline" && mode !== "raw") {
    if (opts.before?.trim()) text = "\n" + text;
    if (opts.after?.trim()) text = text + "\n";
  }
  return fillSlots(text);
}

/** □ → `""` (in a string: nothing), with the first one's place. */
export function fillSlots(text: string): { text: string; from: number; to: number } {
  let out = "";
  let inString = false;
  let first: [number, number] | null = null;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (c === "\\" && inString) { out += c + (text[i + 1] ?? ""); i++; continue; }
    if (c === '"') inString = !inString;
    if (c === "□") {
      const at = out.length;
      if (inString) first ??= [at, at];
      else { out += '""'; first ??= [at, at + 2]; }
      continue;
    }
    out += c;
  }
  const end = out.length;
  return { text: out, from: first ? first[0] : end, to: first ? first[1] : end };
}

/** Whether a .typ document numbers its equations (`#set math.equation(numbering: …)`). */
export function numbersEquations(doc: string): boolean {
  return /#set\s+math\.equation\s*\([^)]*numbering/.test(doc);
}

/** Where a `#set` rule goes: after the `#set`/`#import`/`#show` lines at the top, else at the start. */
export function setRulePos(doc: string): number {
  let pos = 0;
  const re = /^[^\n]*(\n|$)/gm;
  for (let m; (m = re.exec(doc)) && m[0] !== ""; ) {
    const line = m[0].trim();
    if (/^#(set|import|show|let)\b/.test(line)) pos = m.index + m[0].length;
    else if (line !== "" && !line.startsWith("//")) break;
  }
  return pos;
}
