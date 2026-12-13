// The open project: files, tabs, compile state, diagnostics. UI components
// read this state and call its methods; all backend access goes through `api`.

import { noteGoodBuild } from "./rating";
import { platform } from "./platform.svelte";
import { pickDeviceFiles, fileBase64, saveFileAs, shareFile } from "./device";
import { api, joinPath, parentDir, pickFiles, pickFolder, pickSavePath, pickZip, confirmDialog, toAppError } from "./api";
import { settings, addRecent, removeRecent } from "./settings.svelte";
import { toast, toastError } from "./toasts.svelte";
import { usepackageInsertPos, preambleIncludes, packageLoads } from "./latex/packages";
import { dirOf } from "./latex/outline";
import { setRulePos } from "./math/typst";
import { parseMacros, katexMacros, type Macro } from "./math/macros";
import { mergeDownloads } from "./downloads";
import { applyEdits } from "./textEdits";
import type { EditorController } from "./latex/editor";
import type {
  CompileResult, Diagnostic, EngineStatus, FileNode, FsChange, ProjectInfo, ProjectRefs, ProjectSettings, Progress, Template, TexFlavor, Engine,
  PdfSpot, AppError, Fix, TextEdit, DownloadProgress,
} from "./types";

export interface Tab {
  path: string;
  /** "preview" = image or PDF figure, shown read-only. */
  kind: "text" | "preview";
  /** Text as last saved to disk, with `\n` line breaks like the editor. */
  saved: string;
  /** The file's line ending on disk, kept when saving. */
  eol?: Eol;
  /** `contentTag` of the bytes on disk as last loaded or saved. */
  diskTag?: string;
  dirty: boolean;
  /** The file changed on disk while there were unsaved edits: KernTeX won't save until the user picks a version. */
  conflict?: Conflict | null;
}

/** `disk`: the text now on disk (`\n` line breaks); null if the file was deleted. */
export type Conflict = { disk: string | null; raw?: string };

export type Eol = "\n" | "\r\n";

/** The editor holds `\n` only: a file written with Windows line endings (CRLF) is read as `\n` … */
export function toEditorText(raw: string): string {
  return raw.includes("\r") ? raw.replace(/\r\n?/g, "\n") : raw;
}

/** … and gets them back when saved, so Git doesn't see every line changed. */
export function lineEnding(raw: string): Eol {
  return raw.includes("\r\n") ? "\r\n" : "\n";
}

export function toDiskText(text: string, eol: Eol = "\n"): string {
  return eol === "\r\n" ? text.replace(/\n/g, "\r\n") : text;
}

/** A text tab for `raw`, the file's content on disk. */
function textTab(path: string, raw: string): Tab {
  return { path, kind: "text", saved: toEditorText(raw), eol: lineEnding(raw), diskTag: contentTag(raw), dirty: false };
}

/** The tab now matches `raw` on disk. */
function setSaved(tab: Tab, raw: string) {
  tab.saved = toEditorText(raw);
  tab.eol = lineEnding(raw);
  tab.diskTag = contentTag(raw);
}

/** Same fingerprint as `project::content_tag` in Rust: UTF-8 byte length + FNV-1a (32 bit). */
export function contentTag(text: string): string {
  const bytes = new TextEncoder().encode(text);
  let h = 0x811c9dc5;
  for (const b of bytes) {
    h ^= b;
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return `${bytes.length}-${h.toString(16).padStart(8, "0")}`;
}

function filePaths(nodes: FileNode[], out = new Set<string>()): Set<string> {
  for (const n of nodes) {
    if (n.isDir) filePaths(n.children, out);
    else out.add(n.path);
  }
  return out;
}

export type CompileStatus =
  | { state: "idle" }
  | { state: "running"; stage: string; detail: string | null; startedAt: number; firstRun: boolean; lastChangeAt: number; downloads: DownloadProgress | null }
  | { state: "done"; result: CompileResult };

/** Builds faster than this keep compiling on every autosave (setting "fast"). */
const FAST_BUILD_MS = 5000;
const TEXT_EXT = /\.(tex|typ|bib|sty|cls|txt|md|bbx|cbx|dtx|ins|ltx|cfg|def|bst|latexmkrc|tikz|csv|dat|json|yaml|yml|lua|py|r|m|gitignore)$/i;

const PREVIEW_EXT = /\.(png|jpe?g|gif|svg|webp|bmp|pdf)$/i;

export function isPreviewable(path: string) {
  return PREVIEW_EXT.test(path);
}

export function isImage(path: string) {
  return /\.(png|jpe?g|gif|svg|webp|bmp|pdf|eps)$/i.test(path);
}

export function isTextFile(path: string) {
  const name = path.split("/").pop() ?? path;
  return TEXT_EXT.test(name) || name === "latexmkrc" || name === ".latexmkrc" || !name.includes(".");
}

class Workspace {
  project: ProjectInfo | null = $state(null);
  tabs: Tab[] = $state([]);
  active: string | null = $state(null);
  refs: ProjectRefs = $state({ labels: [], citations: [], cited: [] });
  status: CompileStatus = $state({ state: "idle" });
  diagnostics: Diagnostic[] = $state([]);
  log = $state("");
  /** Bumped whenever a new PDF is available. */
  pdfVersion = $state(0);
  /** "Show in PDF": the PDF view scrolls to `spot` and highlights it (`n` makes repeats count). */
  pdfSync: { spot: PdfSpot; n: number } | null = $state(null);
  engines: EngineStatus | null = $state(null);
  busy: string | null = $state(null);
  /** Bumped after KernTeX writes to the project folder (the Git panel refreshes on it). */
  fsVersion = $state(0);
  editor: EditorController | null = null;
  /** Most recent text tab: where "Insert figure" goes. */
  lastTextTab: string | null = null;
  /** Tab whose conflict is shown side by side (compare dialog). */
  comparing: string | null = $state(null);
  /** Bumped on every edit in the editor (the outline and the project search follow it). */
  editVersion = $state(0);
  /** File and 1-based line of the editor's cursor. */
  cursor: { path: string; line: number } | null = $state(null);

  #pendingCompile = false;
  /** Duration of the last successful and of the last finished build (ms), for auto-compile. */
  #lastOkBuildMs: number | null = null;
  #lastBuildMs: number | null = null;
  #toldAutoCompilePaused = false;
  #autosaveTimer: ReturnType<typeof setTimeout> | undefined;
  #unlisten: (() => void) | null = null;
  #unlistenFs: (() => void) | null = null;
  /** Saves in flight: watcher events for them are checked again once the save is done. */
  #saving = new Set<string>();
  /** Last save queued per file (see `saveFile`). */
  #saveQueue = new Map<string, Promise<boolean>>();
  #recheck = new Set<string>();
  /** True while the editor takes over a version from disk (no autosave for that). */
  #applyingDisk = false;

  get mainFile(): string | null {
    return this.project?.settings.mainFile ?? this.project?.mainFile ?? null;
  }

  get engine(): Engine {
    // Android has only the built-in Tectonic (a project may name latexmk from the desktop).
    if (platform.mobile) return "tectonic";
    return this.project?.settings.engine ?? (this.project?.hints.hasLatexmkrc ? "latexmk" : settings.engine);
  }

  get flavor(): TexFlavor {
    return this.project?.settings.flavor ?? this.project?.hints.flavor ?? settings.flavor;
  }

  /** Whether the user allowed shell escape for this project on this computer. */
  get shellEscapeAllowed(): boolean {
    return this.project != null && settings.shellEscapeProjects.includes(this.project.root);
  }

  /** Lets this project's documents run programs when compiled with latexmk, after a warning.
   *  Resolves with whether it is allowed now. */
  async allowShellEscape(): Promise<boolean> {
    const p = this.project;
    if (!p) return false;
    if (this.shellEscapeAllowed) return true;
    const ok = await confirmDialog(
      `Allow shell escape for “${p.name}”?\n\n` +
        "Documents in this project may then run any program on this computer while they compile, with your rights: read, change or delete your files, or install software. " +
        "Packages like minted need it to run Pygments.\n\n" +
        "Only allow it for documents you wrote or trust, including files you add later and changes an AI assistant makes. " +
        "It applies to latexmk only (Tectonic never runs programs) and only on this computer. You can turn it off in Settings → This project.",
      "Allow shell escape",
      { ok: "Allow shell escape", cancel: "Cancel" },
    );
    if (!ok || this.project !== p) return false;
    settings.shellEscapeProjects = [...settings.shellEscapeProjects.filter((r) => r !== p.root), p.root];
    return true;
  }

  /** Asked once per project: latexmk runs the project's latexmkrc as a program
   *  (Perl) on every compile, with or without shell escape. A downloaded or
   *  cloned project must not get that without the user knowing. */
  #latexmkrcQuestion: Promise<boolean> | null = null;
  #latexmkrcDeclined: string | null = null;

  async #latexmkrcTrusted(): Promise<boolean> {
    const p = this.project;
    if (!p || this.engine !== "latexmk" || !p.hints.hasLatexmkrc || settings.latexmkrcProjects.includes(p.root)) return true;
    if (this.#latexmkrcDeclined === p.root) return false;
    this.#latexmkrcQuestion ??= confirmDialog(
      `Run the latexmkrc of “${p.name}”?\n\n` +
        "This project has a latexmkrc file. latexmk runs it as a program every time it compiles — with your rights, whether shell escape is on or not. " +
        "It can read, change or delete your files.\n\n" +
        "Only allow it for projects you wrote or trust. Otherwise compile with Tectonic (Settings → This project → Engine), which ignores latexmkrc.",
      "latexmkrc",
      { ok: "Allow and compile", cancel: "Don't compile" },
    ).finally(() => (this.#latexmkrcQuestion = null));
    const ok = await this.#latexmkrcQuestion;
    if (this.project !== p) return false;
    if (ok) {
      if (!settings.latexmkrcProjects.includes(p.root)) settings.latexmkrcProjects = [...settings.latexmkrcProjects, p.root];
      return true;
    }
    this.#latexmkrcDeclined = p.root;
    toast({ kind: "info", source: "KernTeX", title: "Not compiled", body: "The project's latexmkrc wasn't allowed. Choose Tectonic in Settings → This project → Engine, or reopen the project to be asked again." });
    return false;
  }

  disallowShellEscape() {
    const root = this.project?.root;
    if (root) settings.shellEscapeProjects = settings.shellEscapeProjects.filter((r) => r !== root);
  }

  get dirtyCount() {
    return this.tabs.filter((t) => t.dirty).length;
  }

  async init() {
    this.#unlisten = await api.onProgress((p: Progress) => {
      if (this.status.state === "running") {
        const downloads = mergeDownloads(this.status.downloads, p.downloads);
        const changed = p.stage !== this.status.stage || p.detail !== this.status.detail || downloads?.bytes !== this.status.downloads?.bytes;
        this.status = { ...this.status, stage: p.stage, detail: p.detail, downloads, lastChangeAt: changed ? performance.now() : this.status.lastChangeAt };
      }
    });
    this.#unlistenFs = await api.onFsChanged((e) => {
      if (e.root === this.project?.root) this.onDiskChange(e.changes);
    });
    api.detectEngines().then((e) => (this.engines = e)).catch(() => {});
  }

  dispose() {
    this.#unlisten?.();
    this.#unlistenFs?.();
  }

  #watch(root: string) {
    api.watchProject(root).catch((e) => {
      // Not fatal: saving still checks for outside changes.
      const err = toAppError(e);
      toast({ kind: "warning", source: "File system", title: err.title, body: err.hint }, 10000);
    });
  }

  // ---------- Projects ----------

  async openProject(root: string, opts: { compile?: boolean } = {}) {
    if (this.project && !(await this.confirmDiscard())) return;
    this.busy = "Opening project…";
    try {
      const info = await api.openProject(root);
      this.closeAllTabs();
      this.project = info;
      this.#watch(info.root);
      this.#lastOkBuildMs = this.#lastBuildMs = null;
      this.#toldAutoCompilePaused = false;
      this.#latexmkrcDeclined = null;
      this.diagnostics = [];
      this.log = "";
      this.status = { state: "idle" };
      addRecent(info.root, info.name);
      await this.loadRefs();
      const main = this.mainFile;
      if (main) await this.openFile(main);
      else toast({ kind: "info", source: "KernTeX", title: "No main file found", body: "Right-click your root .tex file in the file tree and choose “Set as main file”." });
      this.pdfVersion++;
      if (opts.compile !== false && main) this.compile();
    } catch (e) {
      const err = toAppError(e);
      toastError(err);
      if (err.source === "fileSystem") removeRecent(root);
    } finally {
      this.busy = null;
    }
  }

  async closeProject() {
    if (!(await this.confirmDiscard())) return;
    this.closeAllTabs();
    this.project = null;
    api.unwatchProject().catch(() => {});
    this.diagnostics = [];
    this.status = { state: "idle" };
  }

  async openFolderDialog() {
    const dir = await pickFolder("Open a LaTeX project folder");
    if (dir) await this.openProject(dir);
  }

  /** True when the main file is a Typst document (compiled by the built-in Typst). */
  get isTypst(): boolean {
    return /\.typ$/i.test(this.mainFile ?? "");
  }

  async openWelcome(fresh = false, kind: "latex" | "typst" = "latex") {
    try {
      this.busy = "Preparing example project…";
      const root = kind === "typst" ? await api.typstWelcomeProject(fresh) : await api.welcomeProject(fresh);
      settings.welcomed = true;
      await this.openProject(root);
      // On Android the project is in the app's list; its folder means nothing to the user.
      if (!platform.mobile) toast({ kind: "info", source: "KernTeX", title: "Example project", body: `Saved in ${root}` }, 6000);
    } catch (e) {
      toastError(toAppError(e));
    } finally {
      this.busy = null;
    }
  }

  /** Where new projects go unless the user picks another folder: next to the last project, else Documents (Android: the app's projects folder). */
  defaultProjectsDir(): string {
    if (platform.mobile) return platform.projectsDir;
    return settings.recent[0] ? parentDir(settings.recent[0].root) : platform.projectsDir;
  }

  async createProject(parent: string, name: string, template: Template) {
    try {
      const root = await api.newProject(parent, name, template);
      await this.openProject(root);
      return true;
    } catch (e) {
      toastError(toAppError(e));
      return false;
    }
  }

  async importZip(zipPath?: string) {
    if (platform.mobile && !zipPath) return this.importZipFromDevice();
    const zip = zipPath ?? (await pickZip());
    if (!zip) return;
    const dest = await pickFolder("Where should the project be extracted?") ;
    if (!dest) return;
    try {
      this.busy = "Importing ZIP…";
      const root = await api.importZip(zip, dest);
      toast({ kind: "success", source: "ZIP", title: "Project imported", body: root });
      await this.openProject(root);
    } catch (e) {
      toastError(toAppError(e));
    } finally {
      this.busy = null;
    }
  }

  /** Android: a ZIP another app handed over ("Open with" / "Share") becomes a new project. */
  async importZipFromPath(zip: string) {
    try {
      this.busy = "Importing ZIP…";
      const root = await api.importZip(zip, platform.projectsDir);
      toast({ kind: "success", source: "ZIP", title: "Project imported", body: zip.split("/").pop() ?? null });
      await this.openProject(root);
    } catch (e) {
      toastError(toAppError(e));
    } finally {
      this.busy = null;
    }
  }

  /** Android: pick a ZIP (e.g. an Overleaf download) and import it as a new project. */
  async importZipFromDevice() {
    const [file] = await pickDeviceFiles({ accept: ".zip,application/zip" });
    if (!file) return;
    try {
      this.busy = "Importing ZIP…";
      const root = await api.uploadZip(file.name, await fileBase64(file));
      toast({ kind: "success", source: "ZIP", title: "Project imported", body: file.name });
      await this.openProject(root);
    } catch (e) {
      toastError(toAppError(e));
    } finally {
      this.busy = null;
    }
  }

  /**
   * Android: exports into the app's cache, then either opens the share sheet
   * or lets the user choose where to save it.
   */
  async exportToDevice(kind: "pdf" | "zip" | "clean-zip", how: "save" | "share") {
    const p = this.project;
    if (!p) return;
    await this.saveAll();
    try {
      const path = await api.exportForShare(p.root, this.mainFile, kind);
      const what = kind === "pdf" ? "PDF" : "ZIP";
      if (how === "share") {
        if (!shareFile(path, `Share ${what}`)) throw { source: "app", title: `Couldn't share the ${what}`, detail: null, hint: "Try “Save to device” instead." };
        return;
      }
      const r = await saveFileAs(path);
      if (r.ok) toast({ kind: "success", source: "KernTeX", title: `${what} saved`, body: path.split("/").pop() ?? null });
      else if (r.error) throw { source: "fileSystem", title: `Couldn't save the ${what}`, detail: r.error, hint: "Choose another folder and try again." };
    } catch (e) {
      toastError(toAppError(e));
    }
  }

  async exportZip(clean: boolean) {
    const p = this.project;
    if (!p) return;
    if (platform.mobile) return this.exportToDevice(clean ? "clean-zip" : "zip", "save");
    await this.saveAll();
    const dest = await pickSavePath(clean ? "Export clean ZIP" : "Export project as ZIP", joinPath(parentDir(p.root), `${p.name}${clean ? "-clean" : ""}.zip`), "zip", "ZIP archive");
    if (!dest) return;
    try {
      const n = await api.exportZip(p.root, dest, clean);
      toast({ kind: "success", source: "ZIP", title: `Exported ${n} ${n === 1 ? "file" : "files"}`, body: dest });
    } catch (e) {
      toastError(toAppError(e));
    }
  }

  async exportPdf() {
    const p = this.project;
    const main = this.mainFile;
    if (!p || !main) return;
    if (platform.mobile) return this.exportToDevice("pdf", "save");
    const stem = main.split("/").pop()!.replace(/\.tex$/i, "");
    const dest = await pickSavePath("Export PDF", joinPath(parentDir(p.root), `${stem}.pdf`), "pdf", "PDF document");
    if (!dest) return;
    try {
      await api.exportPdf(p.root, main, dest);
      toast({ kind: "success", source: "KernTeX", title: "PDF exported", body: dest });
    } catch (e) {
      toastError(toAppError(e));
    }
  }

  async updateProjectSettings(patch: Partial<ProjectSettings>) {
    const p = this.project;
    if (!p) return;
    const next = { ...p.settings, ...patch };
    try {
      await api.saveProjectSettings(p.root, next);
      p.settings = next;
    } catch (e) {
      toastError(toAppError(e));
    }
  }

  async setMainFile(path: string) {
    await this.updateProjectSettings({ mainFile: path });
    toast({ kind: "success", source: "KernTeX", title: `Main file: ${path}` });
    this.compile();
  }

  async refreshTree() {
    const p = this.project;
    if (!p) return;
    try {
      p.tree = await api.readTree(p.root);
      this.fsVersion++;
    } catch (e) {
      toastError(toAppError(e));
    }
  }

  /** After files changed on disk (Git pull, merge abort): update the tree and open tabs. */
  async reloadFromDisk() {
    const p = this.project;
    if (!p) return;
    await this.refreshTree();
    const onDisk = filePaths(p.tree);
    await this.#syncTabs(this.tabs.filter((t) => t.kind === "text").map((t) => ({ tab: t, exists: onDisk.has(t.path) })));
  }

  /** Watcher batch (`fs://changed`): files changed outside KernTeX. */
  async onDiskChange(changes: FsChange[]) {
    const p = this.project;
    if (!p || changes.length === 0) return;
    for (const c of changes) this.#incDisk.delete(c.path);
    // Refresh the tree only when files appeared or disappeared, not on every save.
    const known = filePaths(p.tree);
    const dirs = new Set<string>();
    const walk = (ns: FileNode[]) => ns.forEach((n) => n.isDir && (dirs.add(n.path), walk(n.children)));
    walk(p.tree);
    if (changes.some((c) => c.exists !== (known.has(c.path) || dirs.has(c.path)))) await this.refreshTree();
    else this.fsVersion++;
    const hits: { tab: Tab; exists: boolean }[] = [];
    for (const t of this.tabs) {
      if (t.kind !== "text") continue;
      // A deleted folder only reports itself, not the files inside.
      const c = changes.find((c) => c.path === t.path) ?? changes.find((c) => !c.exists && t.path.startsWith(c.path + "/"));
      if (!c) continue;
      if (this.#saving.has(t.path)) this.#recheck.add(t.path);
      else hits.push({ tab: t, exists: c.exists });
    }
    await this.#syncTabs(hits);
  }

  /**
   * Brings open tabs in line with the disk. Unchanged tabs reload silently
   * (cursor and scroll stay); tabs with unsaved edits get a conflict instead,
   * so nothing is overwritten without asking.
   */
  async #syncTabs(items: { tab: Tab; exists: boolean }[]) {
    const p = this.project;
    if (!p || items.length === 0) return;
    let reloaded = false;
    let reopened = false;
    const conflicts: string[] = [];
    for (const { tab: t, exists } of items) {
      let raw: string | null = null;
      if (exists) {
        try {
          raw = await api.readFile(p.root, t.path);
        } catch {
          continue; // e.g. locked mid-write; the next event brings it
        }
      }
      if (!this.tabs.includes(t)) continue;
      const disk = raw == null ? null : toEditorText(raw);
      if (raw != null && disk === t.saved) {
        // Our own save, or the outside change was undone (or only the line endings changed).
        t.eol = lineEnding(raw);
        t.diskTag = contentTag(raw);
        if (t.conflict) t.conflict = null;
        continue;
      }
      if (t.dirty || t.conflict) {
        if (t.conflict?.disk !== disk) {
          t.conflict = { disk, raw: raw ?? undefined };
          conflicts.push(t.path);
        }
        continue;
      }
      if (disk == null) {
        // Deleted outside (e.g. checkout of a branch without it), nothing unsaved: close it.
        this.tabs.splice(this.tabs.indexOf(t), 1);
        this.editor?.close(t.path);
        if (this.active === t.path) this.active = null;
        toast({ kind: "info", source: "File system", title: `“${t.path}” was deleted outside KernTeX`, body: "Its tab was closed." });
        continue;
      }
      setSaved(t, raw!);
      if (!this.#applyDisk(t.path, t.saved)) reopened = true;
      t.dirty = false;
      reloaded = true;
    }
    if (!this.active && this.tabs[0]) this.activate(this.tabs[0].path);
    else if (reopened) {
      const show = this.tabs.find((t) => t.path === this.active)?.kind === "text" ? this.active : this.lastTextTab;
      if (show && this.tabs.some((t) => t.path === show)) this.editor?.open(show, "");
    }
    if (reloaded) this.loadRefs();
    if (conflicts.length) this.#toastConflict(conflicts[0], conflicts.length);
  }

  #toastConflict(path: string, count = 1) {
    const deleted = this.tabs.find((t) => t.path === path)?.conflict?.disk === null;
    toast(
      {
        kind: "warning",
        source: "File system",
        title: count > 1 ? `${count} open files were changed outside KernTeX` : `“${path}” was ${deleted ? "deleted" : "changed"} outside KernTeX`,
        body: "You have unsaved edits, so KernTeX won't save over the other version. Choose which one to keep.",
        action: { label: "Show", run: () => this.openFile(path) },
      },
      10000,
    );
  }

  /** Puts `text` into the editor as one undoable step (cursor and scroll stay). False if the tab had to be recreated. */
  #applyDisk(path: string, text: string): boolean {
    if (!this.editor) return true;
    this.#applyingDisk = true;
    try {
      if (this.editor.applyText(path, text)) return true;
      this.editor.open(path, text);
      return false;
    } finally {
      this.#applyingDisk = false;
    }
  }

  /** Conflict: save the editor's text over the version on disk. */
  async keepMine(path: string) {
    const tab = this.tabs.find((t) => t.path === path);
    if (!tab?.conflict) return;
    tab.conflict = null;
    tab.dirty = true;
    if (!(await this.saveFile(path, { force: true }))) return;
    this.loadRefs();
  }

  /** Conflict: drop the unsaved edits and show the version on disk (closes the tab if it was deleted). */
  async loadTheirs(path: string) {
    const tab = this.tabs.find((t) => t.path === path);
    if (!tab?.conflict) return;
    const disk = tab.conflict.disk;
    if (disk == null) {
      tab.conflict = null;
      tab.dirty = false;
      await this.closeTab(path);
      return;
    }
    setSaved(tab, tab.conflict.raw ?? disk);
    tab.conflict = null;
    this.#applyDisk(path, tab.saved);
    tab.dirty = false;
    this.loadRefs();
  }

  async loadRefs() {
    const p = this.project;
    if (!p) return;
    try {
      this.refs = await api.scanRefs(p.root);
    } catch {
      /* completion just won't know labels */
    }
  }

  // ---------- Files & tabs ----------

  async openFile(path: string, line?: number, column?: number, endColumn?: number) {
    const p = this.project;
    if (!p) return;
    if (isPreviewable(path)) {
      if (!this.tabs.some((t) => t.path === path)) this.tabs.push({ path, kind: "preview", saved: "", dirty: false });
      this.active = path;
      return;
    }
    if (!isTextFile(path)) {
      toast({ kind: "info", source: "KernTeX", title: `“${path.split("/").pop()}” can't be opened here`, body: "KernTeX edits text files and previews images and PDFs. Use “Show in file manager” to open it with another program." });
      return;
    }
    if (!this.tabs.some((t) => t.path === path)) {
      try {
        const raw = await api.readFile(p.root, path);
        // Opened meanwhile (e.g. by an AI assistant's edit): just switch to it.
        if (this.tabs.some((t) => t.path === path)) this.editor?.open(path, "");
        else {
          const tab = textTab(path, raw);
          this.tabs.push(tab);
          this.editor?.open(path, tab.saved);
        }
      } catch (e) {
        toastError(toAppError(e));
        return;
      }
    } else if (this.active !== path) {
      this.editor?.open(path, "");
    }
    this.lastTextTab = path;
    this.active = path;
    if (line) queueMicrotask(() => this.editor?.gotoLine(line, column, endColumn));
  }

  activate(path: string) {
    if (this.active === path) return;
    if (this.tabs.find((t) => t.path === path)?.kind === "text") {
      this.editor?.open(path, "");
      this.lastTextTab = path;
    }
    this.active = path;
  }

  async closeTab(path: string) {
    const tab = this.tabs.find((t) => t.path === path);
    if (!tab) return;
    if (tab.kind === "text" && (tab.dirty || tab.conflict) && !(await this.saveFile(path))) {
      // Keep the tab (and the edits) unless the user agrees to drop them. A file
      // that can't be saved (read-only, locked by another program) must not
      // trap its tab either.
      const why = tab.conflict ? "changed outside KernTeX while you had unsaved edits" : "couldn't be saved";
      if (!(await confirmDialog(`“${path}” ${why}.\n\nClose it anyway? Your unsaved edits will be lost; the version on disk stays.`))) return;
    }
    const i = this.tabs.indexOf(tab);
    if (i < 0) return;
    this.tabs.splice(i, 1);
    this.editor?.close(path);
    if (this.active === path) {
      const next = this.tabs[i] ?? this.tabs[i - 1];
      this.active = null;
      if (next) this.activate(next.path);
    }
  }

  closeAllTabs() {
    for (const t of this.tabs) this.editor?.close(t.path);
    this.tabs = [];
    this.active = null;
  }

  /** Called by the editor on every change. */
  onEdit(path: string, text: string) {
    this.#incDisk.delete(path);
    const tab = this.tabs.find((t) => t.path === path);
    if (!tab) return;
    tab.dirty = text !== tab.saved;
    this.editVersion++;
    if (this.#applyingDisk) return;
    if (settings.autosave && tab.dirty) {
      clearTimeout(this.#autosaveTimer);
      this.#autosaveTimer = setTimeout(() => this.save({ compile: this.#autosaveShouldCompile(), quiet: true }), settings.autosaveDelayMs);
    }
  }

  /** Quick documents compile on every autosave (feels live); long builds only on
   *  Ctrl+S or Compile, so the engine doesn't run all the time. */
  #autosaveShouldCompile(): boolean {
    if (!settings.compileOnSave || settings.autoCompile === "off") return false;
    if (settings.autoCompile === "always") return true;
    const last = this.#lastOkBuildMs ?? this.#lastBuildMs;
    if (last == null || last < FAST_BUILD_MS) return true;
    if (!this.#toldAutoCompilePaused) {
      this.#toldAutoCompilePaused = true;
      toast({
        kind: "info",
        source: "KernTeX",
        title: "Saved without compiling",
        body: `This document takes ${Math.round(last / 1000)} s to build, so autosave doesn't compile it. Press Ctrl+S or Compile to update the PDF (Settings → Compiling).`,
      });
    }
    return false;
  }

  /** `force`: overwrite even if the file changed on disk (conflict → "Keep mine").
   *  Saves of the same file run one after another: a second save started while
   *  one is in flight (autosave + Ctrl+S, Ctrl+S held) would otherwise send the
   *  old fingerprint and mistake the first save for a change made outside. */
  saveFile(path: string, opts: { force?: boolean } = {}): Promise<boolean> {
    const before = this.#saveQueue.get(path) ?? Promise.resolve(true);
    const run = before.catch(() => false).then(() => this.#saveFileNow(path, opts));
    this.#saveQueue.set(path, run);
    const done = () => {
      if (this.#saveQueue.get(path) === run) this.#saveQueue.delete(path);
    };
    run.then(done, done);
    return run;
  }

  async #saveFileNow(path: string, opts: { force?: boolean }): Promise<boolean> {
    const p = this.project;
    const tab = this.tabs.find((t) => t.path === path);
    if (!p || !tab || tab.kind !== "text") return true;
    // Never save over a version changed outside until the user has chosen.
    if (tab.conflict) return false;
    const text = this.editor?.text(path);
    if (text == null || (text === tab.saved && !opts.force)) {
      tab.dirty = false;
      return true;
    }
    this.#saving.add(path);
    try {
      const raw = toDiskText(text, tab.eol);
      await api.writeFile(p.root, path, raw, opts.force ? null : (tab.diskTag ?? contentTag(toDiskText(tab.saved, tab.eol))));
      this.fsVersion++;
      setSaved(tab, raw);
      tab.dirty = this.editor?.text(path) !== text;
      return true;
    } catch (e) {
      const err = toAppError(e);
      if (err.code === "changedOnDisk" || err.code === "deletedOnDisk") {
        // The watcher missed it (or hasn't reported yet): same choice as for a watched change.
        let disk: string | null = null;
        if (err.code === "changedOnDisk") disk = await api.readFile(p.root, path).catch(() => null);
        tab.conflict = { disk };
        this.#toastConflict(path);
      } else {
        toastError(err);
      }
      return false;
    } finally {
      this.#saving.delete(path);
      // A change reported mid-save may be ours or someone else's: compare again now.
      if (this.#recheck.delete(path)) {
        const t = this.tabs.find((t) => t.path === path);
        if (t) void this.#syncTabs([{ tab: t, exists: true }]);
      }
    }
  }

  async saveAll() {
    clearTimeout(this.#autosaveTimer);
    const results = await Promise.all(this.tabs.filter((t) => t.dirty).map((t) => this.saveFile(t.path)));
    return results.every(Boolean);
  }

  /** Ctrl+S: save everything, then compile (if enabled). */
  async save(opts: { compile?: boolean; quiet?: boolean } = {}) {
    const hadChanges = this.dirtyCount > 0;
    const ok = await this.saveAll();
    if (!ok) {
      const c = this.tabs.find((t) => t.conflict);
      if (c && !opts.quiet) this.#toastConflict(c.path);
      return;
    }
    if (hadChanges) this.loadRefs();
    if (opts.compile ?? settings.compileOnSave) this.compile();
    else if (!opts.quiet) toast({ kind: "success", source: "KernTeX", title: "Saved" }, 1500);
  }

  async confirmDiscard(): Promise<boolean> {
    if (this.dirtyCount === 0) return true;
    if (await this.saveAll()) return true;
    // What is still unsaved: changed outside (never saved over without asking),
    // or the save failed (read-only, locked by another program, disk full).
    const names = (tabs: Tab[]) => tabs.map((t) => `“${t.path}”`).join(", ");
    const conflicted = this.tabs.filter((t) => t.conflict);
    const failed = this.tabs.filter((t) => t.dirty && !t.conflict);
    const count = conflicted.length + failed.length;
    if (count === 0) return true;
    const reasons = [
      conflicted.length ? `${names(conflicted)} changed outside KernTeX while you had unsaved edits.` : "",
      failed.length ? `${names(failed)} couldn't be saved.` : "",
    ].filter(Boolean);
    return confirmDialog(
      `${reasons.join("\n")}\n\nClose anyway? Your unsaved edits in ${count === 1 ? "this file" : "these files"} will be lost; the version on disk stays.`,
    );
  }

  async newFile(dir: string, name: string) {
    const p = this.project;
    if (!p) return;
    const path = dir ? `${dir}/${name}` : name;
    try {
      await api.createFile(p.root, path);
      await this.refreshTree();
      await this.openFile(path);
    } catch (e) {
      toastError(toAppError(e));
    }
  }

  async newFolder(dir: string, name: string) {
    const p = this.project;
    if (!p) return;
    try {
      await api.createDir(p.root, dir ? `${dir}/${name}` : name);
      await this.refreshTree();
    } catch (e) {
      toastError(toAppError(e));
    }
  }

  async rename(from: string, newName: string) {
    const p = this.project;
    if (!p || !newName.trim()) return;
    const dir = from.includes("/") ? from.slice(0, from.lastIndexOf("/")) : "";
    const to = dir ? `${dir}/${newName.trim()}` : newName.trim();
    if (to === from) return;
    await this.saveAll();
    try {
      await api.renamePath(p.root, from, to);
      for (const t of this.tabs) {
        if (t.path === from || t.path.startsWith(from + "/")) {
          const np = to + t.path.slice(from.length);
          this.editor?.rename(t.path, np);
          if (this.active === t.path) this.active = np;
          t.path = np;
        }
      }
      // Also when the main file is inside a renamed folder.
      const main = this.mainFile;
      if (main === from || main?.startsWith(from + "/")) await this.updateProjectSettings({ mainFile: to + main.slice(from.length) });
      await this.refreshTree();
    } catch (e) {
      toastError(toAppError(e));
    }
  }

  async trash(path: string) {
    const p = this.project;
    if (!p) return;
    const where = platform.mobile ? "KernTeX keeps it in its trash for 30 days." : "You can restore it from your system's trash.";
    if (!(await confirmDialog(`Move “${path}” to the trash?\n\n${where}`))) return;
    try {
      await api.trashPath(p.root, path);
      for (const t of [...this.tabs]) {
        if (t.path === path || t.path.startsWith(path + "/")) {
          this.tabs.splice(this.tabs.indexOf(t), 1);
          this.editor?.close(t.path);
          if (this.active === t.path) this.active = null;
        }
      }
      if (!this.active && this.tabs[0]) this.activate(this.tabs[0].path);
      await this.refreshTree();
      toast({ kind: "success", source: "File system", title: `Moved “${path}” to the trash` });
    } catch (e) {
      toastError(toAppError(e));
    }
  }

  /** Copies files from outside into `dir` ("" = project root). */
  async addFiles(dir: string, sources?: string[]) {
    const p = this.project;
    if (!p) return;
    if (platform.mobile && !sources) return this.addFilesFromDevice(dir);
    const files = sources ?? (await pickFiles(dir ? `Add files to “${dir}”` : "Add files to the project"));
    if (files.length === 0) return;
    try {
      const added = await api.importFiles(p.root, dir, files);
      await this.refreshTree();
      const first = added[0];
      const target = this.lastTextTab && this.tabs.some((t) => t.path === this.lastTextTab) ? this.lastTextTab : null;
      const renamed = added.filter((a, i) => a.split("/").pop() !== files[i].split(/[\\/]/).pop());
      toast(
        {
          kind: "success",
          source: "File system",
          title: added.length === 1 ? `Added “${first}”` : `Added ${added.length} items to ${dir || "the project"}`,
          body: renamed.length ? `A file with the same name already existed, so the copy was renamed: ${renamed.join(", ")}` : null,
          action:
            added.length === 1 && isImage(first) && target?.endsWith(".tex")
              ? { label: `Insert figure into ${target.split("/").pop()}`, run: () => this.insertFigure(first, target) }
              : added.length === 1 && isPreviewable(first)
                ? { label: "Preview", run: () => this.openFile(first) }
                : undefined,
        },
        8000,
      );
    } catch (e) {
      toastError(toAppError(e));
    }
  }

  /** Android: pick files (images, .bib, .tex …) on the device and copy them into `dir`. */
  async addFilesFromDevice(dir: string) {
    const p = this.project;
    if (!p) return;
    const files = await pickDeviceFiles({ multiple: true });
    if (files.length === 0) return;
    try {
      this.busy = files.length === 1 ? `Adding ${files[0].name}…` : `Adding ${files.length} files…`;
      const added: string[] = [];
      for (const f of files) added.push(...(await api.uploadFile(p.root, dir, f.name, await fileBase64(f))));
      await this.refreshTree();
      const first = added[0];
      const target = this.lastTextTab && this.tabs.some((t) => t.path === this.lastTextTab) ? this.lastTextTab : null;
      toast(
        {
          kind: "success",
          source: "File system",
          title: added.length === 1 ? `Added “${first}”` : `Added ${added.length} files to ${dir || "the project"}`,
          action:
            added.length === 1 && isImage(first) && target?.endsWith(".tex")
              ? { label: `Insert figure into ${target.split("/").pop()}`, run: () => this.insertFigure(first, target) }
              : added.length === 1 && isPreviewable(first)
                ? { label: "Preview", run: () => this.openFile(first) }
                : undefined,
        },
        8000,
      );
    } catch (e) {
      toastError(toAppError(e));
    } finally {
      this.busy = null;
    }
  }

  /** `\includegraphics` path for `file`, relative to the main file's folder (Overleaf convention). */
  graphicsPath(file: string): string {
    const main = this.mainFile ?? "";
    const base = main.includes("/") ? main.slice(0, main.lastIndexOf("/") + 1) : "";
    return base && file.startsWith(base) ? file.slice(base.length) : file;
  }

  figureSnippet(file: string): string {
    const label = (file.split("/").pop() ?? "").replace(/\.[^.]+$/, "").replace(/[^a-zA-Z0-9-]+/g, "-");
    return [
      "\\begin{figure}[htbp]",
      "  \\centering",
      `  \\includegraphics[width=0.8\\linewidth]{${this.graphicsPath(file)}}`,
      "  \\caption{}",
      `  \\label{fig:${label}}`,
      "\\end{figure}",
      "",
    ].join("\n");
  }

  async insertFigure(file: string, into?: string | null) {
    const target = into ?? this.lastTextTab;
    if (!target) return;
    this.activate(target);
    await Promise.resolve();
    this.editor?.insertAtCursor(this.figureSnippet(file));
  }

  /** Opens `path` as a tab without switching to it (for edits the user didn't make by typing). */
  async openInBackground(path: string) {
    const p = this.project;
    if (!p || this.tabs.some((t) => t.path === path)) return;
    const raw = await api.readFile(p.root, path);
    if (this.tabs.some((t) => t.path === path)) return;
    const tab = textTab(path, raw);
    this.tabs.push(tab);
    const cur = this.active;
    this.editor?.open(path, tab.saved);
    if (cur && cur !== path && this.tabs.find((t) => t.path === cur)?.kind === "text") this.editor?.open(cur, "");
    else if (!cur) this.active = path;
  }

  /**
   * Quick fix: add \usepackage{pkg} to the main file's preamble. Does nothing
   * (but says where) when the preamble or a file it \input's already loads it:
   * a second, bare \usepackage clashes with one that has options. With
   * `reveal`, the main file is shown with the new line selected.
   */
  async addPackage(pkg: string, opts: { reveal?: boolean } = {}) {
    const main = this.mainFile;
    const p = this.project;
    if (!main || !p) return;
    const already = this.packageLoadsOf(pkg)[0];
    if (already) {
      toast({ kind: "info", source: "KernTeX", title: `“${pkg}” is already loaded in ${already.path}, line ${already.line}`, action: { label: "Show", run: () => this.openFile(already.path, already.line) } });
      return;
    }
    await this.openInBackground(main);
    const text = this.editor?.text(main) ?? "";
    const pos = usepackageInsertPos(text);
    const line = text.slice(0, pos).split("\n").length + (pos > 0 ? 1 : 0);
    this.editor?.insertAt(main, pos, `${pos > 0 ? "\n" : ""}\\usepackage{${pkg}}${pos > 0 ? "" : "\n"}`);
    const tab = this.tabs.find((t) => t.path === main);
    if (tab) tab.dirty = true;
    if (opts.reveal) {
      await this.openFile(main, line, 1, `\\usepackage{${pkg}}`.length + 1);
      toast({ kind: "success", source: "KernTeX", title: `Added \\usepackage{${pkg}} to ${main}, line ${line}` }, 3000);
    } else {
      toast({ kind: "success", source: "KernTeX", title: `Added \\usepackage{${pkg}} to ${main}`, action: { label: "Show", run: () => this.openFile(main, line) } });
    }
  }

  /** Removes one line of a file (as one undoable step), e.g. a duplicate \usepackage. */
  async removeLine(path: string, line: number) {
    await this.openInBackground(path);
    const text = this.editor?.text(path);
    if (text == null) return;
    const lines = text.split("\n");
    if (line < 1 || line > lines.length) return;
    lines.splice(line - 1, 1);
    if (!this.editor?.applyText(path, lines.join("\n"))) return;
    const tab = this.tabs.find((t) => t.path === path);
    if (tab) tab.dirty = tab.saved !== this.editor.text(path);
    await this.openFile(path, Math.max(1, line - 1));
  }

  // ---------- Preamble across files ----------

  /** Texts of included files that aren't open, read from disk for the package checks. */
  #incDisk = new Map<string, string>();
  #incLoading = new Set<string>();
  #incRoot: string | null = null;

  /** Text of a project file: the editor's if open, else from disk (null until read; the lint runs again then). */
  #projectText(path: string): string | null {
    if (this.tabs.some((t) => t.path === path && t.kind === "text")) {
      const t = this.editor?.text(path);
      if (t != null) return t;
    }
    const p = this.project;
    if (!p) return null;
    if (this.#incRoot !== p.root) {
      this.#incRoot = p.root;
      this.#incDisk.clear();
    }
    const hit = this.#incDisk.get(path);
    if (hit != null) return hit;
    if (!this.#incLoading.has(path)) {
      this.#incLoading.add(path);
      api
        .readFile(p.root, path)
        .then((raw) => toEditorText(raw), () => "")
        .then((text) => {
          this.#incLoading.delete(path);
          if (this.project !== p) return;
          this.#incDisk.set(path, text);
          this.editor?.refreshLint();
        });
    }
    return null;
  }

  /**
   * The main file's preamble and every file it pulls in (\input, \include,
   * local .sty), main first. Empty without a LaTeX main file.
   */
  preambleFiles(): { path: string; text: string }[] {
    const p = this.project;
    const main = this.mainFile;
    if (!p || !main || !/\.(tex|ltx)$/i.test(main)) return [];
    const full = this.#projectText(main);
    if (full == null) return [];
    const end = full.indexOf("\\begin{document}");
    const out = [{ path: main, text: end >= 0 ? full.slice(0, end) : full }];
    const files = filePaths(p.tree);
    const dir = dirOf(main);
    const seen = new Set([main]);
    const visit = (text: string, depth: number) => {
      if (depth > 8) return;
      for (const f of preambleIncludes(text, dir, (x) => files.has(x))) {
        if (seen.has(f)) continue;
        seen.add(f);
        const t = this.#projectText(f);
        if (t == null) continue;
        out.push({ path: f, text: t });
        visit(t, depth + 1);
      }
    };
    visit(out[0].text, 0);
    return out;
  }

  /** Text of the files the main preamble pulls in (not the main file itself), for the package checks. */
  preambleIncludedText(): string {
    return this.preambleFiles().slice(1).map((f) => f.text).join("\n");
  }

  /** Where the preamble (with its included files) loads `pkg`. */
  packageLoadsOf(pkg: string): { path: string; line: number; options: boolean }[] {
    return this.preambleFiles().flatMap((f) => packageLoads(f.text, pkg).map((l) => ({ path: f.path, ...l })));
  }

  /** Typst's counterpart of addPackage: a `#set` rule at the top of the main file. */
  async addTypstRule(rule: string) {
    const main = this.mainFile;
    const p = this.project;
    if (!main || !p) return;
    await this.openInBackground(main);
    const text = this.editor?.text(main) ?? "";
    const pos = setRulePos(text);
    this.editor?.insertAt(main, pos, `${rule}\n`);
    const tab = this.tabs.find((t) => t.path === main);
    if (tab) tab.dirty = true;
    toast({ kind: "success", source: "KernTeX", title: `Added ${rule} to ${main}`, action: { label: "Show", run: () => this.openFile(main, text.slice(0, pos).split("\n").length) } });
  }

  #macroSource = "";
  #macros: Macro[] = [];
  /**
   * The document's own math commands (`\newcommand` …) for the formula
   * previews: from the main file's preamble (when it is open) and from `path`.
   */
  mathMacroList(path: string | null): Macro[] {
    const own = path ? (this.editor?.text(path) ?? "") : "";
    const main = path ? this.preambleFor(path) : null;
    const preamble = (t: string) => {
      const end = t.indexOf("\\begin{document}");
      return end >= 0 ? t.slice(0, end) : t;
    };
    const src = (main != null ? preamble(main) + "\n" : "") + preamble(own);
    if (src !== this.#macroSource) {
      this.#macroSource = src;
      this.#macros = parseMacros(src);
    }
    return this.#macros;
  }

  mathMacros(path: string | null): Record<string, string> {
    return katexMacros(this.mathMacroList(path));
  }

  preambleFor(path: string): string | null {
    const main = this.mainFile;
    if (!main || main === path) return null;
    return this.editor?.text(main) ?? null;
  }

  // ---------- Compile ----------

  /** Saves all files and compiles the main file. Resolves with the result (null if nothing ran). */
  async compile(): Promise<CompileResult | null> {
    const p = this.project;
    const main = this.mainFile;
    if (!p) return null;
    if (!main) {
      toast({ kind: "warning", source: "KernTeX", title: "No main file", body: "Right-click your root .tex file in the file tree → “Set as main file”." });
      return null;
    }
    if (this.status.state === "running") {
      this.#pendingCompile = true;
      return null;
    }
    if (!(await this.#latexmkrcTrusted())) return null;
    // A build may have started while the question was open.
    if ((this.status as CompileStatus).state === "running" || this.project !== p) return null;
    // Mark the build as running before anything is awaited: a second compile
    // (Ctrl+S held, autosave) must queue behind it, not start a second engine.
    const firstRun = this.engine === "tectonic" && this.engines != null && !this.engines.tectonicCacheReady;
    const t0 = performance.now();
    this.status = { state: "running", stage: "Starting", detail: null, startedAt: t0, firstRun, lastChangeAt: t0, downloads: null };
    try {
      await this.saveAll();
      if (this.project !== p) return null;
      const shellEscape = this.engine === "latexmk" && this.shellEscapeAllowed;
      const result = await api.compile({ root: p.root, mainFile: main, engine: this.engine, flavor: this.flavor, shellEscape });
      if (this.project !== p) return null;
      this.status = { state: "done", result };
      this.log = result.log;
      if (!result.canceled) {
        this.#lastBuildMs = result.durationMs;
        if (result.ok) {
          this.#lastOkBuildMs = result.durationMs;
          void noteGoodBuild();
        }
        this.diagnostics = result.diagnostics;
        if (result.pdfPath) this.pdfVersion++;
        const errors = result.diagnostics.filter((d) => d.severity === "error").length;
        if (errors > 0) {
          settings.layout.problemsOpen = true;
        }
        if (firstRun && this.engines) this.engines.tectonicCacheReady = true;
      }
      this.editor?.refreshLint();
      this.refreshTree();
      return result;
    } catch (e) {
      const err = toAppError(e);
      this.status = { state: "idle" };
      this.diagnostics = [{ severity: "error", source: err.source === "engine" ? "TeX engine" : "KernTeX", file: null, line: null, message: err.title + (err.detail ? ` (${err.detail})` : ""), hint: err.hint }];
      settings.layout.problemsOpen = true;
      toastError(err);
      return null;
    } finally {
      if (this.#pendingCompile) {
        this.#pendingCompile = false;
        this.compile();
      }
    }
  }

  async cancelCompile() {
    this.#pendingCompile = false;
    await api.cancelCompile();
  }

  // ---------- SyncTeX: PDF <-> source ----------

  /** Scrolls the PDF to where `line` of `path` (default: the cursor in the current file) was typeset. */
  async showInPdf(path = this.active, line?: number) {
    const p = this.project;
    const main = this.mainFile;
    if (!p || !main || !path) return;
    line ??= this.editor?.cursorLine() ?? 1;
    try {
      const spot = await api.synctexForward(p.root, main, path, line);
      if (this.project !== p) return;
      if (!spot) {
        const name = path.split("/").pop();
        const how = this.isTypst ? `#include "…"` : `\\input{…} or \\include{…}`;
        toast({ kind: "info", source: "KernTeX", title: `“${name}” isn't in the PDF`, body: `Compile first, or check that the main file includes it (${how}).` });
        return;
      }
      settings.layout.pdfOpen = true;
      this.pdfSync = { spot, n: (this.pdfSync?.n ?? 0) + 1 };
    } catch (e) {
      this.#syncError(toAppError(e));
    }
  }

  /** Opens the source line behind a spot in the PDF (big points from the top-left of `page`, 1-based). */
  async showSource(page: number, x: number, y: number) {
    const p = this.project;
    const main = this.mainFile;
    if (!p || !main) return;
    try {
      const spot = await api.synctexBackward(p.root, main, page, x, y);
      if (this.project !== p) return;
      if (!spot) {
        toast({ kind: "info", source: "KernTeX", title: "No source line found for this spot", body: "Try double-clicking on text; page numbers, headers and pictures from other files have none." });
        return;
      }
      await this.openFile(spot.file, spot.line);
    } catch (e) {
      this.#syncError(toAppError(e));
    }
  }

  #syncError(err: AppError) {
    if (err.code === "synctexMissing") {
      toast({ kind: "info", source: "KernTeX", title: err.title, body: err.hint });
    } else {
      toastError(err);
    }
  }

  /** Applies a one-click fix from the Problems panel and compiles again. */
  async applyFix(fix: Fix) {
    if (!this.project) return;
    if (fix.kind === "addPackage") {
      await this.addPackage(fix.package, { reveal: true });
      await this.save({ compile: true, quiet: true });
      return;
    }
    if (fix.kind === "allowShellEscape") {
      if (this.engines && !this.engines.latexmk) {
        toast({ kind: "info", source: "KernTeX", title: "latexmk isn't installed", body: "Shell escape needs a TeX distribution: install TeX Live or MiKTeX, then restart KernTeX and try again." });
        return;
      }
      if (!(await this.allowShellEscape())) return;
      if (this.engine !== "latexmk") await this.updateProjectSettings({ engine: "latexmk" });
      toast({ kind: "success", source: "KernTeX", title: "Shell escape allowed for this project", body: "Compiles with latexmk. You can turn it off in Settings → This project." }, 3500);
      this.compile();
      return;
    }
    if (fix.kind === "useEngine") {
      if (fix.engine === "latexmk" && this.engines && !this.engines.latexmk) {
        toast({ kind: "info", source: "KernTeX", title: "latexmk isn't installed", body: "This needs a TeX distribution: install TeX Live or MiKTeX, then restart KernTeX and try again." });
        return;
      }
      await this.updateProjectSettings({ engine: fix.engine, ...(fix.flavor ? { flavor: fix.flavor } : {}) });
      toast({ kind: "success", source: "KernTeX", title: fix.label, body: "Changed for this project. You can switch back in the project settings." }, 3500);
      this.compile();
      return;
    }
    // Text edits: check all of them against the current text first, so a fix is applied whole or not at all.
    const byFile = new Map<string, TextEdit[]>();
    for (const e of fix.edits) byFile.set(e.file, [...(byFile.get(e.file) ?? []), e]);
    const results: [string, string][] = [];
    for (const [file, edits] of byFile) {
      await this.openInBackground(file);
      const text = this.editor?.text(file);
      const next = text == null ? null : applyEdits(text, edits);
      if (next == null) {
        toast({ kind: "info", source: "KernTeX", title: "The file changed since the last build", body: `Compile again to get a fix that fits “${file}” as it is now.` });
        return;
      }
      results.push([file, next]);
    }
    for (const [file, next] of results) {
      this.editor?.applyText(file, next);
      const tab = this.tabs.find((t) => t.path === file);
      if (tab) tab.dirty = true;
    }
    const first = fix.edits[0];
    if (first) await this.openFile(first.file, first.line);
    toast({ kind: "success", source: "KernTeX", title: fix.label, body: "Undo with Ctrl+Z in that file." }, 3500);
    await this.save({ compile: true, quiet: true });
  }

  async gotoDiagnostic(d: Diagnostic) {
    if (!d.file) return;
    // Select the exact range when it's on one line (e.g. a missing package's name).
    const sameLine = !d.endLine || d.endLine === d.line;
    await this.openFile(d.file, d.line ?? undefined, d.column, sameLine ? d.endColumn : undefined);
  }
}


export const ws = new Workspace();
