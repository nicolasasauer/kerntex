// The document outline for the sidebar: headings of the main document and of
// every file it includes, kept in step with the editor while the user types.
// Parsing is in `latex/outline.ts`; this module feeds it texts (editor buffers
// first, else the files on disk) and works out the section the cursor is in.

import { untrack } from "svelte";
import { api } from "./api";
import { ws, isTextFile, toEditorText } from "./workspace.svelte";
import {
  buildOutline, currentIndex, isTypstPath, parseLatex, parseTypst, type Outline, type ParsedFile,
} from "./latex/outline";
import type { FileNode } from "./types";

/** How long typing has to pause before the outline is rebuilt. Short enough to feel live. */
const DEBOUNCE_MS = 150;

const EMPTY: Outline = { entries: [], files: [], pending: [], marks: [] };

export const outline = $state({
  data: EMPTY as Outline,
  /** The file the outline starts from (main document, or the open file if the main one doesn't include it). */
  root: null as string | null,
  /** Index into `data.entries` of the heading the cursor is in, or -1. */
  current: -1,
  loading: false,
});

/** Parse results by path, reused while the text is the same. */
const parsed = new Map<string, { text: string; mainDir: string; result: ParsedFile }>();
/** Text of included files that aren't open in the editor, read from disk once. */
const disk = new Map<string, string>();
const loading = new Set<string>();

function parse(path: string, text: string, mainDir: string): ParsedFile {
  const hit = parsed.get(path);
  if (hit && hit.text === text && hit.mainDir === mainDir) return hit.result;
  const result = isTypstPath(path) ? parseTypst(text, path) : parseLatex(text, path, mainDir);
  parsed.set(path, { text, mainDir, result });
  return result;
}

function projectFiles(nodes: FileNode[], out = new Set<string>()): Set<string> {
  for (const n of nodes) {
    if (n.isDir) projectFiles(n.children, out);
    else out.add(n.path);
  }
  return out;
}

function isDocument(path: string | null | undefined): path is string {
  return !!path && /\.(tex|ltx|typ)$/i.test(path);
}

function textOf(path: string): string | null {
  if (ws.tabs.some((t) => t.path === path && t.kind === "text")) {
    const t = ws.editor?.text(path);
    if (t != null) return t;
  }
  return disk.get(path) ?? null;
}

function build(from: string, files: Set<string>): Outline {
  return buildOutline(from, { text: textOf, exists: (p) => files.has(p) && isTextFile(p), parse });
}

/** Rebuilds the outline now. */
export function refreshOutline() {
  const p = ws.project;
  if (!p) {
    outline.data = EMPTY;
    outline.root = null;
    outline.current = -1;
    return;
  }
  const files = projectFiles(p.tree);
  const main = ws.mainFile;
  const active = ws.active;
  let root = isDocument(main) ? main : null;
  let data = root ? build(root, files) : EMPTY;
  // A document the main file doesn't include (or no main file): its own outline.
  if (isDocument(active) && !data.files.includes(active) && !data.pending.includes(active)) {
    root = active;
    data = build(active, files);
  }
  outline.data = data;
  outline.root = root;
  updateCurrent();
  void loadPending(data.pending);
}

async function loadPending(paths: string[]) {
  const p = ws.project;
  const todo = paths.filter((path) => !loading.has(path) && !disk.has(path));
  if (!p || todo.length === 0) {
    outline.loading = loading.size > 0;
    return;
  }
  outline.loading = true;
  await Promise.all(
    todo.map(async (path) => {
      loading.add(path);
      try {
        disk.set(path, toEditorText(await api.readFile(p.root, path)));
      } catch {
        disk.set(path, ""); // unreadable: shows nothing, but doesn't stall the outline
      } finally {
        loading.delete(path);
      }
    }),
  );
  if (ws.project !== p) return;
  outline.loading = loading.size > 0;
  refreshOutline();
}

function updateCurrent() {
  const c = ws.cursor;
  outline.current = c ? currentIndex(outline.data, c.path, c.line) : -1;
}

let timer: ReturnType<typeof setTimeout> | undefined;

/**
 * Keeps the outline current while `active()` is true (the panel is visible).
 * Call from a component; returns nothing, cleans up with the component.
 */
export function trackOutline(active: () => boolean) {
  // Project, main file, open file or files on disk changed: drop what was read from disk and rebuild.
  $effect(() => {
    void [ws.project?.root, ws.project?.tree, ws.fsVersion];
    untrack(() => {
      disk.clear();
      parsed.clear();
    });
  });
  $effect(() => {
    if (!active()) return;
    void [ws.project?.tree, ws.fsVersion, ws.mainFile, ws.active, ws.tabs.length];
    untrack(refreshOutline);
  });
  // Typing: rebuild after a short pause (only the edited file is parsed again).
  $effect(() => {
    if (!active()) return;
    void ws.editVersion;
    clearTimeout(timer);
    timer = setTimeout(refreshOutline, DEBOUNCE_MS);
    return () => clearTimeout(timer);
  });
  $effect(() => {
    if (!active()) return;
    void ws.cursor;
    untrack(updateCurrent);
  });
}
