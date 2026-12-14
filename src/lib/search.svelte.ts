// Project-wide search and replace (Ctrl+Shift+F). The backend searches the
// files on disk (core/search.rs) and the editor's unsaved text; replacing
// goes through the editor for open files (so Ctrl+Z undoes it there) and
// writes the other files directly, keeping their old text for "Undo".

import { untrack } from "svelte";
import { api, confirmDialog, toAppError } from "./api";
import { ws } from "./workspace.svelte";
import { settings } from "./settings.svelte";
import { toast, toastError } from "./toasts.svelte";
import type { AppError, FileMatches, MatchAt, SearchQuery, SearchResults } from "./types";

/** Pause after typing in the search field before searching. */
const TYPE_DEBOUNCE_MS = 200;
/** Pause after editing a document before the results are refreshed. */
const EDIT_DEBOUNCE_MS = 600;

/** What one replace changed, so it can be undone. */
interface UndoStep {
  label: string;
  /** Files written on disk: their text before, and the tag of what KernTeX wrote. */
  disk: { path: string; original: string; tag: string }[];
  /** Open files changed in the editor: text before and after. */
  buffers: { path: string; before: string; after: string }[];
}

export const search = $state({
  query: "",
  replacement: "",
  showReplace: false,
  results: null as SearchResults | null,
  /** The query `results` are for (replacing uses it, not the fields as edited since). */
  resultsQuery: null as SearchQuery | null,
  error: null as AppError | null,
  running: false,
  /** Replacing in progress (buttons disabled). */
  replacing: false,
  /** Files whose matches are folded away. */
  collapsed: [] as string[],
  undo: null as UndoStep | null,
  /** Project the results and the undo step belong to. */
  root: null as string | null,
  /** Bumped to move the focus into the search field (Ctrl+Shift+F while the panel is open). */
  focusRequest: 0,
});

export function currentQuery(): SearchQuery {
  return { query: search.query, caseSensitive: settings.searchCase, wholeWord: settings.searchWord, regex: settings.searchRegex };
}

/** Unsaved text of open files, by path. */
function buffers(): Record<string, string> {
  const out: Record<string, string> = {};
  for (const t of ws.tabs) {
    if (t.kind !== "text" || !t.dirty) continue;
    const text = ws.editor?.text(t.path);
    if (text != null) out[t.path] = text;
  }
  return out;
}

let generation = 0;

/** Searches now; results of an older search that finishes later are dropped. */
export async function runSearch() {
  const p = ws.project;
  const gen = ++generation;
  if (!p || !search.query) {
    search.results = null;
    search.error = null;
    search.running = false;
    return;
  }
  search.running = true;
  const query = currentQuery();
  try {
    const res = await api.searchProject(p.root, query, buffers());
    if (gen !== generation) return;
    search.results = res;
    search.resultsQuery = query;
    search.root = p.root;
    search.error = null;
  } catch (e) {
    if (gen !== generation) return;
    search.results = null;
    search.error = toAppError(e);
  } finally {
    if (gen === generation) search.running = false;
  }
}

let timer: ReturnType<typeof setTimeout> | undefined;
function schedule(ms: number) {
  clearTimeout(timer);
  timer = setTimeout(runSearch, ms);
}

/** Keeps the results current while `active()` is true (the panel is visible). Call from a component. */
export function trackSearch(active: () => boolean) {
  // Another project: its results and undo step don't apply.
  $effect(() => {
    const root = ws.project?.root ?? null;
    if (untrack(() => search.root) !== root) untrack(resetSearch);
  });
  $effect(() => {
    void [search.query, settings.searchCase, settings.searchWord, settings.searchRegex];
    if (!untrack(active)) return;
    schedule(TYPE_DEBOUNCE_MS);
  });
  // Edits in the editor and changes on disk: refresh after a pause.
  $effect(() => {
    void [ws.editVersion, ws.fsVersion, ws.project?.root];
    if (!active()) return;
    if (untrack(() => search.query) === "") return;
    schedule(EDIT_DEBOUNCE_MS);
  });
  $effect(() => () => clearTimeout(timer));
}

/** Opens the panel and focuses the search field, prefilled with the editor's selection (one line). */
export function openProjectSearch(opts: { replace?: boolean } = {}) {
  const view = ws.editor?.view;
  if (view && ws.active && document.activeElement?.closest(".cm-editor")) {
    const { from, to } = view.state.selection.main;
    const sel = view.state.sliceDoc(from, to);
    if (sel && !sel.includes("\n") && sel.length <= 200) search.query = settings.searchRegex ? sel.replace(/[.*+?^${}()|[\]\\]/g, "\\$&") : sel;
  }
  if (opts.replace) search.showReplace = true;
  settings.layout.treeOpen = true;
  settings.layout.side = "search";
  search.focusRequest++;
}

/** Jumps to a match and selects it. */
export async function gotoMatch(file: FileMatches, i: number) {
  const m = file.matches[i];
  await ws.openFile(file.path, m.line, m.column, m.endLine === m.line ? m.endColumn : undefined);
}

function isOpen(path: string) {
  return ws.tabs.some((t) => t.path === path && t.kind === "text") && ws.editor?.text(path) != null;
}

/** Replaces in one open file through the editor (one undoable step). Returns the number of replacements. */
async function replaceInBuffer(query: SearchQuery, path: string, only: MatchAt[] | null, undo: UndoStep): Promise<number> {
  const before = ws.editor?.text(path);
  if (before == null) return 0;
  const r = await api.replaceInText(query, search.replacement, before, only);
  if (r.count === 0 || r.text === before) return 0;
  // The user may have typed while the backend worked: don't overwrite that.
  if (ws.editor?.text(path) !== before) throw { source: "app", title: "The text changed since the search", detail: null, hint: "Nothing was replaced. Search again, then replace." } satisfies AppError;
  ws.editor?.applyText(path, r.text);
  ws.onEdit(path, r.text);
  undo.buffers.push({ path, before, after: r.text });
  return r.count;
}

/** The step in `search.undo` as it was made (the state holds a proxy of it). */
let lastUndo: UndoStep | null = null;

/**
 * Replaces matches: one (`only` with one position), all in one file, or all in
 * the results (`files` = every file). Open files change in the editor (Ctrl+Z
 * undoes it there), the others on disk.
 */
async function replace(files: FileMatches[], only: MatchAt[] | null, label: string, opts: { more?: boolean; rest?: UndoStep | null } = {}) {
  const p = ws.project;
  const query = search.resultsQuery;
  if (!p || !query || p.root !== search.root || search.replacing || files.length === 0) return;
  search.replacing = true;
  const undo: UndoStep = { label, disk: [], buffers: [] };
  // "Replace the rest" goes on from the step before: one "Undo replace" takes back both.
  const earlier = opts.rest && search.undo != null && lastUndo === opts.rest ? opts.rest : null;
  let count = 0;
  const failed: string[] = [];
  try {
    const onDisk = [];
    for (const f of files) {
      if (isOpen(f.path)) {
        try {
          count += await replaceInBuffer(query, f.path, only, undo);
        } catch (e) {
          failed.push(`${f.path}: ${toAppError(e).title}`);
        }
      } else onDisk.push({ path: f.path, expected: f.tag, only });
    }
    if (onDisk.length) {
      const out = await api.replaceInFiles(p.root, query, search.replacement, onDisk);
      for (const r of out.replaced) {
        count += r.count;
        undo.disk.push({ path: r.path, original: r.original, tag: r.tag });
      }
      for (const f of out.failed) failed.push(`${f.path}: ${f.reason}`);
      if (out.replaced.length) {
        ws.fsVersion++;
        void ws.loadRefs();
      }
    }
  } catch (e) {
    toastError(toAppError(e));
  } finally {
    search.replacing = false;
  }
  const changed = undo.disk.length + undo.buffers.length;
  if (changed) {
    if (earlier) {
      // A file changed in both steps goes back to its text before the first.
      for (const d of earlier.disk) {
        const again = undo.disk.find((x) => x.path === d.path);
        if (again) again.original = d.original;
        else undo.disk.push(d);
      }
      for (const b of earlier.buffers) {
        const again = undo.buffers.find((x) => x.path === b.path);
        if (again) again.before = b.before;
        else undo.buffers.push(b);
      }
    }
    search.undo = undo;
    lastUndo = undo;
  }
  await runSearch();
  // The search had stopped at its limit: say what is left, and offer to go on.
  const left = opts.more && search.root === p.root ? search.results : null;
  if (left?.matchCount && changed && !failed.length) {
    const n = `${left.matchCount}${left.truncated ? "+" : ""}`;
    toast(
      {
        kind: "info", source: "KernTeX",
        title: `Replaced ${count} match${count === 1 ? "" : "es"} in ${changed} file${changed === 1 ? "" : "s"}; ${n} more ${left.matchCount === 1 && !left.truncated ? "is" : "are"} left`,
        body: "The search stops at 5000 results, so the other files weren't touched yet.",
        action: { label: "Replace the rest", run: () => void replace(left.files, null, "Replace all", { more: left.truncated, rest: undo }) },
      },
      15000,
    );
    return;
  }
  if (failed.length) {
    toast({ kind: "warning", source: "KernTeX", title: `${failed.length} file${failed.length === 1 ? " was" : "s were"} left unchanged`, body: failed.slice(0, 5).join("\n") + (failed.length > 5 ? "\n…" : "") }, 9000);
  } else if (count > 1 || changed > 1) {
    toast(
      { kind: "success", source: "KernTeX", title: `Replaced ${count} match${count === 1 ? "" : "es"} in ${changed} file${changed === 1 ? "" : "s"}`, action: { label: "Undo", run: () => void undoReplace() } },
      6000,
    );
  }
}

export function replaceOne(file: FileMatches, i: number) {
  const m = file.matches[i];
  return replace([file], [{ line: m.line, column: m.column }], "Replace");
}

export function replaceInFile(file: FileMatches) {
  return replace([file], null, `Replace in ${file.path}`);
}

export async function replaceAll() {
  const r = search.results;
  if (!r || r.files.length === 0) return;
  if (r.files.length > 1 || r.truncated) {
    const how = "Open files change in the editor (Ctrl+Z undoes it there); the others are saved right away. “Undo replace” in the search panel restores all of them.";
    const files = `${r.files.length} file${r.files.length === 1 ? "" : "s"}`;
    const ok = await confirmDialog(
      r.truncated
        ? // The count is where the search stopped, not what will be replaced.
          `Replace every match in the ${files} listed with “${search.replacement}”?\n\nThe search stopped at ${r.matchCount} results, so there are more than it shows: all matches in the listed files are replaced, and none in other files yet. Afterwards you see what is left and can replace that too.\n\n${how}`
        : `Replace ${r.matchCount} match${r.matchCount === 1 ? "" : "es"} in ${files} with “${search.replacement}”?\n\n${how}`,
      "Replace in project",
      { ok: "Replace all", cancel: "Cancel" },
    );
    if (!ok) return;
  }
  await replace(r.files, null, "Replace all", { more: r.truncated });
}

/** Restores the files the last replace changed, where they haven't been changed again since. */
export async function undoReplace() {
  const p = ws.project;
  const u = search.undo;
  if (!p || !u || p.root !== search.root) return;
  search.undo = null;
  const skipped: string[] = [];
  /** Skipped files that are open: there Ctrl+Z still helps. */
  let open = 0;
  let wrote = false;
  for (const b of u.buffers) {
    const now = ws.editor?.text(b.path);
    if (now === b.after) {
      ws.editor!.applyText(b.path, b.before);
      ws.onEdit(b.path, b.before);
    } else if (now != null && isOpen(b.path)) {
      skipped.push(b.path);
      open++;
    } else {
      // Its tab was closed since: saved with the replacement, or closed without saving.
      try {
        const disk = await api.readFile(p.root, b.path);
        if (disk === b.after) {
          await api.writeFile(p.root, b.path, b.before);
          wrote = true;
        } else if (disk !== b.before) skipped.push(b.path);
      } catch {
        skipped.push(b.path);
      }
    }
  }
  for (const d of u.disk) {
    try {
      // Only if nobody changed it since (the tag of what the replace wrote).
      await api.writeFile(p.root, d.path, d.original, d.tag);
      wrote = true;
    } catch {
      skipped.push(d.path);
    }
  }
  if (wrote) {
    ws.fsVersion++;
    void ws.loadRefs();
  }
  if (skipped.length) {
    toast({ kind: "warning", source: "KernTeX", title: "Some files changed since the replace", body: `Left as they are: ${skipped.join(", ")}.${open ? " In an open file, Ctrl+Z still takes the replacement back." : ""}` }, 9000);
  } else {
    toast({ kind: "success", source: "KernTeX", title: "Replace undone" }, 2500);
  }
  await runSearch();
}

/** Clears the results when the project closes. */
export function resetSearch() {
  generation++;
  search.root = ws.project?.root ?? null;
  search.results = null;
  search.resultsQuery = null;
  search.error = null;
  search.undo = null;
  search.collapsed = [];
}
