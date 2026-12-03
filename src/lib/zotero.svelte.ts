// Zotero in the editor: the citation picker, live search in `\cite{` / `@`
// completion, and adding cited entries to the project's .bib file. Talks to
// Zotero through the backend (src-tauri/src/core/zotero*.rs).

import { api, isTauri, openUrl, toAppError } from "./api";
import { ws } from "./workspace.svelte";
import { settings } from "./settings.svelte";
import { toast, toastError, dismiss } from "./toasts.svelte";
import { LINKS } from "./about";
import { formatCitation, missingKeys } from "./latex/zoteroCite";
import { appendEntries, bibHint, bibResources, chooseBib, usesBiblatex } from "./latex/bibFile";
import type { FileNode, ZoteroAccount, ZoteroFound } from "./types";

export const zotero = $state({
  /** Zotero's citation picker is open (waiting for the user there). */
  picking: false,
  /** Entries are being added to a .bib file. */
  adding: false,
  /** The connected zotero.org account (online library), if any. */
  account: null as ZoteroAccount | null,
});

/** Where the key for the online library is made (read-only, no groups). */
export const NEW_KEY_URL = "https://www.zotero.org/settings/keys/new?name=KernTeX&library_access=1&notes_access=0&write_access=0&all_groups=none";

export async function loadZoteroAccount() {
  zotero.account = await api.zoteroWebAccount().catch(() => null);
}

/** Checks the key with zotero.org and keeps it; throws an AppError if it doesn't work. */
export async function connectZoteroWeb(apiKey: string) {
  zotero.account = await api.zoteroWebConnect(apiKey);
  quietUntil = 0;
}

export async function disconnectZoteroWeb() {
  await api.zoteroWebDisconnect();
  zotero.account = null;
}

/** Can citations be looked up at all here (desktop: local Zotero; anywhere: the online library)? */
export function zoteroReachable(desktop: boolean): boolean {
  return desktop || zotero.account != null;
}

const isTypstPath = (path: string | null) => /\.typ$/i.test(path ?? "");
const howTo = { label: "How to", run: () => openUrl(LINKS.zotero) };

// ---------- Live search ----------

/** After a failed search (Zotero not running …), don't ask again for a while. */
let quietUntil = 0;

/** Zotero items matching `query`, for the completion list. Never throws. */
export async function searchZotero(query: string): Promise<ZoteroFound[]> {
  if (!settings.zoteroSearch || query.trim().length < 3 || Date.now() < quietUntil) return [];
  try {
    return await api.zoteroSearch(query.trim());
  } catch {
    quietUntil = Date.now() + 30_000;
    return [];
  }
}

/** A completion from Zotero was taken: make sure the entry is in the .bib. */
export function citedFromCompletion(found: ZoteroFound) {
  if (!settings.zoteroAutoBib || ws.refs.citations.some((c) => c.key === found.key)) return;
  void addToBib([found]);
}

// ---------- The .bib file ----------

function bibFiles(nodes: FileNode[], out: string[] = []): string[] {
  for (const n of nodes) {
    if (n.isDir) bibFiles(n.children, out);
    else if (/\.bib$/i.test(n.name) && !n.generated) out.push(n.path);
  }
  return out;
}

async function mainText(): Promise<string> {
  const p = ws.project;
  const main = ws.mainFile;
  if (!p || !main) return "";
  return ws.editor?.text(main) ?? (await api.readFile(p.root, main).catch(() => ""));
}

let queue: Promise<void> = Promise.resolve();

/**
 * Adds `found` to the project's .bib file (see `chooseBib`), as Better BibTeX
 * exports them, as one undoable edit that is saved right away. Entries already
 * in a .bib file are skipped. Runs one at a time.
 */
export function addToBib(found: ZoteroFound[]): Promise<void> {
  queue = queue.then(() => add(found)).catch(() => {});
  return queue;
}

async function add(found: ZoteroFound[]) {
  const p = ws.project;
  if (!p || found.length === 0) return;
  zotero.adding = true;
  try {
    await ws.loadRefs();
    const have = new Set(ws.refs.citations.map((c) => c.key));
    const wanted = found.filter((f, i) => !have.has(f.key) && found.findIndex((g) => g.key === f.key) === i);
    if (wanted.length === 0) return;
    const main = ws.mainFile;
    const text = await mainText();
    const typst = isTypstPath(main);
    // Typst reads either; BibLaTeX keeps more of what Zotero knows.
    const biblatex = typst || usesBiblatex(text);
    const target = chooseBib(main ? bibResources(text, main) : [], bibFiles(p.tree), main);
    const entries = await api.zoteroExport(wanted.map((f) => ({ key: f.key, library: f.library, item: f.item })), biblatex);
    if (!entries.trim()) return;
    if (!target.exists) {
      await api.createFile(p.root, target.path);
      await ws.refreshTree();
    }
    await ws.openInBackground(target.path);
    const current = ws.editor?.text(target.path);
    if (current == null) throw { source: "app", title: `Couldn't open “${target.path}” in the editor`, detail: null, hint: "Open the file once, then try again." };
    const next = appendEntries(current, entries);
    if (!ws.editor?.applyText(target.path, next)) ws.editor?.open(target.path, next);
    ws.onEdit(target.path, next);
    await ws.saveFile(target.path);
    await ws.loadRefs();
    const keys = wanted.map((f) => f.key);
    const what = keys.length === 1 ? `“${keys[0]}”` : `${keys.length} references`;
    if (target.referenced) {
      toast({ kind: "success", source: "Zotero", title: `Added ${what} to ${target.path}`, body: "Undo in that file (Ctrl+Z) to take it out again.", action: { label: "Show", run: () => ws.openFile(target.path) } });
    } else {
      const line = bibHint(target.path, main, typst, biblatex);
      toast(
        {
          kind: "warning",
          source: "Zotero",
          title: `Added ${what} to ${target.path} — but the document doesn't use that file yet`,
          body: `Add ${line} to ${typst ? "the document where the bibliography should appear" : "the preamble of the main file"}.`,
          action: { label: "Show", run: () => ws.openFile(target.path) },
        },
        15000,
      );
    }
  } catch (e) {
    toastError(toAppError(e));
  } finally {
    zotero.adding = false;
  }
}

/** Keys cited somewhere in the project that no .bib file has: look them up in Zotero and add them. */
export async function addMissingCited() {
  if (!ws.project) return;
  await ws.loadRefs();
  const missing = missingKeys(ws.refs.cited.map((citationKey) => ({ citationKey })), ws.refs.citations.map((c) => c.key));
  if (missing.length === 0) {
    toast({ kind: "success", source: "Zotero", title: "Every cited reference is in a .bib file" });
    return;
  }
  let found: ZoteroFound[];
  try {
    found = await api.zoteroResolve(missing);
  } catch (e) {
    const err = toAppError(e);
    toastError(err, err.source === "zotero" ? howTo : undefined);
    return;
  }
  const unknown = missing.filter((k) => !found.some((f) => f.key === k));
  if (unknown.length > 0) {
    toast(
      {
        kind: "warning",
        source: "Zotero",
        title: unknown.length === 1 ? `Zotero doesn't know “${unknown[0]}”` : `Zotero doesn't know ${unknown.length} cited keys`,
        body: `${unknown.join(", ")}\n\nCheck the spelling, or add the reference to Zotero first.`,
      },
      12000,
    );
  }
  await addToBib(found);
}

// ---------- The picker ----------

/**
 * Opens Zotero's citation picker (Better BibTeX) and inserts the picked
 * references at the cursor: `\cite{…}` in LaTeX, `@key` in Typst. Picked
 * entries the project's .bib files lack are added (or reported).
 */
export async function citeFromZotero() {
  const path = ws.active;
  if (!path || !ws.editor || zotero.picking || ws.tabs.find((t) => t.path === path)?.kind !== "text") return;
  zotero.picking = true;
  const waiting = toast(
    { kind: "info", source: "Zotero", title: "Pick references in Zotero …", body: "Zotero's citation picker is open: search, press Enter to insert, Esc to cancel." },
    0,
  );
  try {
    const picks = await api.zoteroPick();
    dismiss(waiting);
    if (picks.length === 0 || !ws.tabs.some((t) => t.path === path)) return;
    if (ws.active !== path) {
      ws.activate(path);
      await Promise.resolve();
    }
    const editor = ws.editor;
    if (!editor) return;
    editor.insertInline(formatCitation(picks, { typst: isTypstPath(path), ...editor.cursorContext() }));
    if (isTauri) import("@tauri-apps/api/window").then((w) => w.getCurrentWindow().setFocus()).catch(() => {});
    // Zotero may have just added the entry to an auto-exported .bib: look again first.
    await ws.loadRefs();
    const missing = missingKeys(picks, ws.refs.citations.map((c) => c.key));
    if (missing.length === 0) return;
    if (settings.zoteroAutoBib) {
      const found = await api.zoteroResolve(missing);
      await addToBib(found);
      return;
    }
    toast(
      {
        kind: "warning",
        source: "Zotero",
        title: missing.length === 1 ? `“${missing[0]}” isn't in a .bib file of this project` : `${missing.length} references aren't in a .bib file of this project`,
        body: `${missing.length > 1 ? missing.join(", ") + "\n\n" : ""}The citation won't resolve until it is. Turn on “Add cited references to the .bib” in Settings → Zotero, or export your library with Better BibTeX into this project.`,
        action: howTo,
      },
      12000,
    );
  } catch (e) {
    dismiss(waiting);
    const err = toAppError(e);
    toastError(err, err.source === "zotero" && /Better BibTeX/.test(err.title) ? howTo : undefined);
  } finally {
    zotero.picking = false;
  }
}
