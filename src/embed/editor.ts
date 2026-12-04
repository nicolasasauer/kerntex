// The editor on its own, for the Flutter shell (mobile/): the same CodeMirror
// set-up as the desktop app (src/lib/latex/editor.ts), in a page that a
// native WebView shows. Everything around it (files, PDF, problems, Git) is
// native; this page only edits text.
//
// The shell calls `window.kerntex.*`; the page answers and reports through
// `KernTeXHost.postMessage(json)`. Built by `npm run build:embed` into
// mobile/assets/editor/ as one classic script (a WebView doesn't load
// modules from file://).

import "../app.css";
import { undo, redo, indentMore } from "@codemirror/commands";
import { acceptCompletion } from "@codemirror/autocomplete";
import { createEditor, type EditorOptions } from "../lib/latex/editor";
import { usepackageInsertPos } from "../lib/latex/packages";
import type { Diagnostic, ProjectRefs, SpellResult } from "../lib/types";

/** What the page tells the shell. */
type Message =
  | { type: "ready" }
  /** The text of `path` changed (the shell asks for it when it saves). */
  | { type: "change"; path: string }
  | { type: "text"; id: number; text: string | null }
  /** Ctrl+S on a hardware keyboard. */
  | { type: "save" }
  | { type: "request"; id: number; op: "spellCheck"; args: { path: string; text: string } }
  | { type: "spellMenu"; word: { text: string; from: number; to: number; language: string } }
  | { type: "showInPdf"; path: string; line: number }
  /** The quick fix wants `\usepackage{pkg}` in the main file, which isn't the open one. */
  | { type: "addPackage"; pkg: string };

declare global {
  interface Window {
    /** The WebView's channel to the shell; missing in a plain browser. */
    KernTeXHost?: { postMessage(message: string): void };
    kerntex: typeof kerntex;
  }
}

function post(message: Message) {
  if (window.KernTeXHost) window.KernTeXHost.postMessage(JSON.stringify(message));
  else console.debug("to shell:", message);
}

let refs: ProjectRefs = { labels: [], citations: [], cited: [] };
let diagnostics: Diagnostic[] = [];
let preamble: string | null = null;
let current = "";

/** Questions to the shell that wait for `kerntex.resolve`. */
const waiting = new Map<number, (value: unknown) => void>();
let nextRequest = 1;

function request<T>(op: "spellCheck", args: { path: string; text: string }): Promise<T | null> {
  if (!window.KernTeXHost) return Promise.resolve(null);
  const id = nextRequest++;
  return new Promise((done) => {
    waiting.set(id, done as (value: unknown) => void);
    post({ type: "request", id, op, args });
  });
}

const editor = createEditor(
  document.getElementById("editor")!,
  {
    onChange: (path) => post({ type: "change", path }),
    getRefs: () => refs,
    // Zotero's library isn't reachable from the phone's editor yet.
    searchZotero: async () => [],
    onZoteroCite: () => {},
    getDiagnostics: (path) => diagnostics.filter((d) => d.file === path),
    getPreamble: () => preamble,
    addPackage: (pkg) => (preamble === null ? kerntex.addPackage(pkg) : post({ type: "addPackage", pkg })),
    spellCheck: (path, text) => request<SpellResult>("spellCheck", { path, text }),
    spellMenu: (_x, _y, word) => post({ type: "spellMenu", word }),
    showInPdf: (path, line) => post({ type: "showInPdf", path, line }),
  },
  { fontSize: 15, wrap: true, completionAccept: "both", onSave: () => post({ type: "save" }) },
);

const kerntex = {
  /** Shows `path`; `text` is used the first time (later the kept state, with its undo history). */
  open(path: string, text: string) {
    current = path;
    editor.open(path, text);
  },
  close: (path: string) => editor.close(path),
  rename(from: string, to: string) {
    if (current === from) current = to;
    editor.rename(from, to);
  },
  /** Answers with a `text` message (null: the file isn't open here). */
  requestText: (id: number, path: string) => post({ type: "text", id, text: editor.text(path) }),
  /** A new version from disk: replaces the text and forgets the undo history. */
  reload(path: string, text: string) {
    editor.close(path);
    if (path === current) editor.open(path, text);
  },
  gotoLine: (line: number, column?: number, endColumn?: number) => editor.gotoLine(line, column, endColumn),
  /** Tells where the cursor's line is in the PDF (`showInPdf`). */
  showInPdf: () => post({ type: "showInPdf", path: current, line: editor.cursorLine() }),
  setDiagnostics(list: Diagnostic[]) {
    diagnostics = list;
    editor.refreshLint();
  },
  setRefs(r: ProjectRefs) {
    refs = r;
  },
  /** The main file's text while another file is open (for package checks), else null. */
  setPreamble(text: string | null) {
    preamble = text;
    editor.refreshLint();
  },
  /** Adds `\usepackage{pkg}` to the open file's preamble. */
  addPackage(pkg: string) {
    const pos = usepackageInsertPos(editor.text(current) ?? "");
    editor.insertAt(current, pos, `${pos > 0 ? "\n" : ""}\\usepackage{${pkg}}`);
  },
  setOptions: (o: Partial<EditorOptions>) => editor.setOptions(o),
  setTheme(theme: "light" | "dark") {
    document.documentElement.dataset.theme = theme;
  },
  /** The keys of the shell's key bar that aren't characters. */
  key(name: "undo" | "redo" | "tab" | "left" | "right") {
    const view = editor.view;
    if (name === "undo") undo(view);
    else if (name === "redo") redo(view);
    else if (name === "tab") acceptCompletion(view) || indentMore(view);
    else {
      const pos = view.state.selection.main.head + (name === "left" ? -1 : 1);
      view.dispatch({ selection: { anchor: Math.max(0, Math.min(view.state.doc.length, pos)) }, scrollIntoView: true });
    }
    view.focus();
  },
  /** Inserts a key-bar key; `|` marks where the cursor goes, and a selection is wrapped: `{selected}`. */
  insert(key: string) {
    const view = editor.view;
    const at = key.indexOf("|");
    const text = key.replace("|", "");
    const { from, to } = view.state.selection.main;
    const selected = view.state.sliceDoc(from, to);
    const insert = at >= 0 && selected ? text.slice(0, at) + selected + text.slice(at) : text;
    const cursor = from + (at >= 0 ? (selected ? insert.length : at) : text.length);
    view.dispatch({ changes: { from, to, insert }, selection: { anchor: cursor }, scrollIntoView: true, userEvent: "input" });
    view.focus();
  },
  /** Replaces a misspelled word with the chosen suggestion. */
  replaceRange(from: number, to: number, text: string) {
    editor.view.dispatch({ changes: { from, to, insert: text }, userEvent: "input" });
  },
  refreshSpelling: () => editor.refreshSpelling(),
  /** The shell's answer to a `request` message. */
  resolve(id: number, value: unknown) {
    waiting.get(id)?.(value);
    waiting.delete(id);
  },
  focus: () => editor.focus(),
  /** Closes the on-screen keyboard. */
  blur: () => editor.view.contentDOM.blur(),
};

window.kerntex = kerntex;
post({ type: "ready" });
