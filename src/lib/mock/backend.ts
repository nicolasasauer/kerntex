// In-memory stand-in for the Rust backend, used only by `npm run dev` in a
// normal browser (never bundled into the app). Lets the UI be developed and
// screenshot without Tauri.

import welcomeTex from "../../../src-tauri/templates/welcome/main.tex?raw";
import welcomeBib from "../../../src-tauri/templates/welcome/references.bib?raw";
import articleTex from "../../../src-tauri/templates/article.tex?raw";
import welcomeTyp from "../../../src-tauri/templates/typst-welcome/main.typ?raw";
import welcomeTypBib from "../../../src-tauri/templates/typst-welcome/references.bib?raw";
import latexPdfUrl from "./sample.pdf?url";
// The Typst tour, compiled: `cargo test --lib mock_typst_sample -- --ignored` (core/typst_engine.rs).
import typstPdfUrl from "./typst-sample.pdf?url";
import exampleImageUrl from "../../../src-tauri/templates/welcome/images/example.png?url";
import sampleDetails from "./details.json";
import { contentTag } from "../workspace.svelte";
import type { BuildDetails, CiteRef, CompileRequest, CompileResult, Diagnostic, FileNode, ProjectInfo, SearchQuery, SearchMatch, MatchAt } from "../types";

const emptyDetails: BuildDetails = { program: null, format: null, documentClass: null, packages: [], passes: 0, enginePath: null, outDir: null, logPath: null };

// `?demo=typst` opens the Typst tour instead of the LaTeX one.
const demoTypst = typeof location !== "undefined" && new URLSearchParams(location.search).get("demo") === "typst";
const PROJECT_NAME = demoTypst ? "Welcome to Typst" : "Welcome to KernTeX";
const ROOT = `/home/demo/Documents/${PROJECT_NAME}`;
const MAIN = demoTypst ? "main.typ" : "main.tex";
const samplePdfUrl = demoTypst ? typstPdfUrl : latexPdfUrl;
// The appendix is included, so the outline and project search span two files.
const mockMainTex = welcomeTex.replace("\\end{document}", "\\appendix\n\\input{chapters/appendix}\n\n\\end{document}");
const files = new Map<string, string>(demoTypst ? [
  ["main.typ", welcomeTyp],
  ["references.bib", welcomeTypBib],
  ["images/example.png", "<binary>"],
] : [
  ["main.tex", mockMainTex],
  ["references.bib", welcomeBib],
  ["images/example.png", "<binary>"],
  ["chapters/appendix.tex", "% !TEX root = ../main.tex\n\\section{Appendix}\nMore contnet, see teh \\ref{sec:intro}.\n"],
  ["main.aux", ""],
  ["main.log", ""],
]);
const dirs = new Set(demoTypst ? ["images"] : ["images", "chapters"]);
/** Pages the SyncTeX stand-in assumes the sample PDF has. */
const MOCK_PAGES = 4;
let settings: Record<string, unknown> = { version: 1 };
const listeners = new Map<string, ((p: unknown) => void)[]>();
let cancelFlag = false;
const MOCK_TYPOS: Record<string, string[]> = { teh: ["the", "tech", "ten"], contnet: ["content", "contend"], recieve: ["receive"], documnet: ["document"], Fehlr: ["Fehler"] };
const mockDictionary = new Set<string>();
const demoProblems = typeof location !== "undefined" && new URLSearchParams(location.search).get("demo") === "problems";
// `?demo=firstrun`: the first compile simulates Tectonic's one-time package download.
let demoFirstRun = typeof location !== "undefined" && new URLSearchParams(location.search).get("demo") === "firstrun";

const delay = (ms: number) => new Promise((r) => setTimeout(r, ms));
const err = (title: string, hint?: string) => ({ source: "fileSystem", title, detail: null, hint: hint ?? null });

function mockSearchRegex(q: SearchQuery): RegExp {
  if (!q.query) throw { source: "app", title: "Nothing to search for", detail: null, hint: "Type the text you want to find." };
  let src = q.regex ? q.query : q.query.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  if (q.wholeWord) src = (/^\w/.test(q.query) ? "\\b" : "") + `(?:${src})` + (/\w$/.test(q.query) ? "\\b" : "");
  try {
    return new RegExp(src, `gmu${q.caseSensitive ? "" : "i"}`);
  } catch (e) {
    throw { source: "app", title: "The regular expression isn't valid", detail: String((e as Error).message), hint: `Check brackets and escapes in “${q.query}”. To search for a character like ( [ . * + ? \\ literally, put a backslash before it, or switch off “Regular expression”.` };
  }
}

function mockMatches(text: string, re: RegExp): SearchMatch[] {
  const starts = [0];
  for (let i = text.indexOf("\n"); i >= 0; i = text.indexOf("\n", i + 1)) starts.push(i + 1);
  const pos = (o: number) => {
    let l = starts.length - 1;
    while (starts[l] > o) l--;
    return [l + 1, o - starts[l] + 1];
  };
  const out: SearchMatch[] = [];
  for (const m of text.matchAll(re)) {
    if (!m[0]) continue;
    const [line, column] = pos(m.index!);
    const [endLine, endColumn] = pos(m.index! + m[0].length);
    const lineText = text.slice(starts[line - 1], starts[line] != null ? starts[line] - 1 : text.length);
    const indent = lineText.length - lineText.trimStart().length;
    const from = Math.max(0, column - 1 - indent);
    out.push({ line, column, endLine, endColumn, preview: lineText.trimStart(), previewFrom: from, previewTo: endLine === line ? endColumn - 1 - indent : lineText.length - indent });
  }
  return out;
}

function mockReplace(text: string, re: RegExp, replacement: string, regex: boolean, only: MatchAt[] | null): { text: string; count: number } {
  const want = only ? new Set(only.map((o) => `${o.line}:${o.column}`)) : null;
  let count = 0;
  let found = 0;
  const out = text.replace(re, (...args) => {
    const m = args[0] as string;
    const offset = args.find((x, i) => i > 0 && typeof x === "number") as number;
    const before = text.slice(0, offset);
    const line = before.split("\n").length;
    const col = offset - before.lastIndexOf("\n");
    if (!m || (want && !want.has(`${line}:${col}`))) return m;
    if (want) found++;
    count++;
    return regex ? m.replace(new RegExp(re.source, re.flags.replace("g", "")), replacement) : replacement;
  });
  if (want && found !== want.size) throw { source: "app", title: "The text changed since the search", detail: null, hint: "Nothing was replaced. Search again, then replace." };
  return { text: out, count };
}

function tree(): FileNode[] {
  const rootNodes: FileNode[] = [];
  const byPath = new Map<string, FileNode>();
  const ensureDir = (p: string): FileNode[] => {
    if (!p) return rootNodes;
    let n = byPath.get(p);
    if (!n) {
      const i = p.lastIndexOf("/");
      n = { name: p.slice(i + 1), path: p, isDir: true, generated: false, children: [] };
      byPath.set(p, n);
      ensureDir(i > 0 ? p.slice(0, i) : "").push(n);
    }
    return n.children;
  };
  for (const d of dirs) ensureDir(d);
  for (const f of files.keys()) {
    const i = f.lastIndexOf("/");
    const name = f.slice(i + 1);
    ensureDir(i > 0 ? f.slice(0, i) : "").push({
      name, path: f, isDir: false, generated: /\.(aux|log|out|toc|synctex\.gz|bbl|blg|bcf)$/.test(name) && !name.endsWith(".bbl"), children: [],
    });
  }
  const sort = (ns: FileNode[]) => {
    ns.sort((a, b) => Number(b.isDir) - Number(a.isDir) || a.name.toLowerCase().localeCompare(b.name.toLowerCase()));
    ns.forEach((n) => sort(n.children));
  };
  sort(rootNodes);
  return rootNodes;
}

function emit(event: string, payload: unknown) {
  listeners.get(event)?.forEach((cb) => cb(payload));
}

/** Dev console: `__mock.externalEdit("main.tex", "…")` simulates another program changing (null: deleting) a file. */
function externalEdit(path: string, text: string | null) {
  if (text == null) files.delete(path);
  else files.set(path, text);
  emit("fs://changed", { root: ROOT, changes: [{ path, exists: text != null }] });
}
/** `__mock.readOnly("main.tex")`: saving that file fails, as for a write-protected or locked file. */
const readOnly = new Set<string>();
/** Counters for the end-to-end tests (`tests/e2e/`): builds started, running now, most at once. */
const stats = { compiles: 0, running: 0, maxRunning: 0 };
if (typeof window !== "undefined") (window as any).__mock = { externalEdit, readOnly: (p: string, on = true) => (on ? readOnly.add(p) : readOnly.delete(p)), read: (p: string) => files.get(p), requireSignIn: (on = true) => (mockSignIn = on), denyGithub: (on = true) => (mockGithubDenied = on), stats };

async function compile(req: CompileRequest): Promise<CompileResult> {
  stats.compiles++;
  stats.maxRunning = Math.max(stats.maxRunning, ++stats.running);
  try {
    return await compileNow(req);
  } finally {
    stats.running--;
  }
}

async function compileNow(req: CompileRequest): Promise<CompileResult> {
  cancelFlag = false;
  const start = performance.now();
  const downloads: [string, string | null, number][] = demoFirstRun
    ? [["Connecting to the package server", "relay.fullyjustified.net", 600], ["Downloading the package index", null, 900],
       ...["SHA256SUM", "xelatex.fmt", "article.cls", "amsmath.sty", "hyperref.sty", "biblatex.sty"].map((f, i): [string, string, number] => [`Downloading packages (${i + 1})`, f, 700])]
    : [];
  demoFirstRun = false;
  const stages: [string, string | null, number][] = demoTypst ? [["Typesetting", "Typst 0.15.1", 60]] : downloads.length ? [...downloads, ["Typesetting (pass 1)", null, 500], ["Writing PDF", null, 200]] : req.engine === "tectonic"
    ? [["Starting engine", "Tectonic", 80], ["Typesetting (pass 1)", null, 500], ["Processing bibliography", null, 250], ["Typesetting (pass 2)", "because of changed references", 400], ["Writing PDF", null, 200]]
    : [["Starting engine", "latexmk (pdfLaTeX)", 80], ["Typesetting (pass 1)", "pdflatex", 500], ["Processing bibliography", "bibtex", 250], ["Typesetting (pass 2)", "pdflatex", 400]];
  // Like core/downloads.rs: files and bytes so far, sent with every later step.
  const sizes: Record<string, number> = { "SHA256SUM": 9_000, "xelatex.fmt": 4_600_000, "article.cls": 21_000, "amsmath.sty": 88_000, "hyperref.sty": 230_000, "biblatex.sty": 410_000 };
  let dl = null as { files: number; bytes: number | null } | null;
  for (const [stage, detail, ms] of stages) {
    if (stage.startsWith("Downloading packages") && detail) dl = { files: (dl?.files ?? 0) + 1, bytes: dl?.bytes ?? null };
    emit("compile://progress", { stage, detail, elapsedMs: Math.round(performance.now() - start), downloads: dl });
    if (dl && detail && sizes[detail]) {
      // Bytes trickle in while the file downloads.
      for (let i = 1; i <= 2; i++) {
        await delay(ms / 3);
        dl = { ...dl, bytes: (dl.bytes ?? 0) + sizes[detail] / 2 };
        emit("compile://progress", { stage, detail, elapsedMs: Math.round(performance.now() - start), downloads: dl });
      }
    }
    await delay(dl && detail && sizes[detail] ? ms / 3 : ms);
    if (cancelFlag) {
      return { ok: false, canceled: true, pdfPath: null, diagnostics: [], durationMs: Math.round(performance.now() - start), log: "", engineLabel: "Tectonic", details: emptyDetails };
    }
  }
  const diagnostics: Diagnostic[] = [];
  for (const [path, text] of files) {
    if (!path.endsWith(".tex")) continue;
    text.split("\n").forEach((line, i) => {
      const m = line.match(/\\(foo|sectoin|textbff)\b/);
      if (m) diagnostics.push({ severity: "error", source: "LaTeX", file: path, line: i + 1, message: `Undefined control sequence — near “\\${m[1]}”`, hint: "This command isn't defined. Check its spelling, or load the package that provides it with \\usepackage{…} in the preamble." });
      const pkg = line.match(/\\usepackage\{(nonexistentpkg)\}/);
      if (pkg) diagnostics.push({ severity: "error", source: "LaTeX", file: path, line: i + 1, message: `LaTeX Error: File \`${pkg[1]}.sty' not found`, hint: `LaTeX can't find “${pkg[1]}.sty”.` });
      // Like core/causes.rs: minted without shell escape (only latexmk gets it, when allowed).
      if (/\\usepackage\{minted\}/.test(line) && !(req.engine === "latexmk" && req.shellEscape)) {
        const column = line.indexOf("minted") + 1;
        const tectonic = req.engine === "tectonic";
        diagnostics.push({
          severity: "error", source: "minted", file: path, line: i + 1, column, endLine: i + 1, endColumn: column + 6,
          message: "minted needs shell escape, which is off for this project",
          hint: "minted colours code with Pygments, a Python program it runs while compiling (“shell escape”). KernTeX compiles without shell escape, because with it a document can run any program on your computer and read or change your files. The package listings colours code within TeX and needs nothing of that.",
          fixes: [{ kind: "allowShellEscape", label: tectonic ? "Allow shell escape (compile with latexmk)" : "Allow shell escape for this project" }],
        });
      }
      // Like core/causes.rs: a driver option for pdfTeX while compiling with Tectonic (XeTeX).
      const drv = line.match(/\\usepackage\[pdftex\]\{(\w+)\}/);
      if (drv) {
        const column = line.indexOf("pdftex") + 1;
        diagnostics.push({
          severity: "error", source: "LaTeX", file: path, line: i + 1, column, endLine: i + 1, endColumn: column + 6,
          message: "Undefined control sequence \\pdfobj (inside the package tikz: pgfsys-pdftex.def, line 385)",
          hint: `This project is compiled with XeTeX (Tectonic), but the option “pdftex” here makes ${drv[1]} use the driver for pdfTeX, and \\pdfobj exists only in pdfTeX, so TeX stops. Remove the option: packages pick the right driver for the engine by themselves.`,
          fixes: [
            { kind: "edit", label: "Remove the option “pdftex”", edits: [{ file: path, line: i + 1, column: column - 1, endLine: i + 1, endColumn: column + 7, old: "[pdftex]", new: "" }] },
            { kind: "useEngine", label: "Compile with latexmk (pdfLaTeX)", engine: "latexmk", flavor: "pdflatex" },
          ],
        });
      }
    });
  }
  // `?demo=problems` adds made-up entries for working on the problems panel.
  if (demoProblems) {
    diagnostics.push({ severity: "warning", source: "LaTeX", file: "main.tex", line: 137, message: "Overfull \\hbox (27.6pt too wide) in paragraph at lines 135--139", hint: "A line sticks out into the margin. Rephrase it, allow hyphenation (e.g. long URLs with \\url{…}), or load \\usepackage{microtype}." });
    diagnostics.push({ severity: "info", source: "hyperref", file: "main.tex", line: 31, message: "Token not allowed in a PDF string (Unicode): removing `\\textsf'", hint: null });
  }
  const ok = !diagnostics.some((d) => d.severity === "error");
  // The simulated time, not the measured one, so screenshots don't vary between runs.
  const durationMs = stages.reduce((sum, [, , ms]) => sum + ms, 0);
  if (demoTypst) {
    const details: BuildDetails = { ...emptyDetails, program: "Typst 0.15.1", passes: 1, outDir: `${ROOT}/.kerntex/out` };
    return { ok, canceled: false, pdfPath: `${ROOT}/.kerntex/out/main.pdf`, diagnostics, durationMs, log: "", engineLabel: "Typst 0.15.1", details };
  }
  return { ok, canceled: false, pdfPath: `${ROOT}/.kerntex/out/main.pdf`, diagnostics, durationMs, log: "This is a mock log.\n(./main.tex\nLaTeX Warning: ...\n)", engineLabel: req.engine === "tectonic" ? "Tectonic" : "latexmk (pdfLaTeX)", details: sampleDetails as BuildDetails };
}

let mockZoteroAccount: { username: string; userId: number } | null = null;

/** The Zotero library the mock pretends to have (zotero_search / zotero_export). */
const MOCK_ZOTERO = [
  { key: "knuth1984", title: "The TeXbook", authors: ["Knuth"], year: "1984", kind: "book", library: "My Library" },
  { key: "lamport1994", title: "LaTeX: A Document Preparation System", authors: ["Lamport"], year: "1994", kind: "book", library: "My Library" },
  { key: "mittelbach2004", title: "The LaTeX Companion", authors: ["Mittelbach", "Goossens"], year: "2004", kind: "book", library: "My Library" },
  { key: "tantau2023", title: "The TikZ and PGF Packages", authors: ["Tantau"], year: "2023", kind: "book", library: "Lab group" },
];

export async function invoke<T>(cmd: string, args: Record<string, any> = {}): Promise<T> {
  await delay(15);
  const r = await handle(cmd, args);
  return r as T;
}

async function handle(cmd: string, a: Record<string, any>): Promise<unknown> {
  switch (cmd) {
    case "detect_engines":
      return { tectonic: "/opt/kerntex/tectonic", latexmk: "/usr/bin/latexmk", tectonicCacheReady: !demoFirstRun, tectonicVersion: "Tectonic 0.17.0", latexmkVersion: "Latexmk, John Collins, 31 Jan. 2024. Version 4.83", tectonicCacheDir: "/home/demo/.cache/Tectonic", typstVersion: "0.15.1" };
    case "project_exists":
      return true;
    case "welcome_project":
    case "typst_welcome_project":
    case "new_project":
    case "import_zip":
      if (cmd === "new_project") files.set("main.tex", articleTex);
      return ROOT;
    case "open_project": {
      const info: ProjectInfo = { root: ROOT, name: PROJECT_NAME, tree: tree(), mainFile: (settings.mainFile as string) ?? MAIN, settings: settings as any, hints: { flavor: null, hasLatexmkrc: files.has("latexmkrc") || files.has(".latexmkrc") } };
      return info;
    }
    case "read_tree":
      return tree();
    case "read_file":
      if (!files.has(a.path)) throw err(`Couldn't open “${a.path}”`);
      if (a.path.endsWith(".png")) throw err(`“${a.path}” isn't a text file`, "KernTeX can only edit UTF-8 text.");
      return files.get(a.path);
    case "write_file":
      if (a.expected != null) {
        if (!files.has(a.path)) throw { ...err(`“${a.path}” was deleted outside KernTeX`), code: "deletedOnDisk" };
        if (contentTag(files.get(a.path)!) !== a.expected) throw { ...err(`“${a.path}” was changed outside KernTeX`), code: "changedOnDisk" };
      }
      if (readOnly.has(a.path)) throw err(`“${a.path}” is read-only`, "Remove the write protection, or save under another name.");
      files.set(a.path, a.content);
      return null;
    case "spell_check": {
      // Mock: a handful of known typos instead of a real dictionary.
      const text = a.text as string;
      const misspelled: [number, number][] = [];
      const body = Math.max(0, text.indexOf("\\begin{document}"));
      for (const m of text.matchAll(/\\[a-zA-Z]+\*?(?:\{[^}]*\})?|%.*|[A-Za-zÄÖÜäöüß']+/g)) {
        const at = m.index ?? 0;
        if (at < body || m[0].startsWith("\\") || m[0].startsWith("%")) continue;
        if (m[0] in MOCK_TYPOS && !mockDictionary.has(m[0])) misspelled.push([at, at + m[0].length]);
      }
      return { language: "en-US", misspelled };
    }
    case "spell_suggest":
      return MOCK_TYPOS[a.word as string] ?? [];
    case "spell_add_word":
      mockDictionary.add(a.word as string);
      return;
    case "watch_project":
    case "unwatch_project":
      return null;
    case "create_file":
      if (files.has(a.path)) throw err(`Couldn't create “${a.path}”`, "Something with this name already exists. Choose a different name.");
      files.set(a.path, "");
      return null;
    case "create_dir":
      dirs.add(a.path);
      return null;
    case "rename_path": {
      for (const [k, v] of [...files]) {
        if (k === a.from || k.startsWith(a.from + "/")) {
          files.delete(k);
          files.set(a.to + k.slice(a.from.length), v);
        }
      }
      if (dirs.delete(a.from)) dirs.add(a.to);
      return null;
    }
    case "trash_path":
      for (const k of [...files.keys()]) if (k === a.path || k.startsWith(a.path + "/")) files.delete(k);
      dirs.delete(a.path);
      return null;
    case "import_files": {
      const added: string[] = [];
      for (const src of a.sources as string[]) {
        const name = src.split(/[\\/]/).pop()!;
        let rel = a.dir ? `${a.dir}/${name}` : name;
        const dot = name.lastIndexOf(".");
        for (let n = 2; files.has(rel); n++) rel = (a.dir ? `${a.dir}/` : "") + (dot > 0 ? `${name.slice(0, dot)}-${n}${name.slice(dot)}` : `${name}-${n}`);
        files.set(rel, "<binary>");
        added.push(rel);
      }
      return added;
    }
    case "read_binary":
      if (!files.has(a.path)) throw err(`Couldn't open “${a.path}”`);
      return (await fetch(a.path.endsWith(".pdf") ? samplePdfUrl : exampleImageUrl)).arrayBuffer();
    case "zotero_pick":
      // Stands in for the time spent in Zotero's picker.
      await delay(1500);
      return [
        { citationKey: "knuth1984", locator: "12", label: "page", prefix: null, suffix: null, suppressAuthor: false },
        { citationKey: "lamport1994", locator: null, label: null, prefix: null, suffix: null, suppressAuthor: false },
      ];
    case "zotero_web_account":
      return mockZoteroAccount;
    case "zotero_web_connect":
      await delay(600);
      if (!/^[A-Za-z0-9]+$/.test(String(a.apiKey).trim())) throw { source: "zotero", title: "That isn't a Zotero API key", detail: null, hint: "Copy the key zotero.org shows after “Save Key” — 24 letters and digits." };
      if (String(a.apiKey).trim() === "wrong") throw { source: "zotero", title: "zotero.org didn't accept the API key", detail: null, hint: "The key may have been deleted or lacks library access. Connect again in Settings → Zotero." };
      return (mockZoteroAccount = { username: "ada", userId: 4242 });
    case "zotero_web_disconnect":
      mockZoteroAccount = null;
      return null;
    case "zotero_search": {
      await delay(120);
      const q = String(a.query).toLowerCase();
      return MOCK_ZOTERO.filter((f) => `${f.key} ${f.title} ${f.authors.join(" ")} ${f.year}`.toLowerCase().includes(q));
    }
    case "zotero_resolve":
      return MOCK_ZOTERO.filter((f) => (a.keys as string[]).includes(f.key));
    case "zotero_export":
      return (a.wanted as { key: string }[])
        .map(({ key }) => MOCK_ZOTERO.find((f) => f.key === key))
        .filter((f) => f != null)
        .map((f) => `@${f.kind === "book" ? "book" : "article"}{${f.key},\n  title = {${f.title}},\n  author = {${f.authors.join(" and ")}},\n  ${a.biblatex ? "date" : "year"} = {${f.year}},\n}`)
        .join("\n\n");
    case "search_project": {
      // Rough stand-in for core/search.rs (JavaScript regex syntax, no .gitignore).
      const q = a.query as SearchQuery;
      const re = mockSearchRegex(q);
      const buffers = a.buffers as Record<string, string>;
      const out = [];
      let matchCount = 0;
      let searched = 0;
      for (const path of [...files.keys()].sort()) {
        const raw = buffers[path] ?? files.get(path)!;
        if (raw === "<binary>" || /\.(aux|log)$/.test(path)) continue;
        searched++;
        const text = raw.replace(/\r\n?/g, "\n");
        const matches = mockMatches(text, re);
        if (matches.length) {
          matchCount += matches.length;
          out.push({ path, matches, tag: path in buffers ? null : contentTag(raw), buffer: path in buffers });
        }
      }
      await delay(60);
      return { files: out, matchCount, filesSearched: searched, truncated: false, skippedLarge: [] };
    }
    case "replace_in_text": {
      const re = mockSearchRegex(a.query as SearchQuery);
      return mockReplace(a.text as string, re, a.replacement as string, a.query.regex, a.only as MatchAt[] | null);
    }
    case "replace_in_files": {
      const re = mockSearchRegex(a.query as SearchQuery);
      const replaced = [];
      const failed = [];
      for (const t of a.targets as { path: string; expected: string | null; only: MatchAt[] | null }[]) {
        const raw = files.get(t.path);
        if (raw == null || (t.expected != null && contentTag(raw) !== t.expected)) {
          failed.push({ path: t.path, reason: "Changed on disk since the search; search again" });
          continue;
        }
        const crlf = raw.includes("\r\n");
        let r: { text: string; count: number };
        try {
          r = mockReplace(raw.replace(/\r\n?/g, "\n"), re, a.replacement as string, a.query.regex, t.only);
        } catch (e) {
          failed.push({ path: t.path, reason: (e as { title: string }).title });
          continue;
        }
        if (r.count === 0) continue;
        const next = crlf ? r.text.replace(/\n/g, "\r\n") : r.text;
        files.set(t.path, next);
        replaced.push({ path: t.path, original: raw, tag: contentTag(next), count: r.count });
      }
      return { replaced, failed };
    }
    case "scan_refs": {
      const labels: { name: string; file: string; line: number }[] = [];
      const citations: CiteRef[] = [];
      for (const [f, t] of files) {
        if (f.endsWith(".tex")) t.split("\n").forEach((l, i) => { for (const m of l.matchAll(/\\label\{([^}]+)\}/g)) labels.push({ name: m[1], file: f, line: i + 1 }); });
        // Rough stand-in for the Rust parser (core/refs.rs).
        if (f.endsWith(".bib")) for (const m of t.matchAll(/@(\w+)\{([^,]+),([\s\S]*?)(?=\n@|$)/g)) {
          const field = (name: string) => m[3].match(new RegExp(`\\b${name}\\s*=\\s*\\{(.+?)\\},?\\s*\\n`))?.[1].replace(/[{}]/g, "") ?? null;
          const authors = field("author")?.split(" and ").map((n) => (n.includes(",") ? n.split(",")[0] : n.split(" ").pop()!)) ?? [];
          citations.push({ kind: m[1].toLowerCase(), key: m[2].trim(), title: field("title"), authors, year: field("year"), file: f });
        }
      }
      const cited = new Set<string>();
      for (const [f, t] of files) {
        if (f.endsWith(".tex")) for (const m of t.replace(/(^|[^\\])%.*$/gm, "$1").matchAll(/\\[a-zA-Z]*cite[a-zA-Z]*\*?(?:\[[^\]\n]*\])*\{([^}\n]*)\}/g)) m[1].split(",").forEach((k) => k.trim() && cited.add(k.trim()));
        if (f.endsWith(".typ")) for (const m of t.matchAll(/(?<![\w])@([\p{L}\p{N}_][\p{L}\p{N}_\-:.]*[\p{L}\p{N}_])/gu)) if (!labels.some((l) => l.name === m[1])) cited.add(m[1]);
      }
      return { labels, citations, cited: [...cited] };
    }
    case "save_project_settings":
      settings = a.settings;
      return null;
    case "tex_root":
      return a.path.startsWith("chapters/") ? "main.tex" : null;
    case "export_zip":
      return files.size;
    case "export_pdf":
      return null;
    case "read_pdf":
      return (await fetch(samplePdfUrl)).arrayBuffer();
    case "compile":
      return compile(a.request);
    case "cancel_compile":
      cancelFlag = true;
      return true;
    // SyncTeX stand-in: spreads the main file evenly over the sample PDF (A4).
    case "synctex_forward": {
      const lines = (files.get(a.file) ?? "").split("\n").length;
      if (a.file !== MAIN || a.line > lines) return null;
      const t = (a.line - 1) / lines;
      const page = Math.floor(t * MOCK_PAGES) + 1;
      const y = 72 + (t * MOCK_PAGES - (page - 1)) * 690;
      return { page, line: a.line, boxes: [{ x: 72, y, width: 451, height: 12 }] };
    }
    case "synctex_backward": {
      const lines = (files.get(MAIN) ?? "").split("\n").length;
      const t = (a.page - 1 + Math.max(0, Math.min(1, (a.y - 72) / 690))) / MOCK_PAGES;
      return { file: MAIN, line: Math.max(1, Math.min(lines, Math.round(t * lines) + 1)) };
    }
    // MCP: `?demo=agent` pretends Claude Code is connected (for UI work and screenshots).
    case "set_menu": // no native menu bar in the browser
    case "mcp_configure":
    case "mcp_respond":
    case "mcp_install_link":
      return null;
    case "mcp_clients":
      return mockAgent ? [{ id: 1, name: "Claude Code" }] : [];
    case "mcp_disconnect":
      mockAgent = false;
      emit("mcp://clients", []);
      return null;
    case "mcp_setup":
      return { command: "/opt/kerntex/kerntex-mcp", problem: null, endpoint: "/run/user/1000/kerntex-mcp.sock", claudeCode: "/home/demo/.local/bin/claude" };
    case "mcp_add_to_claude_code":
      return "Added stdio MCP server kerntex";
    // Mobile (Android) commands; `?mobile` in the URL shows the Android UI.
    case "platform_info":
      return { mobile: false, projectsDir: new URLSearchParams(location.search).has("mobile") ? "/data/user/0/io.github.nicolasasauer.kerntex/projects" : "/home/demo/Documents", managesGitLogins: false, githubSignIn: false };
    case "list_projects": {
      const now = Math.floor(Date.now() / 1000);
      return mockProjects.map((p, i) => ({ ...p, modified: now - i * 86400 - 3600 }));
    }
    case "delete_project":
      mockProjects = mockProjects.filter((p) => p.root !== a.root);
      return null;
    case "git_clone": {
      // URLs with “broken” fail the way Git does when it gives no reason.
      if (/broken/.test(String(a.url))) {
        await delay(300);
        throw {
          source: "git",
          title: "Git couldn't clone",
          hint: "See Git's message above. If it doesn't help, the same command in a terminal may tell you more.",
          detail: "Cloning into 'broken'...\nremote: Enumerating objects: 13, done.\nReceiving objects: 100% (13/13), done.\n(git was ended by signal 13)\n\nGit trace:\nstart git clone --progress -- https://github.com/you/broken broken\nchild_start[0] git remote-https origin https://github.com/you/broken\nchild_exit[0] pid:4711 code:0\nsignal elapsed:1.203 code:13",
        };
      }
      // URLs with “missing” name a repository that doesn't exist.
      if (/missing/.test(String(a.url))) {
        await delay(300);
        throw {
          source: "git",
          title: "The repository wasn't found",
          hint: "Check the address (copy it from the repository's page, e.g. https://github.com/owner/repo). If the repository is private, your account needs access to it.",
          detail: `Cloning into '${String(a.url).replace(/\/+$/, "").split("/").pop()!.replace(/\.git$/, "")}'...\nremote: Repository not found.\nfatal: repository '${a.url}/' not found`,
        };
      }
      // URLs with “private” need a sign-in for their server.
      const cloneHost = String(a.url).replace(/^https?:\/\//, "").split("/")[0].toLowerCase();
      if (/private/.test(String(a.url)) && !mockLogins.some((l) => l.host === cloneHost)) {
        await delay(300);
        throw { source: "git", title: `Sign-in to ${cloneHost} failed`, hint: "Check the address first: GitHub and GitLab ask for a sign-in when a repository doesn't exist, too. If it is private, sign in with your username and an access token as the password (GitHub, GitLab and Overleaf don't accept your account password here).", detail: "Cloning into 'private-thesis'...\nfatal: could not read Username for 'https://github.com': terminal prompts disabled", code: "gitSignIn" };
      }
      const name = String(a.url).replace(/\/+$/, "").split("/").pop()!.replace(/\.git$/, "");
      for (const line of ["Cloning into '" + name + "'...", "Receiving objects:  45% (9/20)", "Receiving objects: 100% (20/20), done."]) {
        emit("git://progress", { op: "clone", line });
        await delay(300);
      }
      const parent = a.destParent ?? "/data/projects";
      mockProjects.unshift({ root: `${parent}/${name}`, name, kind: "latex", git: true });
      return `${parent}/${name}`;
    }
    case "git_logins":
      return mockLogins;
    case "git_save_login": {
      const host = String(a.host).replace(/^https?:\/\//, "").split("/")[0].toLowerCase();
      mockLogins = [...mockLogins.filter((l) => l.host !== host), { host, username: a.username }];
      return { host, username: a.username };
    }
    case "git_remove_login":
      mockLogins = mockLogins.filter((l) => l.host !== a.host);
      return null;
    // Confirmed a few seconds after the page was opened; `__mock.denyGithub()` declines instead.
    case "github_sign_in_start":
      await delay(400);
      mockGithub = { polls: 0 };
      return { userCode: "WDJB-MJHT", verificationUri: "https://github.com/login/device?user_code=WDJB-MJHT" };
    case "github_sign_in_pending":
      return mockGithub ? { userCode: "WDJB-MJHT", verificationUri: "https://github.com/login/device?user_code=WDJB-MJHT" } : null;
    case "github_sign_in_poll": {
      if (!mockGithub) throw { source: "git", title: "Sign-in canceled", detail: null, hint: null };
      if (++mockGithub.polls < 3) return { login: null, offline: false };
      mockGithub = null;
      if (mockGithubDenied) throw { source: "git", title: "The sign-in was canceled on GitHub", detail: null, hint: "Nothing was changed. Start again if that wasn't intended." };
      mockLogins = [...mockLogins.filter((l) => l.host !== "github.com"), { host: "github.com", username: "octocat" }];
      return { login: { host: "github.com", username: "octocat" }, offline: false };
    }
    case "github_sign_in_cancel":
      mockGithub = null;
      return null;
    case "upload_file":
      return ["figure.png"];
    case "upload_zip":
      return ROOT;
    case "export_for_share":
      return `/data/cache/share/${a.kind === "pdf" ? "main.pdf" : "project.zip"}`;
    default:
      if (cmd.startsWith("git_")) return gitMock(cmd, a);
  }
  throw { source: "app", title: `Unknown command ${cmd}`, detail: null, hint: null };
}

let mockProjects: { root: string; name: string; kind: string; git: boolean }[] = [
  { root: ROOT, name: "Welcome to KernTeX", kind: "latex", git: true },
  { root: "/data/projects/Bachelor thesis", name: "Bachelor thesis", kind: "latex", git: true },
  { root: "/data/projects/Typst notes", name: "Typst notes", kind: "typst", git: false },
  { root: "/data/projects/Seminar slides", name: "Seminar slides", kind: "latex", git: false },
];
let mockLogins: { host: string; username: string }[] =
  typeof location !== "undefined" && new URLSearchParams(location.search).has("nologin") ? [] : [{ host: "github.com", username: "demo" }];
/** The “Sign in with GitHub” attempt that waits for its confirmation. */
let mockGithub: { polls: number } | null = null;
let mockGithubDenied = false;

let mockAgent = typeof location !== "undefined" && new URLSearchParams(location.search).get("demo") === "agent";
if (mockAgent) {
  setTimeout(() => {
    const steps = [
      { tool: "list_files", detail: "" },
      { tool: "read_file", detail: "main.tex" },
      { tool: "edit_file", detail: "main.tex (2 changes)" },
      { tool: "compile", detail: "0 errors, 1 warning" },
    ];
    steps.forEach((a, i) => setTimeout(() => emit("mcp://activity", { client: "Claude Code", ok: true, error: null, ...a }), i * 150));
  }, 1500);
}

export async function listen(event: string, cb: (p: unknown) => void) {
  const list = listeners.get(event) ?? [];
  list.push(cb);
  listeners.set(event, list);
  return () => listeners.set(event, (listeners.get(event) ?? []).filter((x) => x !== cb));
}

// --- Git (pretend repository; ?nogit starts without one, ?noremote without a remote) ---

const gitParams = new URLSearchParams(location.search);
const gitRepo = {
  repo: !gitParams.has("nogit"),
  remoteUrl: (gitParams.has("noremote") ? null : "https://github.com/demo/welcome-to-kerntex.git") as string | null,
  /** The branch is on the remote (has an upstream). */
  pushed: !gitParams.has("noremote"),
  ahead: 0,
  identity: true,
};
const committed = new Map(files);
// The last commit had an older heading and sentence: a small, typical diff.
if (!demoTypst) committed.set("main.tex", mockMainTex.replace("\\section{Structure}", "\\section{Document structure}").replace("The table of contents above is generated automatically.", "The table of contents is generated."));
committed.delete("chapters/appendix.tex");
// `?gitimages`: the figure was replaced since the last commit, and a new PDF figure is untracked.
if (gitParams.has("gitimages")) {
  committed.set("images/example.png", "<binary old>");
  files.set("images/plot.pdf", "<binary>");
}
let lastCommit = { hash: "3f2c1ab", subject: "Add bibliography", time: Math.floor(Date.now() / 1000) - 7200 };
let gitCancel = false;

// The remote has commits the local branch doesn't: `?remote=2` (a clean pull),
// `?remote=conflict` (the pull stops on conflicts in main.tex), `?remote=nosignin`
// (one new commit, but the background check has no sign-in).
let remoteMode = gitParams.get("remote");
let remoteCommits = remoteMode === "conflict" || remoteMode === "nosignin" ? 1 : Number(remoteMode) || 0;
/** `behind` as far as the last fetch knows. */
let fetched = 0;
let merging = false;
const conflicted = new Set<string>();
let beforeMerge: string | null = null;

/** main.tex as a pull with conflicts leaves it: two spots changed on both sides. */
function withConflicts(text: string) {
  const swap = (t: string, line: string, theirs: string) => t.replace(line, `<<<<<<< HEAD\n${line}\n=======\n${theirs}\n>>>>>>> origin/main`);
  const t = swap(text, "\\title{Welcome to \\textsf{KernTeX}}", "\\title{Welcome to \\textsf{KernTeX} -- the tour}\n\\date{December 2026}");
  return swap(t, "\\author{A short tour of \\LaTeX}", "\\author{A short tour of \\LaTeX{} and Typst}");
}

// Sign-in prompt (GIT_ASKPASS, core/askpass.rs): `?demo=signin` or
// `__mock.requireSignIn()` makes the next pull/push ask for a username and
// token. The password "wrong" is rejected; "Remember" skips later prompts.
let mockSignIn = typeof location !== "undefined" && new URLSearchParams(location.search).get("demo") === "signin";
const askpassWaiters = new Map<number, (a: { value: string; remember: boolean } | null) => void>();
let askpassNext = 0;
const TOKEN_HELP: Record<string, { url: string; label: string; hint: string; username: string | null }> = {
  "github.com": { url: "https://github.com/settings/tokens", label: "Create a token on GitHub", hint: "GitHub doesn't accept your account password here: use your GitHub username and a personal access token (with “repo” access) as the password.", username: null },
  "gitlab.com": { url: "https://gitlab.com/-/user_settings/personal_access_tokens", label: "Create a token on GitLab", hint: "Use your GitLab username and a personal access token (with “write_repository” access) as the password.", username: null },
  "git.overleaf.com": { url: "https://www.overleaf.com/user/settings", label: "Create a Git token on Overleaf", hint: "Overleaf expects the username “git” and a Git authentication token from your Overleaf account settings as the password.", username: "git" },
};

function mockAsk(kind: "username" | "password", host: string, username: string | null) {
  const id = ++askpassNext;
  const url = `https://${host}`;
  const shown = username ? `https://${username}@${host}` : url;
  emit("git://askpass", {
    id, kind, text: `${kind === "username" ? "Username" : "Password"} for '${shown}':`, host, url, username, help: TOKEN_HELP[host] ?? null,
    remember: kind === "password" ? { label: "Git Credential Manager", configured: true, plainText: false } : null,
  });
  return new Promise<{ value: string; remember: boolean } | null>((r) => askpassWaiters.set(id, r));
}

/** Simulated sign-in before a pull/push; throws like the backend does. */
async function mockSignInFlow(op: "push" | "pull") {
  if (!mockSignIn) return;
  const host = (gitRepo.remoteUrl ?? "").match(/^[a-z]+:\/\/(?:[^@/]+@)?([^/]+)/i)?.[1]?.toLowerCase() ?? "github.com";
  const Op = op === "push" ? "Push" : "Pull";
  const user = await mockAsk("username", host, null);
  const pass = user && (await mockAsk("password", host, user.value));
  if (!user || !pass) {
    throw { source: "git", title: `${Op} stopped – sign-in to ${host} was canceled`, detail: null, hint: "Nothing was changed. Try again when you have your username and password or access token at hand.", code: "gitSignIn" };
  }
  await delay(400);
  if (pass.value === "wrong") {
    throw { source: "git", title: `${Op} was rejected – sign-in failed for ${host}`, detail: `remote: Invalid username or token.\nfatal: Authentication failed for '${gitRepo.remoteUrl}'`, hint: "Check your username and use an access token as the password (GitHub, GitLab and Overleaf don't accept your account password here), then sign in again.", code: "gitSignIn" };
  }
  if (pass.remember) mockSignIn = false;
}

function gitChanges() {
  const changes: { path: string; oldPath: string | null; kind: string }[] = [];
  const skip = (p: string) => /\.(aux|log)$/.test(p);
  for (const [p, t] of files) {
    if (skip(p)) continue;
    if (!committed.has(p)) changes.push({ path: p, oldPath: null, kind: "untracked" });
    else if (committed.get(p) !== t) changes.push({ path: p, oldPath: null, kind: "modified" });
  }
  for (const p of committed.keys()) if (!files.has(p) && !skip(p)) changes.push({ path: p, oldPath: null, kind: "deleted" });
  return changes.sort((x, y) => x.path.localeCompare(y.path));
}

function mockDiff(path: string) {
  if ([committed.get(path), files.get(path)].some((t) => t?.startsWith("<binary"))) return `diff --git a/${path} b/${path}\nBinary files a/${path} and b/${path} differ\n`;
  const a = (committed.get(path) ?? "").split("\n");
  const b = (files.get(path) ?? "").split("\n");
  if (!committed.has(path)) return `@@ -0,0 +1,${b.length} @@\n` + b.map((l) => "+" + l).join("\n");
  let s = 0;
  while (s < a.length && s < b.length && a[s] === b[s]) s++;
  let e = 0;
  while (e < a.length - s && e < b.length - s && a[a.length - 1 - e] === b[b.length - 1 - e]) e++;
  const from = Math.max(0, s - 3);
  const ctx = (l: string) => " " + l;
  const body = [...a.slice(from, s).map(ctx), ...a.slice(s, a.length - e).map((l) => "-" + l), ...b.slice(s, b.length - e).map((l) => "+" + l), ...a.slice(a.length - e, a.length - e + 3).map(ctx)];
  return `@@ -${from + 1} +${from + 1} @@\n` + body.join("\n");
}

// History: a few older commits, then whatever is committed in the mock.
type MockCommitFile = { path: string; oldPath: string | null; kind: string; additions: number | null; deletions: number | null; diff: string };
type MockCommit = { hash: string; short: string; subject: string; body: string; author: string; email: string; time: number; merge: boolean; refs: string[]; files: MockCommitFile[] };
function mockFile(path: string, kind: string, diff: string, oldPath: string | null = null): MockCommitFile {
  const binary = diff.startsWith("Binary");
  const count = (c: string) => (binary ? null : diff.split("\n").filter((l) => l.startsWith(c)).length);
  return { path, oldPath, kind, additions: count("+"), deletions: count("-"), diff };
}
const hoursAgo = (h: number) => Math.floor(Date.now() / 1000) - h * 3600;
const mockHistory: MockCommit[] = [
  { hash: "3f2c1ab9d0e4f5a6b7c8d9e0f1a2b3c4d5e6f7a8", short: "3f2c1ab", subject: "Add bibliography", body: "Cite the KernTeX manual and Lamport's LaTeX book.", author: "Demo User", email: "demo@example.com", time: hoursAgo(2), merge: false, refs: ["main", "origin/main"],
    files: [mockFile("references.bib", "added", "@@ -0,0 +1,6 @@\n+@book{lamport1994,\n+  author = {Leslie Lamport},\n+  title = {LaTeX: A Document Preparation System},\n+  year = {1994},\n+  publisher = {Addison-Wesley},\n+}"),
      mockFile("main.tex", "modified", "@@ -40,6 +40,8 @@ \\section{Document structure}\n The table of contents is generated.\n \n-See the manual for more.\n+See the manual for more \\cite{lamport1994}.\n+\n+\\bibliography{references}\n \\end{document}")] },
  { hash: "9be04d27c1f3a5b6c7d8e9f0a1b2c3d4e5f6a7b8", short: "9be04d2", subject: "Add example figure", body: "", author: "Demo User", email: "demo@example.com", time: hoursAgo(26), merge: false, refs: ["tag: draft-1"],
    files: [mockFile("images/example.png", "added", "Binary files /dev/null and b/images/example.png differ"), mockFile("main.tex", "modified", "@@ -28,4 +28,9 @@ \\section{Introduction}\n Figures float to a good place on the page.\n+\\begin{figure}[ht]\n+  \\centering\n+  \\includegraphics[width=0.6\\linewidth]{images/example.png}\n+  \\caption{An example figure.}\n+\\end{figure}")] },
  { hash: "c41a7e05b2d3e4f5a6b7c8d9e0f1a2b3c4d5e6f7", short: "c41a7e0", subject: "Rename intro.tex to main.tex", body: "", author: "Alex Example", email: "alex@example.com", time: hoursAgo(75), merge: false, refs: [],
    files: [mockFile("main.tex", "renamed", "@@ -1,3 +1,3 @@\n-% intro.tex\n+% main.tex\n \\documentclass{article}\n \\usepackage{graphicx}", "intro.tex")] },
  { hash: "58d2f6b1a3c4d5e6f7a8b9c0d1e2f3a4b5c6d7e8", short: "58d2f6b", subject: "Fix typos in the introduction", body: "", author: "Alex Example", email: "alex@example.com", time: hoursAgo(170), merge: false, refs: [],
    files: [mockFile("intro.tex", "modified", "@@ -12,3 +12,3 @@ \\section{Introduction}\n-KernTeX compiles your documnet as you type.\n+KernTeX compiles your document as you type.\n The PDF updates on the right.")] },
  { hash: "0a9e3c4d5e6f7a8b9c0d1e2f3a4b5c6d7e8f9a0b", short: "0a9e3c4", subject: "Initial commit", body: "", author: "Demo User", email: "demo@example.com", time: hoursAgo(340), merge: false, refs: [],
    files: [mockFile("intro.tex", "added", "@@ -0,0 +1,4 @@\n+% intro.tex\n+\\documentclass{article}\n+\\begin{document}\n+\\end{document}"), mockFile(".gitignore", "added", "@@ -0,0 +1 @@\n+.kerntex/out/")] },
];

async function gitMock(cmd: string, a: Record<string, any>): Promise<unknown> {
  switch (cmd) {
    case "git_status":
      return {
        gitVersion: "git version 2.47.0", repo: gitRepo.repo, branch: gitRepo.repo ? "main" : null,
        upstream: gitRepo.repo && gitRepo.remoteUrl && gitRepo.pushed ? "origin/main" : null, ahead: gitRepo.ahead, behind: fetched,
        remote: gitRepo.remoteUrl ? "origin" : null, remoteUrl: gitRepo.remoteUrl, hasCommits: true,
        lastCommit: gitRepo.repo ? lastCommit : null, merging,
        identity: gitRepo.identity ? { name: "Demo User", email: "demo@example.com" } : null,
        changes: gitRepo.repo
          ? gitChanges().map((c) => (conflicted.has(c.path) && (files.get(c.path) ?? "").includes("<<<<<<<") ? { ...c, kind: "conflicted" } : c))
          : [],
      };
    case "git_fetch": {
      await delay(700);
      if (remoteMode === "nosignin") {
        if (a.quiet) throw { source: "git", title: "Sign-in to github.com failed", detail: "fatal: could not read Username for 'https://github.com': terminal prompts disabled", hint: "Check your username and use an access token as the password, then sign in again.", code: "gitSignIn" };
        mockSignIn = true;
        await mockSignInFlow("pull");
        remoteMode = null;
      }
      fetched = remoteCommits;
      return gitMock("git_status", a);
    }
    case "git_resolve_conflict": {
      const r = a.resolution as { kind: string; content?: string };
      if (r.kind === "delete") files.delete(a.path);
      else if (r.kind === "text") files.set(a.path, r.content ?? "");
      else if (r.kind === "mine" && a.path === "main.tex" && beforeMerge !== null) files.set(a.path, beforeMerge);
      conflicted.delete(a.path);
      return null;
    }
    case "git_diff":
      return mockDiff(a.path);
    case "git_file_bytes": {
      // A commit in the history: its figures are the example image (or the sample PDF).
      if (a.commit) return (await fetch(a.path.endsWith(".pdf") ? samplePdfUrl : exampleImageUrl)).arrayBuffer();
      if (!committed.has(a.path)) throw { source: "git", title: `“${a.path}” isn't in the last commit`, detail: null, hint: null };
      if (committed.get(a.path) !== "<binary old>") return (await fetch(a.path.endsWith(".pdf") ? samplePdfUrl : exampleImageUrl)).arrayBuffer();
      // The committed version of the figure: the same picture, in grey and flipped.
      const img = await createImageBitmap(await (await fetch(exampleImageUrl)).blob());
      const c = new OffscreenCanvas(img.width, img.height);
      const ctx = c.getContext("2d")!;
      ctx.filter = "grayscale(1)";
      ctx.translate(img.width, 0);
      ctx.scale(-1, 1);
      ctx.drawImage(img, 0, 0);
      return (await c.convertToBlob({ type: "image/png" })).arrayBuffer();
    }
    case "git_log": {
      // A file's history follows renames (main.tex was intro.tex).
      const names = (p: string) => (p === "main.tex" ? ["main.tex", "intro.tex"] : [p]);
      const list = gitRepo.repo ? mockHistory.filter((c) => !a.path || c.files.some((f) => names(a.path).includes(f.path))) : [];
      const page = list.slice(a.skip, a.skip + 50).map(({ files: _, ...c }, i) => ({ ...c, unpushed: a.skip + i < gitRepo.ahead }));
      return { commits: page, more: list.length > a.skip + 50 };
    }
    case "git_commit_files":
      return (mockHistory.find((c) => c.hash === a.hash)?.files ?? []).map(({ diff: _, ...f }) => f);
    case "git_commit_diff":
      return mockHistory.find((c) => c.hash === a.hash)?.files.find((f) => f.path === a.path)?.diff ?? "";
    case "git_discard":
      for (const p of [a.oldPath, a.path].filter(Boolean) as string[]) {
        if (committed.has(p)) files.set(p, committed.get(p)!);
        else files.delete(p);
      }
      return null;
    case "git_suggest_message": {
      if (merging) return "Merge changes from origin/main";
      const c = gitChanges();
      const mod = c.filter((x) => x.kind === "modified").map((x) => x.path.split("/").pop());
      const add = c.filter((x) => x.kind === "untracked").map((x) => x.path.split("/").pop());
      const parts = [mod.length ? `Edit “Introduction”${mod.length > 1 ? `, update ${mod.slice(1).join(", ")}` : ""}` : "", add.length ? `add ${add.join(", ")}` : ""].filter(Boolean);
      return parts.join(", ");
    }
    case "git_init":
      gitRepo.repo = true;
      return null;
    case "git_commit": {
      const changed = gitChanges().map((c) => mockFile(c.path, c.kind === "untracked" ? "added" : c.kind, c.kind === "deleted" ? (committed.get(c.path) ?? "").split("\n").map((l) => "-" + l).join("\n") : mockDiff(c.path)));
      for (const [p, t] of files) committed.set(p, t);
      for (const p of [...committed.keys()]) if (!files.has(p)) committed.delete(p);
      const hash = Array.from({ length: 40 }, () => Math.floor(Math.random() * 16).toString(16)).join("");
      const [subject, ...rest] = String(a.message).split("\n");
      lastCommit = { hash: hash.slice(0, 7), subject, time: Math.floor(Date.now() / 1000) };
      for (const c of mockHistory) c.refs = c.refs.filter((r) => r !== "main");
      mockHistory.unshift({ hash, short: hash.slice(0, 7), subject, body: rest.join("\n").trim(), author: "Demo User", email: "demo@example.com", time: lastCommit.time, merge: merging, refs: ["main"], files: changed });
      merging = false;
      conflicted.clear();
      gitRepo.ahead++;
      await delay(300);
      return lastCommit;
    }
    case "git_pull":
    case "git_push": {
      gitCancel = false;
      await mockSignInFlow(cmd === "git_push" ? "push" : "pull");
      const steps = cmd === "git_push" ? ["Enumerating objects: 7, done.", "Counting objects: 100% (7/7), done.", "Writing objects:  40% (2/5)", "Writing objects: 100% (5/5), 1.2 KiB, done."] : ["Fetching origin", "Receiving objects: 100% (3/3), done."];
      for (const line of steps) {
        if (gitCancel) throw { source: "git", title: `${cmd === "git_push" ? "Push" : "Pull"} canceled`, detail: null, hint: "Nothing was lost. Try again whenever you like." };
        for (const cb of listeners.get("git://progress") ?? []) cb({ op: cmd.slice(4), line });
        await delay(500);
      }
      if (cmd === "git_push") {
        gitRepo.ahead = 0;
        gitRepo.pushed = true;
        for (const c of mockHistory) c.refs = c.refs.filter((r) => r !== "origin/main");
        mockHistory[0]?.refs.push("origin/main");
        return null;
      }
      if (remoteCommits === 0) return { updated: false, conflicts: [] };
      remoteCommits = 0;
      fetched = 0;
      if (gitParams.get("remote") === "conflict") {
        beforeMerge = files.get("main.tex") ?? "";
        files.set("main.tex", withConflicts(beforeMerge));
        conflicted.add("main.tex");
        merging = true;
        return { updated: true, conflicts: ["main.tex"] };
      }
      const notes = "# Notes from origin\n\nPulled from the remote.\n";
      files.set("notes.md", notes);
      committed.set("notes.md", notes);
      return { updated: true, conflicts: [] };
    }
    case "git_cancel":
      gitCancel = true;
      for (const r of askpassWaiters.values()) r(null);
      askpassWaiters.clear();
      return true;
    case "git_askpass_respond": {
      const r = askpassWaiters.get(a.id);
      askpassWaiters.delete(a.id);
      r?.(a.answer);
      return !!r;
    }
    case "git_set_remote":
      gitRepo.remoteUrl = a.url;
      return null;
    case "git_set_identity":
      gitRepo.identity = true;
      return null;
    case "git_abort_merge":
      if (beforeMerge !== null) files.set("main.tex", beforeMerge);
      merging = false;
      conflicted.clear();
      remoteCommits = fetched = 1;
      return null;
  }
  throw { source: "app", title: `Unknown command ${cmd}`, detail: null, hint: null };
}
