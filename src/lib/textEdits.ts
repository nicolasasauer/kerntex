// Applying a quick fix's text edits to the editor's text (pure, tested in
// `scripts/text-edits.test.mjs`).

/** The part of a `TextEdit` this needs (see `types.ts`). */
export interface Edit {
  line: number;
  column: number;
  old: string;
  new: string;
}

/**
 * `text` with the edits applied, or null if one of them no longer matches.
 * The editor holds `\n` line breaks only, while edits are computed from the
 * file on disk, which may have Windows line endings: `\r` is ignored when
 * comparing, and an edit spans as much editor text as its `old` text without
 * `\r` (its end column would count the `\r`).
 */
export function applyEdits(text: string, edits: Edit[]): string | null {
  const starts = [0];
  for (let i = 0; i < text.length; i++) if (text[i] === "\n") starts.push(i + 1);
  const offset = (line: number, column: number) => (line >= 1 && line - 1 < starts.length ? starts[line - 1] + column - 1 : -1);
  const spans = edits
    .map((e) => {
      const old = e.old.replace(/\r/g, "");
      const from = offset(e.line, e.column);
      return { old, insert: e.new.replace(/\r/g, ""), from, to: from + old.length };
    })
    .sort((a, b) => b.from - a.from);
  let out = text;
  let limit = Infinity;
  for (const { old, insert, from, to } of spans) {
    // Overlapping edits would garble the text.
    if (from < 0 || to > limit || out.slice(from, to) !== old) return null;
    out = out.slice(0, from) + insert + out.slice(to);
    limit = from;
  }
  return out;
}
