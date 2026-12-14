// CodeMirror 6 setup for LaTeX. One EditorView; each open file keeps its own
// EditorState (so undo history survives tab switches).

import { EditorState, EditorSelection, Compartment, Prec, StateEffect, Transaction, type Extension } from "@codemirror/state";
import {
  EditorView, keymap, lineNumbers, highlightActiveLine, highlightActiveLineGutter, drawSelection,
  dropCursor, rectangularSelection, highlightSpecialChars, hoverTooltip,
  closeHoverTooltips,
} from "@codemirror/view";
import { defaultKeymap, history, historyKeymap, indentWithTab, isolateHistory } from "@codemirror/commands";
import { StreamLanguage, bracketMatching, syntaxHighlighting, HighlightStyle, indentOnInput, foldGutter, foldKeymap } from "@codemirror/language";
import { stex } from "@codemirror/legacy-modes/mode/stex";
import { search, searchKeymap, highlightSelectionMatches } from "@codemirror/search";
import { autocompletion, acceptCompletion, completionKeymap, closeBrackets, closeBracketsKeymap, snippetCompletion, insertCompletionText, type CompletionContext, type Completion, type CompletionResult } from "@codemirror/autocomplete";
import { linter, lintGutter, forceLinting, type Diagnostic as CmDiagnostic } from "@codemirror/lint";
import { tags as t } from "@lezer/highlight";
import { COMMANDS, ENVIRONMENTS, ENV_BODY, TYPST_FUNCTIONS } from "./completions";
import { typst } from "./typst-mode";
import { searchCitations } from "./citeSearch";
import { findMissingPackages, usepackageInsertPos, PACKAGE_INFO } from "./packages";
import type { Diagnostic, ProjectRefs, ZoteroFound } from "../types";
import { mathHover } from "./mathHover";
import { spellChecking, recheckSpelling, spellMenuAtCursor, type SpellHost } from "./spell";
import { emphasisMarks, toggleEmphasis, type Emphasis } from "./emphasis";

/** Mod+B / Mod+I: bold or italic around every selection (one undo step). False: not a file for it. */
export function emphasize(view: EditorView, path: string, kind: Emphasis): boolean {
  const marks = emphasisMarks(path, kind);
  if (!marks || view.state.readOnly) return false;
  const doc = view.state.doc.toString();
  view.dispatch(
    view.state.changeByRange((r) => {
      const ed = toggleEmphasis(doc, r.from, r.to, marks);
      return { changes: { from: ed.from, to: ed.to, insert: ed.insert }, range: EditorSelection.range(ed.selFrom, ed.selTo) };
    }),
    { scrollIntoView: true, userEvent: "input.emphasis" },
  );
  return true;
}

export interface EditorHost extends SpellHost {
  onChange(path: string, text: string): void;
  getRefs(): ProjectRefs;
  /** Zotero items for a citation query (empty when Zotero isn't there); never throws. */
  searchZotero(query: string): Promise<ZoteroFound[]>;
  /** A citation from Zotero was inserted (its entry may need to go into the .bib). */
  onZoteroCite(found: ZoteroFound): void;
  /** Compile diagnostics for this file. */
  getDiagnostics(path: string): Diagnostic[];
  /** Preamble source for package checks (the main file's text), or null. */
  getPreamble(path: string): string | null;
  /** Text of the files the main preamble \input's (macros.tex, local .sty …), so packages loaded there count. */
  getPreambleIncludes?(path: string): string;
  /** Where the preamble and its included files load `pkg` (for the option-clash error). */
  packageLoads?(pkg: string): { path: string; line: number; options: boolean }[];
  /** Shows a line of a project file. */
  openAt?(path: string, line: number): void;
  /** Deletes one line of a project file (undoable). */
  removeLine?(path: string, line: number): void;
  /** The document's own math commands, as KaTeX macros, for the formula preview on hover. */
  mathMacros?(path: string): Record<string, string>;
  /** Opens the formula builder on the formula at `pos` (the button under the preview on hover). */
  editFormula?(view: EditorView, pos: number): void;
  formulaShortcut?: string;
  /** Called when the quick fix wants to edit another file (the main file). */
  addPackage(pkg: string, path: string): void;
  /** Ctrl+click (Cmd+click on macOS): show this line in the PDF (SyncTeX, or Typst's own positions). */
  showInPdf(path: string, line: number): void;
  /** The cursor moved to another line (or another file was shown); 1-based. */
  onCursor?(path: string, line: number): void;
}

const isMac = typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform);

/** Ctrl+click puts the cursor there and jumps to that spot in the PDF (instead of adding a cursor). */
function syncClick(host: EditorHost, path: () => string): Extension {
  return EditorView.domEventHandlers({
    mousedown(e, view) {
      if (e.button !== 0 || !(isMac ? e.metaKey : e.ctrlKey) || e.altKey || e.shiftKey) return false;
      const pos = view.posAtCoords({ x: e.clientX, y: e.clientY });
      if (pos == null) return false;
      e.preventDefault();
      view.dispatch({ selection: { anchor: pos } });
      view.focus();
      host.showInPdf(path(), view.state.doc.lineAt(pos).number);
      return true;
    },
  });
}

const latex = StreamLanguage.define(stex);
const typstLang = StreamLanguage.define(typst);

function isTypst(path: string) {
  return /\.typ$/i.test(path);
}

const highlight = HighlightStyle.define([
  { tag: t.tagName, color: "var(--syn-command)" },
  { tag: t.keyword, color: "var(--syn-keyword)", fontWeight: "600" },
  { tag: [t.atom, t.bool], color: "var(--syn-atom)" },
  { tag: t.number, color: "var(--syn-number)" },
  { tag: t.special(t.variableName), color: "var(--syn-math)" },
  { tag: t.variableName, color: "var(--syn-math)" },
  { tag: t.comment, color: "var(--syn-comment)", fontStyle: "italic" },
  { tag: t.bracket, color: "var(--syn-bracket)" },
  { tag: t.string, color: "var(--syn-string)" },
  { tag: t.invalid, color: "var(--danger)" },
  { tag: t.strong, fontWeight: "700" },
  { tag: t.emphasis, fontStyle: "italic" },
]);

const baseTheme = EditorView.theme({
  "&": { height: "100%", backgroundColor: "var(--editor-bg)", color: "var(--text)" },
  ".cm-scroller": { fontFamily: "var(--font-mono)", lineHeight: "1.6" },
  ".cm-content": { caretColor: "var(--accent)", padding: "12px 0" },
  ".cm-cursor, .cm-dropCursor": { borderLeftColor: "var(--accent)", borderLeftWidth: "2px" },
  "&.cm-focused .cm-selectionBackground, .cm-selectionBackground, ::selection": { backgroundColor: "var(--selection) !important" },
  ".cm-gutters": { backgroundColor: "var(--editor-bg)", color: "var(--text-faint)", border: "none" },
  ".cm-activeLineGutter": { backgroundColor: "transparent", color: "var(--text-muted)" },
  ".cm-activeLine": { backgroundColor: "var(--active-line)" },
  ".cm-matchingBracket": { backgroundColor: "var(--bracket-match)", outline: "none" },
  ".cm-searchMatch": { backgroundColor: "var(--search-match)" },
  ".cm-searchMatch.cm-searchMatch-selected": { backgroundColor: "var(--search-match-selected)" },
  ".cm-selectionMatch": { backgroundColor: "var(--selection-match)" },
  ".cm-tooltip": { backgroundColor: "var(--surface-raised)", color: "var(--text)", border: "1px solid var(--border)", borderRadius: "8px", boxShadow: "var(--shadow-lg)", overflow: "hidden" },
  ".cm-tooltip-autocomplete > ul > li[aria-selected]": { backgroundColor: "var(--accent-soft)", color: "var(--text)" },
  ".cm-completionDetail": { color: "var(--text-muted)", fontStyle: "normal", marginLeft: "1em" },
  ".cm-completionInfo": { whiteSpace: "pre-line" },
  ".cm-panels": { backgroundColor: "var(--surface)", color: "var(--text)", borderColor: "var(--border)" },
  ".cm-panel.cm-search": { padding: "8px 44px 8px 10px", fontFamily: "var(--font-ui)" },
  ".cm-panel.cm-search input, .cm-panel.cm-search button": { fontFamily: "var(--font-ui)", fontSize: "13px" },
  ".cm-panel.cm-search label": { display: "inline-flex", alignItems: "center", gap: "4px", marginRight: "8px", fontSize: "12px", color: "var(--text-muted)", cursor: "pointer" },
  ".cm-panel.cm-search .cm-button": { padding: "3px 10px", cursor: "pointer" },
  ".cm-panel.cm-search .cm-button:hover": { borderColor: "var(--accent)" },
  ".cm-panel.cm-search [name=close]": {
    top: "6px", right: "8px", width: "28px", height: "28px", padding: "0",
    display: "flex", alignItems: "center", justifyContent: "center",
    fontSize: "20px", lineHeight: "1", color: "var(--text-muted)",
    borderRadius: "6px", cursor: "pointer",
  },
  ".cm-panel.cm-search [name=close]:hover": { backgroundColor: "var(--surface-raised)", color: "var(--text)" },
  ".cm-textfield": { backgroundColor: "var(--input-bg)", border: "1px solid var(--border)", borderRadius: "6px", color: "var(--text)", padding: "3px 6px" },
  ".cm-button": { backgroundImage: "none", backgroundColor: "var(--surface-raised)", border: "1px solid var(--border)", borderRadius: "6px", color: "var(--text)" },
  ".cm-diagnostic": { padding: "6px 10px", fontFamily: "var(--font-ui)", fontSize: "13px", maxWidth: "520px" },
  ".cm-diagnostic-error": { borderLeft: "3px solid var(--danger)" },
  ".cm-diagnostic-warning": { borderLeft: "3px solid var(--warning)" },
  ".cm-diagnostic-info": { borderLeft: "3px solid var(--info)" },
  ".cm-diagnosticText": { display: "block" },
  ".cm-diagnosticAction": {
    display: "inline-block", margin: "8px 6px 2px 0", padding: "4px 10px",
    backgroundColor: "var(--accent-soft)", color: "var(--text)", border: "1px solid var(--accent)",
    borderRadius: "6px", font: "inherit", fontSize: "12px", cursor: "pointer",
  },
  ".cm-diagnosticAction:hover": { backgroundColor: "var(--accent)", color: "var(--on-accent)" },
  ".cm-diagnosticSource": { marginTop: "4px", fontSize: "11px", opacity: "0.6" },
  ".cm-lintRange-error": { backgroundImage: "none", textDecoration: "underline wavy var(--danger)", textUnderlineOffset: "3px" },
  ".cm-lintRange-warning": { backgroundImage: "none", textDecoration: "underline wavy var(--warning)", textUnderlineOffset: "3px" },
  ".cm-misspelled": { textDecoration: "underline wavy var(--spell)", textDecorationSkipInk: "none", textUnderlineOffset: "3px" },
  ".cm-lintRange-info": { backgroundImage: "none", textDecoration: "underline dotted var(--info)", textUnderlineOffset: "3px" },
  ".cm-foldGutter span": { color: "var(--text-faint)" },
  ".kx-pkg-tip": { padding: "8px 10px", fontFamily: "var(--font-ui)", fontSize: "13px", maxWidth: "380px" },
  ".kx-pkg-tip b": { fontFamily: "var(--font-mono)" },
});

/** Typst: `@` references (labels and citation keys) and `#` functions. */
function typstCompletions(host: EditorHost) {
  const fnOptions: Completion[] = TYPST_FUNCTIONS.map(([tpl, detail]) => {
    const label = "#" + tpl.replace(/[([\s].*$/, "");
    return snippetCompletion("#" + tpl.replace(/\{\}/g, "${}"), { label, detail, type: "function" });
  });
  return (ctx: CompletionContext) => {
    const ref = ctx.matchBefore(/@[\p{L}\p{N}_\-.:]*$/u);
    if (ref && (ref.from === 0 || !/\w/.test(ctx.state.sliceDoc(ref.from - 1, ref.from)))) {
      const refs = host.getRefs();
      // No validFor: citations are searched anew on every keystroke.
      const query = ref.text.slice(1);
      const lower = query.toLowerCase();
      return {
        from: ref.from + 1,
        filter: false,
        options: [
          ...refs.labels.filter((l) => l.name.toLowerCase().includes(lower)).map((l) => ({ label: l.name, detail: `${l.file}:${l.line}`, type: "variable" })),
          ...searchCitations(refs.citations, query),
        ],
      };
    }
    const word = ctx.matchBefore(/#[a-zA-Z.]*$/);
    if (!word || (word.from === word.to && !ctx.explicit)) return null;
    return { from: word.from, validFor: /^#[a-zA-Z.]*$/, options: fnOptions };
  };
}

/** Where a citation key is being typed: in `\cite{…}` (LaTeX) or after `@` (Typst). */
function citeQuery(ctx: CompletionContext, typst: boolean): { from: number; query: string } | null {
  if (typst) {
    const ref = ctx.matchBefore(/@[\p{L}\p{N}_\-.:]*$/u);
    if (!ref || (ref.from > 0 && /\w/.test(ctx.state.sliceDoc(ref.from - 1, ref.from)))) return null;
    return { from: ref.from + 1, query: ref.text.slice(1) };
  }
  const arg = ctx.matchBefore(/\\[a-zA-Z]*cite[a-zA-Z]*\*?(?:\[[^\]]*\])*\{([^}]*)$/);
  if (!arg) return null;
  const inner = arg.text.slice(arg.text.lastIndexOf("{") + 1);
  const query = inner.slice(inner.lastIndexOf(",") + 1);
  return { from: arg.to - query.trimStart().length, query: query.trim() };
}

/** `Knuth 1984 · The TeXbook` */
function zoteroDetail(f: ZoteroFound): string {
  const [a, b] = f.authors;
  const who = !a ? "" : f.authors.length === 1 ? a : f.authors.length === 2 ? `${a} & ${b}` : `${a} et al.`;
  return [[who, f.year].filter(Boolean).join(" "), f.title].filter(Boolean).join(" · ");
}

/**
 * Citations from the Zotero library that the project's .bib files don't have
 * yet, listed under “Zotero” below the project's own. Asked for after a short
 * pause in typing, so Zotero isn't queried on every keystroke.
 */
function zoteroCompletions(host: EditorHost, typst: boolean) {
  return async (ctx: CompletionContext): Promise<CompletionResult | null> => {
    const at = citeQuery(ctx, typst);
    if (!at || at.query.length < 3) return null;
    await new Promise((r) => setTimeout(r, 250));
    if (ctx.aborted) return null;
    const known = new Set(host.getRefs().citations.map((c) => c.key));
    const found = (await host.searchZotero(at.query)).filter((f) => !known.has(f.key));
    if (ctx.aborted || found.length === 0) return null;
    return {
      from: at.from,
      filter: false,
      options: found.map((f) => ({
        label: f.key,
        detail: zoteroDetail(f),
        info: [f.title, f.authors.join(", "), `Zotero · ${f.library} — added to the .bib when chosen`].filter(Boolean).join("\n"),
        type: "text",
        section: { name: "Zotero", rank: 1 },
        apply: (view, _c, from, to) => {
          view.dispatch(insertCompletionText(view.state, f.key, from, to));
          host.onZoteroCite(f);
        },
      })),
    };
  };
}

/** Completions for \commands, \begin{env}, \ref{label}, \cite{key}. */
function latexCompletions(host: EditorHost) {
  const cmdOptions: Completion[] = COMMANDS.map(([c, detail]) => {
    const name = c.replace(/\{.*$|\[.*$|\s$/, "");
    if (c.includes("{")) {
      const tpl = "\\" + c.replace(/\{\}/g, () => "{${}}").replace(/\[width=\\linewidth\]/, "[width=\\linewidth]");
      return snippetCompletion(tpl, { label: "\\" + name, detail, type: "function" });
    }
    return { label: "\\" + name, apply: "\\" + c, detail, type: "keyword" };
  });
  const envOptions: Completion[] = ENVIRONMENTS.map(([env, detail]) => {
    const body = (ENV_BODY[env] ?? "\t|").replace(/\{\|\}/g, "{${}}").replace(/\|/, "${}").replace(/\{\}/g, "{}");
    return snippetCompletion(`\\begin{${env}}\n${body}\n\\end{${env}}`, { label: `\\begin{${env}}`, detail, type: "class" });
  });

  return (ctx: CompletionContext) => {
    // Inside \ref{…} / \cite{…} (also with optional args and comma lists).
    const arg = ctx.matchBefore(/\\([a-zA-Z]*(?:ref|cite[a-z]*|Cref|cref))\*?(?:\[[^\]]*\])*\{([^}]*)$/);
    if (arg) {
      const cmd = arg.text.match(/^\\([a-zA-Z]+)/)![1];
      const inner = arg.text.slice(arg.text.lastIndexOf("{") + 1);
      const lastComma = inner.lastIndexOf(",");
      const from = arg.to - (inner.length - (lastComma + 1));
      const refs = host.getRefs();
      if (/cite/i.test(cmd)) {
        // The query may contain spaces ("knuth 1984"); the chosen key replaces
        // all of it. filter: false because we match more than the key.
        const query = inner.slice(lastComma + 1);
        const start = from + query.length - query.trimStart().length;
        return { from: start, filter: false, options: searchCitations(refs.citations, query) };
      }
      return {
        from, validFor: /^[^,}\s]*$/,
        options: refs.labels.map((l) => ({ label: l.name, detail: `${l.file}:${l.line}`, type: "variable" })),
      };
    }
    const beginArg = ctx.matchBefore(/\\(begin|end)\{[a-zA-Z*]*$/);
    if (beginArg) {
      const from = beginArg.text.indexOf("{") + 1 + beginArg.from;
      return { from, validFor: /^[a-zA-Z*]*$/, options: ENVIRONMENTS.map(([e, detail]) => ({ label: e, detail, type: "class" })) };
    }
    const word = ctx.matchBefore(/\\[a-zA-Z]*$/);
    if (!word || (word.from === word.to && !ctx.explicit)) return null;
    return { from: word.from, validFor: /^\\[a-zA-Z]*$/, options: [...envOptions, ...cmdOptions] };
  };
}

/** Signals that compile diagnostics changed, so the linter must run again
 *  even though the document text didn't change. */
const diagnosticsChanged = StateEffect.define<null>();

/** Compile diagnostics + missing-package checks with a one-click fix. */
function latexLinter(host: EditorHost, getPath: () => string) {
  return linter((view) => {
    const path = getPath();
    const doc = view.state.doc;
    const text = doc.toString();
    const out: CmDiagnostic[] = [];
    for (const d of host.getDiagnostics(path)) {
      if (!d.line || d.line < 1 || d.line > doc.lines) continue;
      const line = doc.line(d.line);
      // Underline the near-snippet if we can find it, else the whole line.
      let from = line.from, to = line.to;
      if (d.column) {
        // Exact position (Typst reports start and end).
        from = Math.min(line.to, line.from + d.column - 1);
        const endLine = d.endLine && d.endLine <= doc.lines ? doc.line(d.endLine) : line;
        to = d.endColumn ? Math.min(endLine.to, endLine.from + d.endColumn - 1) : line.to;
        if (to <= from) to = Math.min(doc.length, from + 1);
      }
      const near = d.message.match(/near “(.+?)”/);
      if (near) {
        const i = line.text.indexOf(near[1].split(/\s/)[0]);
        if (i >= 0) { from = line.from + i; to = from + near[1].split(/\s/)[0].length; }
      }
      if (from === to) to = Math.min(doc.length, from + 1);
      out.push({ from, to, severity: d.severity, source: d.source, message: d.message + (d.hint ? `\n\n${d.hint}` : ""), actions: clashActions(host, d.message) });
    }
    if (path.endsWith(".tex")) {
      const preamble = host.getPreamble(path);
      const included = host.getPreambleIncludes?.(path) ?? "";
      for (const m of findMissingPackages(text, preamble ?? text, included)) {
        out.push({
          from: m.from, to: m.to, severity: "warning", source: "KernTeX",
          message: `${m.trigger} needs the “${m.pkg}” package, which isn't loaded.`,
          actions: [{
            name: `Add \\usepackage{${m.pkg}} to preamble`,
            apply: (v) => {
              if (preamble === null || preamble === text) {
                // Insert, select the new line and show it; the popup closes.
                const pos = usepackageInsertPos(v.state.doc.toString());
                const line = `\\usepackage{${m.pkg}}`;
                const start = pos > 0 ? pos + 1 : 0;
                v.dispatch({
                  changes: { from: pos, insert: `${pos > 0 ? "\n" : ""}${line}${pos > 0 ? "" : "\n"}` },
                  selection: { anchor: start, head: start + line.length },
                  effects: [closeHoverTooltips, EditorView.scrollIntoView(start, { y: "center" })],
                });
                v.focus();
              } else {
                v.dispatch({ effects: closeHoverTooltips });
                host.addPackage(m.pkg, path);
              }
            },
          }],
        });
      }
    }
    return out;
  }, { delay: 400, needsRefresh: (u) => u.transactions.some((t) => t.effects.some((e) => e.is(diagnosticsChanged))) });
}

/**
 * "Option clash for package X": X is loaded twice with different options.
 * Offers to show each place that loads it, and to remove a bare
 * \usepackage{X} when another load has the options (the usual cause: a
 * second \usepackage added to the main file while macros.tex has the real one).
 */
function clashActions(host: EditorHost, message: string): CmDiagnostic["actions"] {
  const pkg = /Option clash for package ([\w.-]+)/.exec(message)?.[1];
  if (!pkg || !host.packageLoads) return undefined;
  const loads = host.packageLoads(pkg);
  if (loads.length < 2) return undefined;
  const actions: { name: string; apply: (view: EditorView) => void }[] = [];
  const bare = loads.filter((l) => !l.options);
  if (bare.length && bare.length < loads.length && host.removeLine) {
    // Bottom-up, so the line numbers of the others stay right.
    const remove = [...bare].sort((a, b) => (a.path === b.path ? b.line - a.line : 0));
    actions.push({
      name: bare.length === 1 ? `Remove \\usepackage{${pkg}} in ${bare[0].path}:${bare[0].line}` : `Remove the ${bare.length} \\usepackage{${pkg}} without options`,
      apply: (v) => {
        v.dispatch({ effects: closeHoverTooltips });
        for (const l of remove) host.removeLine!(l.path, l.line);
      },
    });
  }
  if (host.openAt) {
    for (const l of loads.slice(0, 3)) {
      actions.push({ name: `Show ${l.path}:${l.line}`, apply: (v) => { v.dispatch({ effects: closeHoverTooltips }); host.openAt!(l.path, l.line); } });
    }
  }
  return actions.length ? actions : undefined;
}

/** Hover over \usepackage{name} → short description. */
const packageHover = hoverTooltip((view, pos) => {
  const line = view.state.doc.lineAt(pos);
  for (const m of line.text.matchAll(/\\(?:usepackage|RequirePackage)\s*(?:\[[^\]]*\])?\s*\{([^}]*)\}/g)) {
    const start = line.from + (m.index ?? 0) + m[0].indexOf("{") + 1;
    let offset = start;
    for (const name of m[1].split(",")) {
      const from = offset, to = offset + name.length;
      offset = to + 1;
      if (pos < from || pos > to) continue;
      const pkg = name.trim();
      return {
        pos: from, end: to, above: true,
        create() {
          const dom = document.createElement("div");
          dom.className = "kx-pkg-tip";
          const b = document.createElement("b");
          b.textContent = pkg;
          dom.append(b, document.createTextNode(" — " + (PACKAGE_INFO[pkg] ?? "No description available. See ctan.org/pkg/" + pkg)));
          return { dom };
        },
      };
    }
  }
  return null;
});

export interface EditorController {
  view: EditorView;
  open(path: string, text: string): void;
  has(path: string): boolean;
  close(path: string): void;
  rename(from: string, to: string): void;
  text(path: string): string | null;
  replaceAll(path: string, text: string): void;
  /** Moves the cursor to a line; with columns (1-based), selects that range on it. */
  gotoLine(line: number, column?: number, endColumn?: number): void;
  refreshLint(): void;
  /** Checks the spelling of the current file again (dictionary or setting changed). */
  refreshSpelling(): void;
  /** Opens the suggestions for the misspelled word at the cursor; false if there is none. */
  spellMenuAtCursor(): boolean;
  setOptions(o: Partial<EditorOptions>): void;
  insertAt(path: string, pos: number, insert: string): void;
  /**
   * Replaces the text of an open file with `text` as one undoable step that
   * only touches the changed range (cursor and scroll position stay put).
   * Used for edits made by AI agents.
   */
  applyText(path: string, text: string): boolean;
  /** Inserts at the cursor of the current file (on a fresh line) and selects nothing. */
  insertAtCursor(text: string): void;
  /** Text of the cursor's line before and after the cursor (selection: around it). */
  cursorContext(): { before: string; after: string };
  /** Replaces the selection (or inserts at the cursor) inline, cursor after it. */
  insertInline(text: string): void;
  /** 1-based line of the cursor in the current file. */
  cursorLine(): number;
  focus(): void;
  destroy(): void;
}

/** Which key takes the highlighted suggestion. */
export type CompletionAccept = "tab" | "enter" | "both";

export interface EditorOptions {
  fontSize: number;
  wrap: boolean;
  completionAccept: CompletionAccept;
}

/**
 * The completion keys, with the accept key(s) chosen by the user. Precedence
 * is highest, so while the list is open Tab takes the suggestion instead of
 * indenting or jumping to the next snippet field (the snippet keymap is added
 * later at the same precedence, so it comes after this one). When the list is
 * closed, acceptCompletion does nothing and Tab / Enter work as usual.
 */
function completionKeys(accept: CompletionAccept): Extension {
  const keys = completionKeymap.filter((b) => b.key !== "Enter");
  if (accept !== "enter") keys.push({ key: "Tab", run: acceptCompletion });
  if (accept !== "tab") keys.push({ key: "Enter", run: acceptCompletion });
  return Prec.highest(keymap.of(keys));
}

export function createEditor(parent: HTMLElement, host: EditorHost, opts: EditorOptions & { onSave: () => void }): EditorController {
  const states = new Map<string, EditorState>();
  let current = "";
  const wrapC = new Compartment();
  const fontC = new Compartment();
  const acceptC = new Compartment();
  const fontTheme = (px: number) => EditorView.theme({ ".cm-scroller": { fontSize: `${px}px` } });

  const extensions = (path: string): Extension[] => [
    lineNumbers(), highlightActiveLineGutter(), highlightSpecialChars(), history(), foldGutter(), drawSelection(), dropCursor(),
    EditorState.allowMultipleSelections.of(true), indentOnInput(), bracketMatching(), closeBrackets(), rectangularSelection(),
    highlightActiveLine(), highlightSelectionMatches(), search({ top: true }),
    isTypst(path) ? typstLang : latex, syntaxHighlighting(highlight), baseTheme,
    autocompletion({
      override: [isTypst(path) ? typstCompletions(host) : latexCompletions(host), zoteroCompletions(host, isTypst(path))],
      icons: false, activateOnTyping: true, defaultKeymap: false,
    }),
    acceptC.of(completionKeys(opts.completionAccept)),
    latexLinter(host, () => current), lintGutter(), packageHover,
    /\.(tex|ltx)$/i.test(path) ? mathHover({ macros: () => host.mathMacros?.(current) ?? {}, edit: host.editFormula ? { run: (v, pos) => host.editFormula!(v, pos), shortcut: host.formulaShortcut ?? "" } : undefined }) : [], syncClick(host, () => current),
    /\.(tex|ltx)$/i.test(path) ? spellChecking(host, () => current) : [],
    wrapC.of(opts.wrap ? EditorView.lineWrapping : []),
    fontC.of(fontTheme(opts.fontSize)),
    // Mod+B / Mod+I, before the keymap (Mod-i is "select the syntax around" there). Not
    // a keymap entry: that would also take Mod+Shift+B (the sidebar) while Caps Lock is on.
    Prec.high(EditorView.domEventHandlers({
      keydown(e, v) {
        const mod = /Mac|iPhone|iPad/.test(navigator.platform) ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey;
        const key = e.key.toLowerCase();
        if (!mod || e.shiftKey || e.altKey || (key !== "b" && key !== "i")) return false;
        if (!emphasize(v, current, key === "b" ? "bold" : "italic")) return false;
        e.preventDefault();
        return true;
      },
    })),
    keymap.of([
      { key: "Mod-s", preventDefault: true, run: () => { opts.onSave(); return true; } },
      ...closeBracketsKeymap, ...defaultKeymap, ...searchKeymap, ...historyKeymap, ...foldKeymap, indentWithTab,
    ]),
    // A name for screen readers, following the open file (and renames, since it is read on every update).
    // Tab indents here, so say how to get out (CodeMirror: Escape, then Tab moves focus on).
    EditorView.contentAttributes.of(() => ({
      "aria-label": current ? `Editor: ${current}` : "Editor",
      "aria-description": "Tab indents. To leave the editor, press Escape, then Tab.",
    })),
    EditorView.updateListener.of((u) => {
      if (u.docChanged) host.onChange(current, u.state.doc.toString());
      if (u.docChanged || u.selectionSet) reportCursor(u.state);
    }),
  ];

  let lastCursor = "";
  function reportCursor(state: EditorState) {
    const line = state.doc.lineAt(state.selection.main.head).number;
    const key = `${current}\n${line}`;
    if (key === lastCursor || !current) return;
    lastCursor = key;
    host.onCursor?.(current, line);
  }

  const view = new EditorView({ parent, state: EditorState.create({ doc: "", extensions: extensions("") }) });
  let lastOptions: EditorOptions = { fontSize: opts.fontSize, wrap: opts.wrap, completionAccept: opts.completionAccept };
  const optionEffects = (o: EditorOptions) => [
    wrapC.reconfigure(o.wrap ? EditorView.lineWrapping : []),
    fontC.reconfigure(fontTheme(o.fontSize)),
    acceptC.reconfigure(completionKeys(o.completionAccept)),
  ];

  function syncOptions(state: EditorState): EditorState {
    return state.update({ effects: optionEffects(lastOptions) }).state;
  }

  return {
    view,
    open(path, text) {
      if (current) states.set(current, view.state);
      let st = states.get(path);
      if (!st) st = EditorState.create({ doc: text, extensions: extensions(path) });
      current = path;
      view.setState(syncOptions(st));
      forceLinting(view);
      reportCursor(view.state);
    },
    has: (p) => states.has(p) || current === p,
    close(path) {
      states.delete(path);
      if (current === path) current = "";
    },
    rename(from, to) {
      if (current === from) current = to;
      const st = states.get(from);
      if (st) { states.delete(from); states.set(to, st); }
    },
    text(path) {
      if (path === current) return view.state.doc.toString();
      return states.get(path)?.doc.toString() ?? null;
    },
    replaceAll(path, text) {
      if (path === current) view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: text } });
      else states.delete(path);
    },
    insertAt(path, pos, insert) {
      if (path === current) {
        view.dispatch({ changes: { from: pos, insert } });
      } else {
        const st = states.get(path);
        if (st) states.set(path, st.update({ changes: { from: pos, insert } }).state);
      }
    },
    applyText(path, text) {
      const st = path === current ? view.state : states.get(path);
      if (!st) return false;
      const old = st.doc.toString();
      if (old === text) return true;
      // Smallest change: skip the common start and end.
      let from = 0;
      while (from < old.length && from < text.length && old[from] === text[from]) from++;
      let oldEnd = old.length;
      let newEnd = text.length;
      while (oldEnd > from && newEnd > from && old[oldEnd - 1] === text[newEnd - 1]) {
        oldEnd--;
        newEnd--;
      }
      const spec = {
        changes: { from, to: oldEnd, insert: text.slice(from, newEnd) },
        annotations: [isolateHistory.of("full"), Transaction.userEvent.of("input.agent")],
      };
      if (path === current) view.dispatch(spec);
      else states.set(path, st.update(spec).state);
      return true;
    },
    insertAtCursor(text) {
      const { doc } = view.state;
      let line = doc.lineAt(view.state.selection.main.head);
      let at: number, insert: string;
      if (line.text.trim() === "") {
        // On an empty line: insert right here.
        at = line.from;
        insert = text;
      } else {
        // Inside a paragraph: never split it — insert after its last line.
        while (line.number < doc.lines && doc.line(line.number + 1).text.trim() !== "") line = doc.line(line.number + 1);
        at = line.to;
        insert = "\n\n" + text.replace(/\n$/, "");
      }
      view.dispatch({ changes: { from: at, insert }, selection: { anchor: at + insert.length }, scrollIntoView: true });
      view.focus();
    },
    gotoLine(line, column, endColumn) {
      const doc = view.state.doc;
      const l = doc.line(Math.max(1, Math.min(line, doc.lines)));
      const anchor = column ? Math.min(l.to, l.from + column - 1) : l.from;
      const head = column && endColumn ? Math.min(l.to, l.from + endColumn - 1) : anchor;
      view.dispatch({ selection: { anchor, head }, effects: EditorView.scrollIntoView(anchor, { y: "center" }) });
      view.focus();
    },
    refreshLint() {
      view.dispatch({ effects: diagnosticsChanged.of(null) });
      forceLinting(view);
    },
    refreshSpelling() {
      view.dispatch({ effects: recheckSpelling.of(null) });
    },
    spellMenuAtCursor: () => spellMenuAtCursor(view, host),
    setOptions(o) {
      lastOptions = { ...lastOptions, ...o };
      view.dispatch({ effects: optionEffects(lastOptions) });
    },
    cursorContext() {
      const { from, to } = view.state.selection.main;
      const line = view.state.doc.lineAt(from);
      const end = view.state.doc.lineAt(to);
      return { before: line.text.slice(0, from - line.from), after: end.text.slice(to - end.from) };
    },
    insertInline(text) {
      view.dispatch(view.state.replaceSelection(text), { scrollIntoView: true, userEvent: "input" });
      view.focus();
    },
    cursorLine: () => view.state.doc.lineAt(view.state.selection.main.head).number,
    focus: () => view.focus(),
    destroy: () => view.destroy(),
  };
}
