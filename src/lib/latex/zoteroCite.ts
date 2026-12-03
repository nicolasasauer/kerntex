// Turns references picked in Zotero (src-tauri/src/core/zotero.rs) into the
// text to insert: `\cite{…}` in LaTeX, `@key` in Typst, or just the keys when
// the cursor is already inside a `\cite{…}`.
import type { ZoteroPick } from "../types";

/** Short forms of Zotero's locator labels, as they appear in a citation. */
const SHORT: Record<string, string> = {
  page: "p.",
  chapter: "ch.",
  section: "sec.",
  paragraph: "para.",
  volume: "vol.",
  figure: "fig.",
  line: "l.",
  note: "n.",
  verse: "v.",
  column: "col.",
  number: "no.",
};

/** "p. 12", "ch. 3", or "" without a locator. */
function locator(p: ZoteroPick): string {
  const loc = p.locator?.trim();
  if (!loc) return "";
  const label = p.label?.trim() || "page";
  return `${SHORT[label] ?? label} ${loc}`;
}

/** Everything after the key: locator and suffix. */
function postnote(p: ZoteroPick): string {
  return [locator(p), p.suffix?.trim() ?? ""].filter(Boolean).join(" ");
}

/** Is the cursor in the key list of `\cite{…}`, `\parencite[…]{…}`, `\citet*{…}` …? */
export function insideCiteKeys(before: string): boolean {
  return /\\[a-zA-Z]*cite[a-zA-Z]*\*?(?:\[[^\]]*\]){0,2}\{[^{}]*$/.test(before);
}

function latex(picks: ZoteroPick[], before: string): string {
  if (insideCiteKeys(before)) {
    const keys = picks.map((p) => p.citationKey).join(",");
    return /[{,]\s*$/.test(before) ? keys : `,${keys}`;
  }
  const simple = picks.every((p) => !p.prefix?.trim() && !postnote(p));
  const cites = simple
    ? `\\cite{${picks.map((p) => p.citationKey).join(",")}}`
    : picks
        .map((p) => {
          const pre = p.prefix?.trim() ?? "";
          const post = postnote(p);
          const opts = pre ? `[${pre}][${post}]` : post ? `[${post}]` : "";
          return `\\cite${opts}{${p.citationKey}}`;
        })
        .join(", ");
  // Right after a word: a non-breaking space, as in "Knuth~\cite{knuth84}".
  return /[^\s~(\[{]$/.test(before) ? `~${cites}` : cites;
}

/** Typst label characters; other keys need `label("…")`. */
const PLAIN_KEY = /^[\p{L}\p{N}_][\p{L}\p{N}_\-:.]*$/u;

function typst(picks: ZoteroPick[], before: string, after: string): string {
  const cites = picks
    .map((p) => {
      const post = postnote(p);
      if (PLAIN_KEY.test(p.citationKey) && !p.suppressAuthor && !/[.:]$/.test(p.citationKey)) {
        return post ? `@${p.citationKey}[${post.replace(/[\]\\]/g, "\\$&")}]` : `@${p.citationKey}`;
      }
      const label = PLAIN_KEY.test(p.citationKey) ? `<${p.citationKey}>` : `label(${JSON.stringify(p.citationKey)})`;
      const args = [label, post && `supplement: ${JSON.stringify(post)}`, p.suppressAuthor && `form: "year"`].filter(Boolean);
      return `#cite(${args.join(", ")})`;
    })
    .join(" ");
  const lead = /\S$/.test(before) ? " " : "";
  const trail = /^[\p{L}\p{N}_]/u.test(after) ? " " : "";
  return lead + cites + trail;
}

/**
 * The text to insert for `picks` at a cursor with `before` / `after` on its
 * line. Empty for no picks.
 */
export function formatCitation(picks: ZoteroPick[], ctx: { typst: boolean; before: string; after: string }): string {
  if (picks.length === 0) return "";
  return ctx.typst ? typst(picks, ctx.before, ctx.after) : latex(picks, ctx.before);
}

/** Picked keys that no `.bib` file of the project defines (yet). */
export function missingKeys(picks: Pick<ZoteroPick, "citationKey">[], known: Iterable<string>): string[] {
  const have = new Set(known);
  return [...new Set(picks.map((p) => p.citationKey))].filter((k) => !have.has(k));
}
