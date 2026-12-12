// The document's own math commands (`\newcommand{\R}{\mathbb{R}}`,
// `\DeclareMathOperator{\Tr}{Tr}` …): for KaTeX, so the previews show them,
// and as building blocks of their own in the formula builder.
//
// Free of imports apart from types, so scripts/formula.test.mjs can load it.

import type { Block } from "./catalog";

export interface Macro {
  /** With backslash: `\R`. */
  name: string;
  /** Number of arguments, the optional one included. */
  args: number;
  /** Default of the optional first argument (`\newcommand{\x}[2][1]{…}`), or null. */
  optional: string | null;
  body: string;
}

const SLOT = "□";

/** Text of the brace group starting at `i` (which must be `{`), and the index after it; null if unbalanced. */
function group(s: string, i: number): [string, number] | null {
  if (s[i] !== "{") return null;
  let depth = 0;
  for (let j = i; j < s.length; j++) {
    const c = s[j];
    if (c === "\\") { j++; continue; }
    if (c === "{") depth++;
    else if (c === "}" && --depth === 0) return [s.slice(i + 1, j), j + 1];
  }
  return null;
}

function skipSpace(s: string, i: number): number {
  while (i < s.length && /\s/.test(s[i])) i++;
  return i;
}

/** `[…]` at `i`, and the index after it. */
function bracket(s: string, i: number): [string, number] | null {
  if (s[i] !== "[") return null;
  const end = s.indexOf("]", i);
  return end < 0 ? null : [s.slice(i + 1, end), end + 1];
}

/** Every macro defined in `text` (later definitions win), in order of first appearance. */
export function parseMacros(text: string): Macro[] {
  const src = text.replace(/(^|[^\\])%.*$/gm, "$1");
  const found = new Map<string, Macro>();
  const re = /\\(newcommand|renewcommand|providecommand|DeclareMathOperator|def)\b(\*?)/g;
  for (let m; (m = re.exec(src)); ) {
    const kind = m[1];
    let i = skipSpace(src, m.index + m[0].length);
    let name: string | null = null;
    if (src[i] === "{") {
      const g = group(src, i);
      if (!g) continue;
      name = g[0].trim();
      i = g[1];
    } else {
      const n = /^\\([a-zA-Z]+|.)/.exec(src.slice(i));
      if (!n) continue;
      name = n[0];
      i += n[0].length;
    }
    if (!/^\\([a-zA-Z]+|.)$/.test(name)) continue;
    if (kind === "DeclareMathOperator") {
      const g = group(src, skipSpace(src, i));
      if (!g) continue;
      found.set(name, { name, args: 0, optional: null, body: `\\operatorname${m[2]}{${g[0]}}` });
      re.lastIndex = g[1];
      continue;
    }
    let args = 0;
    let optional: string | null = null;
    if (kind === "def") {
      // \def\x#1#2{…}: count the parameters.
      const params = /^(#\d)*/.exec(src.slice(i))![0];
      args = params.length / 2;
      i += params.length;
    } else {
      i = skipSpace(src, i);
      const n = bracket(src, i);
      if (n) {
        args = Number(n[0]) || 0;
        i = skipSpace(src, n[1]);
        const d = bracket(src, i);
        if (d) {
          optional = d[0];
          i = skipSpace(src, d[1]);
        }
      }
    }
    const body = group(src, skipSpace(src, i));
    if (!body) continue;
    if (kind === "providecommand" && found.has(name)) continue;
    found.set(name, { name, args, optional, body: body[0] });
    re.lastIndex = body[1];
  }
  return [...found.values()];
}

/**
 * The macros as KaTeX takes them. KaTeX has no optional arguments: one with a
 * default gets that default and asks for the others only.
 */
export function katexMacros(macros: Macro[]): Record<string, string> {
  const out: Record<string, string> = {};
  for (const m of macros) {
    if (m.optional == null) {
      out[m.name] = m.body;
      continue;
    }
    out[m.name] = m.body.replace(/#(\d)/g, (_, d) => (d === "1" ? m.optional! : `#${Number(d) - 1}`));
  }
  return out;
}

/** Building blocks for the formula builder: `\abs{□}` for a macro with one argument. */
export function macroBlocks(macros: Macro[]): Block[] {
  return macros
    .filter((m) => /^\\[a-zA-Z]+$/.test(m.name))
    .map((m) => {
      const n = m.optional == null ? m.args : m.args - 1;
      return {
        id: `m:${m.name}`,
        category: "Your commands" as const,
        name: m.name,
        keywords: `${m.name.slice(1)} ${m.body.replace(/#\d/g, " ")} own custom eigene`,
        latex: m.name + `{${SLOT}}`.repeat(Math.max(0, n)),
      };
    });
}
