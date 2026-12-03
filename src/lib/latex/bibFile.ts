// Which .bib file new entries go into, and how they are added to it.

/** Project-relative path of `rel` as written in a file inside `dir` ("" = root). */
function inDir(dir: string, rel: string): string {
  const parts = (dir ? `${dir}/${rel}` : rel).split("/");
  const out: string[] = [];
  for (const p of parts) {
    if (p === "..") out.pop();
    else if (p && p !== ".") out.push(p);
  }
  return out.join("/");
}

/**
 * The .bib files a main file uses: `\addbibresource{…}`, `\bibliography{a,b}`
 * (without extension) or Typst's `#bibliography("…")` / `#bibliography(("a.bib", "b.bib"))`.
 * Paths are project-relative.
 */
export function bibResources(mainText: string, mainPath: string): string[] {
  const dir = mainPath.includes("/") ? mainPath.slice(0, mainPath.lastIndexOf("/")) : "";
  const code = mainText.replace(/(^|[^\\])%.*$/gm, "$1");
  const found: string[] = [];
  for (const m of code.matchAll(/\\addbibresource\s*(?:\[[^\]]*\])?\s*\{([^}]+)\}/g)) found.push(m[1].trim());
  for (const m of code.matchAll(/\\bibliography\s*\{([^}]+)\}/g)) {
    for (const name of m[1].split(",")) if (name.trim()) found.push(/\.bib$/i.test(name.trim()) ? name.trim() : `${name.trim()}.bib`);
  }
  for (const m of mainText.replace(/\/\/.*$/gm, "").matchAll(/#bibliography\(\s*(\([^)]*\)|"[^"]*")/g)) {
    for (const q of m[1].matchAll(/"([^"]+)"/g)) found.push(q[1]);
  }
  return [...new Set(found.filter((f) => !/^https?:/.test(f)).map((f) => inDir(dir, f)))];
}

/** Does the document load biblatex (as opposed to BibTeX styles)? */
export function usesBiblatex(mainText: string): boolean {
  return /\\usepackage\s*(?:\[[^\]]*\])?\s*\{[^}]*\bbiblatex\b/.test(mainText.replace(/(^|[^\\])%.*$/gm, "$1"));
}

/**
 * Where new entries go: the first .bib the document uses that exists, else
 * the first it names (to be created), else the project's only/first .bib,
 * else a new `references.bib` next to the main file. `referenced`: whether
 * the document already uses that file.
 */
export function chooseBib(used: string[], existing: string[], mainPath: string | null): { path: string; exists: boolean; referenced: boolean } {
  const have = new Set(existing);
  const usedExisting = used.find((u) => have.has(u));
  if (usedExisting) return { path: usedExisting, exists: true, referenced: true };
  if (used.length > 0) return { path: used[0], exists: false, referenced: true };
  if (existing.length > 0) return { path: existing[0], exists: true, referenced: false };
  const dir = mainPath?.includes("/") ? mainPath.slice(0, mainPath.lastIndexOf("/") + 1) : "";
  return { path: `${dir}references.bib`, exists: false, referenced: false };
}

/** `current` with `entries` added at the end, one blank line between. */
export function appendEntries(current: string, entries: string): string {
  const head = current.replace(/\s+$/, "");
  return `${head}${head ? "\n\n" : ""}${entries.trim()}\n`;
}

/** The line to add to the document so it uses `bib`. */
export function bibHint(bib: string, mainPath: string | null, typst: boolean, biblatex: boolean): string {
  const dir = mainPath?.includes("/") ? mainPath.slice(0, mainPath.lastIndexOf("/") + 1) : "";
  const rel = dir && bib.startsWith(dir) ? bib.slice(dir.length) : bib;
  if (typst) return `#bibliography("${rel}")`;
  return biblatex ? `\\addbibresource{${rel}}` : `\\bibliography{${rel.replace(/\.bib$/i, "")}}`;
}
