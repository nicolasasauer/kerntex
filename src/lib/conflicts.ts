// Conflict markers Git writes into a file when a pull merges changes to the
// same lines, and the text that results from choosing a side for each spot.
//
//   <<<<<<< HEAD              your version (the local branch)
//   …
//   ||||||| base              (only with merge.conflictStyle = diff3/zdiff3)
//   …
//   =======
//   …                         the remote's version
//   >>>>>>> origin/main

export type Choice = "mine" | "theirs" | "both";

export interface Conflict {
  mine: string[];
  theirs: string[];
}

export type Part = { kind: "text"; lines: string[] } | { kind: "conflict"; conflict: Conflict };

export interface Parsed {
  parts: Part[];
  /** The conflicts in order (the same objects as in `parts`). */
  conflicts: Conflict[];
  eol: string;
}

/** Splits a file into plain text and conflicts. Unclosed markers stay plain text. */
export function parseConflicts(text: string): Parsed {
  const eol = text.includes("\r\n") ? "\r\n" : "\n";
  const lines = text.split(/\r?\n/);
  const parts: Part[] = [];
  const conflicts: Conflict[] = [];
  let plain: string[] = [];
  let i = 0;
  while (i < lines.length) {
    const end = lines[i].startsWith("<<<<<<<") ? closing(lines, i) : null;
    if (!end) {
      plain.push(lines[i++]);
      continue;
    }
    if (plain.length) parts.push({ kind: "text", lines: plain });
    plain = [];
    const conflict: Conflict = { mine: lines.slice(i + 1, end.base ?? end.sep), theirs: lines.slice(end.sep + 1, end.close) };
    parts.push({ kind: "conflict", conflict });
    conflicts.push(conflict);
    i = end.close + 1;
  }
  if (plain.length || parts.length === 0) parts.push({ kind: "text", lines: plain });
  return { parts, conflicts, eol };
}

/** Where the conflict opened at `start` has its base, separator and end marker. */
function closing(lines: string[], start: number): { base: number | null; sep: number; close: number } | null {
  let base: number | null = null;
  let sep: number | null = null;
  for (let j = start + 1; j < lines.length; j++) {
    const l = lines[j];
    if (l.startsWith("<<<<<<<")) return null;
    if (sep === null && base === null && l.startsWith("|||||||")) base = j;
    else if (sep === null && l === "=======") sep = j;
    else if (sep !== null && l.startsWith(">>>>>>>")) return { base, sep, close: j };
  }
  return null;
}

export function chosenLines(c: Conflict, choice: Choice): string[] {
  return choice === "mine" ? c.mine : choice === "theirs" ? c.theirs : [...c.mine, ...c.theirs];
}

/** The file with every conflict replaced by the chosen version. */
export function resolveText(p: Parsed, choices: Choice[]): string {
  const out: string[] = [];
  let k = 0;
  for (const part of p.parts) {
    if (part.kind === "text") out.push(...part.lines);
    else out.push(...chosenLines(part.conflict, choices[k++]));
  }
  return out.join(p.eol);
}
