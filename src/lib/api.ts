// Typed access to the Rust backend. In a plain browser (no Tauri), a mock
// backend is loaded in dev builds so the UI can be developed and screenshot.

import type {
  AppError, CompileRequest, CompileResult, EngineStatus, FileNode, McpActivity, McpClient, McpRequest, McpSetup, ProjectInfo,
  ProjectRefs, ProjectSettings, Progress, SpellLang, SpellResult, Template, GitStatus, CommitInfo, PullResult, HistoryPage, CommitFile, Resolution, GitProgress, FsChange,
  PdfSpot, SourceSpot, GitPrompt, PlatformInfo, ProjectEntry, GitLogin, GithubUserCode, GithubProgress, ZoteroPick, ZoteroFound, ZoteroAccount,
  SearchQuery, SearchResults, ReplaceTarget, ReplaceOutcome, MatchAt,
} from "./types";

/** What the native menu bar shows: every command, grouped and enabled like in the palette. */
export interface MenuSpec {
  visible: boolean;
  commands: { id: string; title: string; group: string; shortcut: string | null; enabled: boolean }[];
  /** File → Open recent: `id` is `recent:<project root>`. */
  recent: { id: string; title: string }[];
}

type Invoke = <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>;
type Listen = (event: string, cb: (payload: unknown) => void) => Promise<() => void>;

export const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

let backend: Promise<{ invoke: Invoke; listen: Listen }> | null = null;

function load() {
  backend ??= (async () => {
    if (isTauri) {
      const [{ invoke }, { listen }] = await Promise.all([
        import("@tauri-apps/api/core"),
        import("@tauri-apps/api/event"),
      ]);
      return {
        invoke: invoke as Invoke,
        listen: (async (event, cb) => listen(event, (e) => cb(e.payload))) as Listen,
      };
    }
    if (import.meta.env.DEV) {
      const mock = await import("./mock/backend");
      return { invoke: mock.invoke as Invoke, listen: mock.listen as Listen };
    }
    throw new Error("KernTeX must run inside the desktop app.");
  })();
  return backend;
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const b = await load();
  try {
    return await b.invoke<T>(cmd, args);
  } catch (e) {
    throw toAppError(e);
  }
}

/** Binary command results arrive as an ArrayBuffer, or (Android's IPC) as an array of numbers. */
function asArrayBuffer(r: unknown): ArrayBuffer {
  if (r instanceof ArrayBuffer) return r;
  if (ArrayBuffer.isView(r)) return r.buffer.slice(r.byteOffset, r.byteOffset + r.byteLength) as ArrayBuffer;
  if (Array.isArray(r)) return new Uint8Array(r).buffer;
  throw { source: "app", title: "Unexpected data from the backend", detail: typeof r, hint: "Please report this on GitHub." };
}

export function toAppError(e: unknown): AppError {
  if (e && typeof e === "object" && "title" in e && "source" in e) return e as AppError;
  return { source: "app", title: "Something went wrong inside KernTeX", detail: String(e), hint: "Please try again. If it keeps happening, report it on GitHub with the details above." };
}

/** A local crash report from an earlier run (src-tauri/src/core/crash.rs). */
export interface CrashReport {
  path: string;
  text: string;
}

export const api = {
  detectEngines: () => call<EngineStatus>("detect_engines"),
  takeCrashReport: () => call<CrashReport | null>("take_crash_report"),
  openCrashFolder: () => call<void>("open_crash_folder"),
  isStoreInstall: () => call<boolean>("is_store_install"),
  openStoreReview: () => call<void>("open_store_review"),
  openProject: (root: string) => call<ProjectInfo>("open_project", { root }),
  readTree: (root: string) => call<FileNode[]>("read_tree", { root }),
  projectExists: (root: string) => call<boolean>("project_exists", { root }),
  readFile: (root: string, path: string) => call<string>("read_file", { root, path }),
  /** `expected`: content tag of the text the editor loaded; refused (code "changedOnDisk"/"deletedOnDisk") if the file changed since. */
  writeFile: (root: string, path: string, content: string, expected: string | null = null) => call<void>("write_file", { root, path, content, expected }),
  /** `mainFile`: whose preamble may set the language; `fallback`: the app's language. */
  spellCheck: (root: string, path: string, text: string, mainFile: string | null, fallback: string | null) =>
    call<SpellResult>("spell_check", { root, path, text, mainFile, fallback }),
  spellSuggest: (language: SpellLang, word: string) => call<string[]>("spell_suggest", { language, word }),
  spellAddWord: (root: string, word: string) => call<void>("spell_add_word", { root, word }),
  watchProject: (root: string) => call<void>("watch_project", { root }),
  unwatchProject: () => call<void>("unwatch_project"),
  onFsChanged: async (cb: (e: { root: string; changes: FsChange[] }) => void) =>
    (await load()).listen("fs://changed", (p) => cb(p as { root: string; changes: FsChange[] })),
  createFile: (root: string, path: string) => call<void>("create_file", { root, path }),
  createDir: (root: string, path: string) => call<void>("create_dir", { root, path }),
  renamePath: (root: string, from: string, to: string) => call<void>("rename_path", { root, from, to }),
  trashPath: (root: string, path: string) => call<void>("trash_path", { root, path }),
  importFiles: (root: string, dir: string, sources: string[]) => call<string[]>("import_files", { root, dir, sources }),
  readBinary: (root: string, path: string) => call<unknown>("read_binary", { root, path }).then(asArrayBuffer),
  scanRefs: (root: string) => call<ProjectRefs>("scan_refs", { root }),
  /** Searches every text file; `buffers` (path → unsaved editor text) replace the files on disk. */
  searchProject: (root: string, query: SearchQuery, buffers: Record<string, string>) => call<SearchResults>("search_project", { root, query, buffers }),
  /** Replaces in files on disk (each only if unchanged since the search). */
  replaceInFiles: (root: string, query: SearchQuery, replacement: string, targets: ReplaceTarget[]) =>
    call<ReplaceOutcome>("replace_in_files", { root, query, replacement, targets }),
  /** An editor buffer's text after replacing, by the same rules. */
  replaceInText: (query: SearchQuery, replacement: string, text: string, only: MatchAt[] | null) =>
    call<{ text: string; count: number }>("replace_in_text", { query, replacement, text, only }),
  /** Opens Zotero's citation picker (Better BibTeX) and waits; [] = closed without a pick. */
  zoteroPick: () => call<ZoteroPick[]>("zotero_pick"),
  /** Zotero items whose title, creators, year or citation key match. */
  zoteroSearch: (query: string) => call<ZoteroFound[]>("zotero_search", { query }),
  /** The Zotero items behind these citation keys; unknown keys are left out. */
  zoteroResolve: (keys: string[]) => call<ZoteroFound[]>("zotero_resolve", { keys }),
  /** .bib text for these entries (Better BibLaTeX or Better BibTeX). */
  zoteroExport: (wanted: { key: string; library: string; item?: string }[], biblatex: boolean) => call<string>("zotero_export", { wanted, biblatex }),
  /** The online library (zotero.org): optional, used when the local Zotero isn't running. */
  zoteroWebAccount: () => call<ZoteroAccount | null>("zotero_web_account"),
  zoteroWebConnect: (apiKey: string) => call<ZoteroAccount>("zotero_web_connect", { apiKey }),
  zoteroWebDisconnect: () => call<void>("zotero_web_disconnect"),
  saveProjectSettings: (root: string, settings: ProjectSettings) => call<void>("save_project_settings", { root, settings }),
  texRoot: (root: string, path: string) => call<string | null>("tex_root", { root, path }),
  newProject: (parent: string, name: string, template: Template) => call<string>("new_project", { parent, name, template }),
  welcomeProject: (fresh: boolean) => call<string>("welcome_project", { fresh }),
  typstWelcomeProject: (fresh: boolean) => call<string>("typst_welcome_project", { fresh }),
  importZip: (zip: string, destParent: string) => call<string>("import_zip", { zip, destParent }),
  exportZip: (root: string, dest: string, clean: boolean) => call<number>("export_zip", { root, dest, clean }),
  readPdf: (root: string, mainFile: string) => call<unknown>("read_pdf", { root, mainFile }).then(asArrayBuffer),
  exportPdf: (root: string, mainFile: string, dest: string) => call<void>("export_pdf", { root, mainFile, dest }),
  compile: (request: CompileRequest) => call<CompileResult>("compile", { request }),
  cancelCompile: () => call<boolean>("cancel_compile"),
  /** SyncTeX (LaTeX) or the kept Typst document: where `line` of `file` is in the PDF of the last compile (null: not in it). */
  synctexForward: (root: string, mainFile: string, file: string, line: number) => call<PdfSpot | null>("synctex_forward", { root, mainFile, file, line }),
  /** SyncTeX (LaTeX) or the kept Typst document: the source line behind (x, y) in big points from the top-left of `page` (1-based). */
  synctexBackward: (root: string, mainFile: string, page: number, x: number, y: number) =>
    call<SourceSpot | null>("synctex_backward", { root, mainFile, page, x, y }),
  onProgress: async (cb: (p: Progress) => void) => (await load()).listen("compile://progress", (p) => cb(p as Progress)),
  gitStatus: (root: string) => call<GitStatus>("git_status", { root }),
  gitDiff: (root: string, path: string, oldPath: string | null) => call<string>("git_diff", { root, path, oldPath }),
  /** A file's raw bytes in the last commit (`commit` null), in a commit, or (`before`) in its parent: images and PDFs in the diffs. */
  gitFileBytes: (root: string, commit: string | null, before: boolean, path: string) => call<unknown>("git_file_bytes", { root, commit, before, path }).then(asArrayBuffer),
  /** Commits of the project folder (or of one file, followed across renames), newest first. */
  gitLog: (root: string, path: string | null, skip: number) => call<HistoryPage>("git_log", { root, path, skip, limit: null }),
  gitCommitFiles: (root: string, hash: string) => call<CommitFile[]>("git_commit_files", { root, hash }),
  gitCommitDiff: (root: string, hash: string, path: string, oldPath: string | null) => call<string>("git_commit_diff", { root, hash, path, oldPath }),
  gitDiscard: (root: string, path: string, oldPath: string | null) => call<void>("git_discard", { root, path, oldPath }),
  gitSuggestMessage: (root: string) => call<string>("git_suggest_message", { root }),
  gitInit: (root: string) => call<void>("git_init", { root }),
  gitCommit: (root: string, message: string) => call<CommitInfo>("git_commit", { root, message }),
  gitPull: (root: string) => call<PullResult>("git_pull", { root }),
  gitPush: (root: string) => call<void>("git_push", { root }),
  gitCancel: () => call<boolean>("git_cancel"),
  gitSetRemote: (root: string, url: string) => call<void>("git_set_remote", { root, url }),
  gitSetIdentity: (root: string, name: string, email: string) => call<void>("git_set_identity", { root, name, email }),
  gitAbortMerge: (root: string) => call<void>("git_abort_merge", { root }),
  /** Asks the remote what's new; `quiet`: never asks for a sign-in (background check). */
  gitFetch: (root: string, quiet: boolean) => call<GitStatus>("git_fetch", { root, quiet }),
  /** Settles a conflicted file: chosen text, one side's whole file, as it is, or deleted. */
  gitResolveConflict: (root: string, path: string, resolution: Resolution) => call<void>("git_resolve_conflict", { root, path, resolution }),
  onGitProgress: async (cb: (p: GitProgress) => void) => (await load()).listen("git://progress", (p) => cb(p as GitProgress)),
  /** Git needs a username / password or token that no credential helper had. */
  onGitAskpass: async (cb: (p: GitPrompt) => void) => (await load()).listen("git://askpass", (p) => cb(p as GitPrompt)),
  /** A prompt ended without an answer (timed out). */
  onGitAskpassClosed: async (cb: (id: number) => void) => (await load()).listen("git://askpass-closed", (p) => cb(p as number)),
  /** `answer` null = canceled. */
  gitAskpassRespond: (id: number, answer: { value: string; remember: boolean } | null) => call<boolean>("git_askpass_respond", { id, answer }),

  // Mobile (Android): projects live in the app; files come and go through the system.
  platformInfo: () => call<PlatformInfo>("platform_info"),
  listProjects: () => call<ProjectEntry[]>("list_projects"),
  deleteProject: (root: string) => call<void>("delete_project", { root }),
  gitClone: (url: string, destParent?: string) => call<string>("git_clone", { url, destParent: destParent ?? null }),
  gitLogins: () => call<GitLogin[]>("git_logins"),
  gitSaveLogin: (host: string, username: string, token: string) => call<GitLogin>("git_save_login", { host, username, token }),
  gitRemoveLogin: (host: string) => call<void>("git_remove_login", { host }),
  /** Sign in with GitHub: get a code, then ask now and then whether it was confirmed in the browser. */
  githubSignInStart: () => call<GithubUserCode>("github_sign_in_start"),
  githubSignInPending: () => call<GithubUserCode | null>("github_sign_in_pending"),
  githubSignInPoll: () => call<GithubProgress>("github_sign_in_poll"),
  githubSignInCancel: () => call<void>("github_sign_in_cancel"),
  /** `data`: the file's content, base64-encoded (Android's IPC carries no binary bodies). */
  uploadFile: (root: string, dir: string, name: string, data: string) => call<string[]>("upload_file", { root, dir, name, data }),
  uploadZip: (name: string, data: string) => call<string>("upload_zip", { name, data }),
  /** kind: "pdf" | "zip" | "clean-zip"; returns the exported file's path. */
  exportForShare: (root: string, mainFile: string | null, kind: "pdf" | "zip" | "clean-zip") =>
    call<string>("export_for_share", { root, mainFile, kind }),

  // MCP server: AI agents working on the open project (src-tauri/src/mcp).
  mcpConfigure: (config: { enabled: boolean; allowEdits: boolean; root: string | null; name: string | null; mainFile: string | null; projectsDir: string | null }) =>
    call<void>("mcp_configure", { config }),
  mcpRespond: (id: number, ok: boolean, value: unknown, error: string | null) => call<void>("mcp_respond", { id, ok, value: value ?? null, error }),
  mcpClients: () => call<McpClient[]>("mcp_clients"),
  mcpDisconnect: () => call<void>("mcp_disconnect"),
  mcpSetup: () => call<McpSetup>("mcp_setup"),
  mcpInstallLink: (target: "cursor" | "vscode") => call<void>("mcp_install_link", { target }),
  mcpAddToClaudeCode: () => call<string>("mcp_add_to_claude_code"),
  onMcpRequest: async (cb: (r: McpRequest) => void) => (await load()).listen("mcp://request", (p) => cb(p as McpRequest)),
  onMcpClients: async (cb: (c: McpClient[]) => void) => (await load()).listen("mcp://clients", (p) => cb(p as McpClient[])),
  // Native menu bar (src/lib/menu.svelte.ts, src-tauri/src/core/menu.rs).
  setMenu: (spec: MenuSpec) => call<void>("set_menu", { spec }),
  onMenuCommand: async (cb: (id: string) => void) => (await load()).listen("menu://command", (p) => cb(String(p))),
  onMcpActivity: async (cb: (a: McpActivity) => void) => (await load()).listen("mcp://activity", (p) => cb(p as McpActivity)),
};

/** Copies text to the clipboard; false if the browser refused. */
export async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

// --- Native dialogs & shell (no-ops / prompts in the browser mock) ---

export async function pickFolder(title: string): Promise<string | null> {
  if (!isTauri) return window.prompt(title, "/home/demo/Documents") || null;
  const { open } = await import("@tauri-apps/plugin-dialog");
  const r = await open({ directory: true, title });
  return typeof r === "string" ? r : null;
}

export async function pickZip(): Promise<string | null> {
  if (!isTauri) return window.prompt("ZIP file", "/home/demo/Downloads/overleaf.zip") || null;
  const { open } = await import("@tauri-apps/plugin-dialog");
  const r = await open({ title: "Import ZIP", filters: [{ name: "ZIP archive", extensions: ["zip"] }] });
  return typeof r === "string" ? r : null;
}

export async function pickFiles(title: string): Promise<string[]> {
  if (!isTauri) {
    const r = window.prompt(title, "/home/demo/Pictures/photo.png");
    return r ? [r] : [];
  }
  const { open } = await import("@tauri-apps/plugin-dialog");
  const r = await open({ title, multiple: true });
  return Array.isArray(r) ? r : r ? [r] : [];
}

export async function pickSavePath(title: string, defaultPath: string, ext: string, label: string): Promise<string | null> {
  if (!isTauri) return window.prompt(title, defaultPath) || null;
  const { save } = await import("@tauri-apps/plugin-dialog");
  return (await save({ title, defaultPath, filters: [{ name: label, extensions: [ext] }] })) ?? null;
}

export async function confirmDialog(message: string, title = "KernTeX", labels?: { ok: string; cancel: string }): Promise<boolean> {
  if (!isTauri) return window.confirm(message);
  const { ask } = await import("@tauri-apps/plugin-dialog");
  return ask(message, { title, kind: "warning", okLabel: labels?.ok, cancelLabel: labels?.cancel });
}

export async function revealInFolder(path: string) {
  if (!isTauri) return;
  const { revealItemInDir } = await import("@tauri-apps/plugin-opener");
  await revealItemInDir(path);
}

export async function openUrl(url: string) {
  if (!isTauri) {
    window.open(url, "_blank", "noopener");
    return;
  }
  try {
    const { openUrl } = await import("@tauri-apps/plugin-opener");
    await openUrl(url);
  } catch (e) {
    // Never fail silently: say what didn't open and offer the address.
    const { toast } = await import("./toasts.svelte");
    toast({ kind: "error", source: "KernTeX", title: "Couldn't open the link in your browser", body: `${url}\n\n${String(e)}` });
  }
}

export function joinPath(root: string, rel: string) {
  const sep = root.includes("\\") && !root.includes("/") ? "\\" : "/";
  return root.replace(/[\\/]+$/, "") + sep + rel.split("/").join(sep);
}

export function parentDir(path: string) {
  const i = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  return i > 0 ? path.slice(0, i) : path;
}
