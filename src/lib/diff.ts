// Line diff for comparing two versions of a file (conflict "Compare"), in the
// same shape the Git diff view renders.

export type DiffLine = { kind: "add" | "del" | "ctx" | "hunk"; text: string; old: number | null; new: number | null };

/** Above this many line pairs in the changed middle, skip the LCS and show it as replaced. */
const MAX_CELLS = 4_000_000;

/** Unified line diff from `a` (old) to `b` (new), with `context` unchanged lines around each change. */
export function diffLines(a: string, b: string, context = 3): DiffLine[] {
  const A = a.split(/\r?\n/);
  const B = b.split(/\r?\n/);
  let start = 0;
  while (start < A.length && start < B.length && A[start] === B[start]) start++;
  let endA = A.length;
  let endB = B.length;
  while (endA > start && endB > start && A[endA - 1] === B[endB - 1]) {
    endA--;
    endB--;
  }
  const ops: ("=" | "-" | "+")[] = [];
  for (let i = 0; i < start; i++) ops.push("=");
  ops.push(...middle(A.slice(start, endA), B.slice(start, endB)));
  for (let i = endA; i < A.length; i++) ops.push("=");

  // Ops → lines with numbers, then keep only hunks with context.
  const all: DiffLine[] = [];
  let o = 0;
  let n = 0;
  for (const op of ops) {
    if (op === "=") all.push({ kind: "ctx", text: A[o], old: ++o, new: ++n });
    else if (op === "-") all.push({ kind: "del", text: A[o], old: ++o, new: null });
    else all.push({ kind: "add", text: B[n], old: null, new: ++n });
  }
  const keep = all.map(() => false);
  all.forEach((l, i) => {
    if (l.kind === "ctx") return;
    for (let j = Math.max(0, i - context); j <= Math.min(all.length - 1, i + context); j++) keep[j] = true;
  });
  const out: DiffLine[] = [];
  for (let i = 0; i < all.length; i++) {
    if (!keep[i]) continue;
    if (i === 0 || !keep[i - 1]) out.push({ kind: "hunk", text: "", old: null, new: null });
    out.push(all[i]);
  }
  return out;
}

/** LCS-based ops for the part that differs. */
function middle(A: string[], B: string[]): ("=" | "-" | "+")[] {
  const n = A.length;
  const m = B.length;
  if (n === 0) return B.map(() => "+");
  if (m === 0) return A.map(() => "-");
  if (n * m > MAX_CELLS) return [...A.map(() => "-" as const), ...B.map(() => "+" as const)];
  // lcs[i][j] = LCS length of A[i..] and B[j..], flattened.
  const w = m + 1;
  const lcs = new Uint32Array((n + 1) * w);
  for (let i = n - 1; i >= 0; i--) {
    for (let j = m - 1; j >= 0; j--) {
      lcs[i * w + j] = A[i] === B[j] ? lcs[(i + 1) * w + j + 1] + 1 : Math.max(lcs[(i + 1) * w + j], lcs[i * w + j + 1]);
    }
  }
  const ops: ("=" | "-" | "+")[] = [];
  let i = 0;
  let j = 0;
  while (i < n && j < m) {
    if (A[i] === B[j]) {
      ops.push("=");
      i++;
      j++;
    } else if (lcs[(i + 1) * w + j] >= lcs[i * w + j + 1]) {
      ops.push("-");
      i++;
    } else {
      ops.push("+");
      j++;
    }
  }
  while (i++ < n) ops.push("-");
  while (j++ < m) ops.push("+");
  return ops;
}

/** Git's unified diff → display lines with old/new line numbers; file headers dropped. */
export function parseUnified(text: string): DiffLine[] {
  const out: DiffLine[] = [];
  let o = 0;
  let n = 0;
  let inHunk = false;
  for (const l of text.split("\n")) {
    const m = l.match(/^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@(.*)$/);
    if (m) {
      o = +m[1];
      n = +m[2];
      inHunk = true;
      out.push({ kind: "hunk", text: m[3].trim(), old: null, new: null });
    } else if (!inHunk) {
      continue;
    } else if (l.startsWith("+")) {
      out.push({ kind: "add", text: l.slice(1), old: null, new: n++ });
    } else if (l.startsWith("-")) {
      out.push({ kind: "del", text: l.slice(1), old: o++, new: null });
    } else if (l.startsWith(" ")) {
      out.push({ kind: "ctx", text: l.slice(1), old: o++, new: n++ });
    } else if (l.startsWith("\\")) {
      out.push({ kind: "hunk", text: l.slice(2), old: null, new: null });
    } else if (l.startsWith("diff --git")) {
      inHunk = false;
    }
  }
  return out;
}

/** Images and PDFs: the Git diffs show these as pictures, before and after, instead of a text diff. */
const PICTURES = new Set(["png", "jpg", "jpeg", "gif", "svg", "webp", "bmp", "pdf"]);

/** The file's extension, lower-case, if the diffs show it as a picture. */
export function pictureExt(path: string): string | null {
  const name = path.split("/").pop()!;
  const dot = name.lastIndexOf(".");
  const ext = dot > 0 ? name.slice(dot + 1).toLowerCase() : "";
  return PICTURES.has(ext) ? ext : null;
}
