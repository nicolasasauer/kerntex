// Every user action in one place: the command palette lists them, global
// shortcuts trigger them, and tooltips show their shortcut.

import { ws } from "./workspace.svelte";
import { FONT_MAX, FONT_MIN } from "./settingsRules";
import { git } from "./git.svelte";
import { history } from "./history.svelte";
import { settings } from "./settings.svelte";
import { openUrl, isTauri } from "./api";
import { toast } from "./toasts.svelte";
import { LINKS, reportProblemUrl } from "./about";
import { openSearchPanel } from "@codemirror/search";
import { mcp, disconnectAgents } from "./mcp.svelte";
import { platform, isCompact } from "./platform.svelte";
import { zotero, citeFromZotero, addMissingCited, zoteroReachable } from "./zotero.svelte";
import { openProjectSearch } from "./search.svelte";
import { emphasize } from "./latex/editor";
import { emphasisMarks, type Emphasis } from "./latex/emphasis";

export const ui = $state({
  palette: false,
  settings: false,
  newProject: false,
  about: false,
  /** The formula builder. */
  formula: false,
  /** Bottom panel tab. */
  bottomTab: "problems" as "problems" | "details" | "log",
  /** Folder under the pointer while files are dragged over the tree ("" = root, null = none). */
  dropDir: null as string | null,
  /** Set by the file tree to start an inline "new file" input. */
  treeCreate: null as null | { dir: string; kind: "file" | "folder" },
  /** Phone layout: the one panel on screen. */
  mobileView: "editor" as MobileView,
  /** Clone (“Import from GitHub”) dialog; Android: Git sign-ins. */
  clone: false,
  gitAccounts: false,
  /** The sign-ins were opened because Git needed one for `host`; `retry` runs once it is there. */
  gitSignInFor: null as null | { host: string | null; retry: () => void },
});

/** Android: Git was refused for lack of a (working) sign-in. Opens the sign-ins and repeats the step afterwards. */
export function needGitSignIn(host: string | null, retry: () => void) {
  ui.gitSignInFor = { host, retry };
  ui.gitAccounts = true;
}

export type MobileView = "files" | "editor" | "pdf" | "problems" | "git";

export interface Command {
  id: string;
  title: string;
  group: string;
  /** Display form, e.g. "Ctrl+S". `Mod` = Ctrl (Cmd on macOS). */
  shortcut?: string;
  /** Other words people search for (e.g. "synctex"), matched by the command palette but not shown. */
  keywords?: string;
  when?: () => boolean;
  run: () => unknown;
}

/** macOS: ⌘ shortcuts and an app-wide menu bar that can't be hidden. */
export const isMac = typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform);
export const modKey = isMac ? "⌘" : "Ctrl";
export function fmt(shortcut?: string) {
  return shortcut?.replace("Mod", modKey);
}

const hasProject = () => ws.project != null;
const hasRepo = () => ws.project != null && git.status?.repo === true;

function showGit() {
  if (isCompact()) {
    ui.mobileView = "git";
    return;
  }
  settings.layout.treeOpen = true;
  settings.layout.side = "git";
}

/** The Git panel, its history narrowed to the commits that changed `path`. */
export function showFileHistory(path: string) {
  history.showFile(path);
  showGit();
}

function showFiles() {
  if (isCompact()) ui.mobileView = "files";
  else {
    settings.layout.treeOpen = true;
    settings.layout.side = "files";
  }
}

/**
 * Tab in the editor indents; this switches it to moving focus instead, for people
 * who move through the app with Tab alone. (Escape, then Tab does it once.)
 */
let tabMovesFocus = false;
function toggleTabFocus() {
  if (!ws.editor) return;
  tabMovesFocus = !tabMovesFocus;
  ws.editor.view.setTabFocusMode(tabMovesFocus);
  toast({ kind: "info", source: "KernTeX", title: tabMovesFocus ? "Tab now moves focus out of the editor" : "Tab indents again in the editor" });
  ws.editor.view.focus();
}

/** A file with bold and italic markup (LaTeX, Typst) is in front. */
const canEmphasize = () => ws.editor != null && ws.active != null && ws.tabs.some((t) => t.path === ws.active && t.kind === "text") && emphasisMarks(ws.active, "bold") != null;
function emphasizeActive(kind: Emphasis) {
  if (!ws.editor || !ws.active) return;
  emphasize(ws.editor.view, ws.active, kind);
  ws.editor.view.focus();
}

const desktop = () => !platform.mobile;
/** A LaTeX or Typst file is open in the editor (what the formula builder writes). */
const formulaEditorOpen = () => ws.editor != null && /\.(tex|ltx|typ)$/i.test(ws.active ?? "") && ws.tabs.some((t) => t.path === ws.active && t.kind === "text");
const mobile = () => platform.mobile;

export const commands: Command[] = [
  { id: "compile", keywords: "recompile build typeset run", title: "Compile", group: "Build", shortcut: "Mod+Enter", when: hasProject, run: () => ws.compile() },
  { id: "save", title: "Save (and compile)", group: "File", shortcut: "Mod+S", when: hasProject, run: () => ws.save() },
  { id: "cancel", title: "Stop compiling", group: "Build", shortcut: "Escape", when: () => ws.status.state === "running", run: () => ws.cancelCompile() },
  { id: "palette", title: "Command palette", group: "View", shortcut: "Mod+K", run: () => (ui.palette = true) },
  { id: "newProject", title: "New project…", group: "Project", shortcut: "Mod+Shift+N", run: () => (ui.newProject = true) },
  { id: "openFolder", title: "Open folder…", group: "Project", shortcut: "Mod+O", when: desktop, run: () => ws.openFolderDialog() },
  { id: "clone", keywords: "clone git repository gitlab codeberg overleaf download", title: "Import from GitHub (clone a Git repository)…", group: "Project", run: () => (ui.clone = true) },
  { id: "gitAccounts", title: "Git: sign-ins (GitHub, GitLab, Overleaf …)", group: "Git", when: () => platform.managesGitLogins, run: () => (ui.gitAccounts = true) },
  { id: "sharePdf", title: "Share PDF…", group: "Export", when: () => mobile() && hasProject(), run: () => ws.exportToDevice("pdf", "share") },
  { id: "shareZip", title: "Share project as ZIP…", group: "Export", when: () => mobile() && hasProject(), run: () => ws.exportToDevice("zip", "share") },
  { id: "importZip", keywords: "overleaf upload", title: "Import ZIP (e.g. from Overleaf)…", group: "Project", run: () => ws.importZip() },
  { id: "example", title: "Open example project", group: "Help", run: () => ws.openWelcome() },
  { id: "exampleTypst", title: "Open Typst example project", group: "Help", run: () => ws.openWelcome(false, "typst") },
  { id: "exampleFresh", title: "Open a fresh copy of the example project", group: "Help", run: () => ws.openWelcome(true) },
  { id: "closeProject", title: "Close project", group: "Project", when: hasProject, run: () => ws.closeProject() },
  { id: "newFile", title: "New file…", group: "File", when: hasProject, run: () => { showFiles(); ui.treeCreate = { dir: "", kind: "file" }; } },
  { id: "newFolder", title: "New folder…", group: "File", when: hasProject, run: () => { showFiles(); ui.treeCreate = { dir: "", kind: "folder" }; } },
  { id: "git", title: "Show Git panel", group: "Git", shortcut: "Mod+Shift+G", when: hasProject, run: showGit },
  { id: "gitFileHistory", keywords: "log timeline commits changes when", title: "Git: Show history of the current file", group: "Git", when: () => hasRepo() && ws.active != null, run: () => showFileHistory(ws.active!) },
  { id: "gitCommitPush", title: "Git: Commit & push", group: "Git", when: hasRepo, run: () => { showGit(); git.commit(true); } },
  { id: "gitCommit", title: "Git: Commit only (don't push)", group: "Git", when: hasRepo, run: () => { showGit(); git.commit(false); } },
  { id: "gitPull", keywords: "sync update fetch", title: "Git: Pull (get changes from the remote)", group: "Git", when: () => hasRepo() && git.status?.upstream != null, run: () => { showGit(); git.pull(); } },
  { id: "gitPush", title: "Git: Push", group: "Git", when: () => hasRepo() && git.status?.remote != null, run: () => { showGit(); git.push(); } },
  { id: "exportPdf", keywords: "download save pdf", title: "Export PDF…", group: "Export", when: hasProject, run: () => ws.exportPdf() },
  { id: "exportZip", title: "Export project as ZIP…", group: "Export", when: hasProject, run: () => ws.exportZip(false) },
  { id: "exportCleanZip", title: "Export clean ZIP (for arXiv / journals)…", group: "Export", when: hasProject, run: () => ws.exportZip(true) },
  { id: "toggleTree", title: "Toggle sidebar (files / Git)", group: "View", shortcut: "Mod+Shift+B", when: () => hasProject() && !isCompact(), run: () => (settings.layout.treeOpen = !settings.layout.treeOpen) },
  { id: "togglePdf", title: "Toggle PDF preview", group: "View", shortcut: "Mod+Shift+P", when: () => hasProject() && !isCompact(), run: () => (settings.layout.pdfOpen = !settings.layout.pdfOpen) },
  { id: "toggleProblems", keywords: "errors warnings log", title: "Toggle problems panel", group: "View", shortcut: "Mod+J", when: hasProject, run: () => { if (isCompact()) ui.mobileView = "problems"; else settings.layout.problemsOpen = !settings.layout.problemsOpen; } },
  { id: "rawLog", keywords: "log output", title: "Show raw log", group: "Build", when: hasProject, run: () => { settings.layout.problemsOpen = true; ui.bottomTab = "log"; if (isCompact()) ui.mobileView = "problems"; } },
  { id: "buildDetails", title: "Show build details (engine, packages, versions)", group: "Build", when: hasProject, run: () => { settings.layout.problemsOpen = true; settings.layout.problems = Math.max(settings.layout.problems, 320); ui.bottomTab = "details"; if (isCompact()) ui.mobileView = "problems"; } },
  { id: "addFiles", title: "Add files to project…", group: "File", when: hasProject, run: () => ws.addFiles("") },
  { id: "showInPdf", keywords: "synctex forward search sync jump pdf", title: `Show in PDF (jump from the cursor; or ${isMac ? "⌘" : "Ctrl"}+click in the editor)`, group: "Edit", when: () => ws.project != null && ws.tabs.some((t) => t.path === ws.active && t.kind === "text"), run: () => ws.showInPdf() },
  { id: "tabFocus", keywords: "accessibility keyboard tab indent focus escape trap", title: "Tab key moves focus out of the editor (toggle; once: Esc, then Tab)", group: "Edit", when: () => ws.editor != null && ws.tabs.some((t) => t.path === ws.active && t.kind === "text"), run: () => toggleTabFocus() },
  { id: "find", keywords: "search replace", title: "Find / replace in file", group: "Edit", shortcut: "Mod+F", when: () => ws.active != null, run: () => { if (ws.editor) openSearchPanel(ws.editor.view); } },
  { id: "bold", keywords: "strong fett textbf emphasis format", title: "Bold", group: "Edit", shortcut: "Mod+B", when: canEmphasize, run: () => emphasizeActive("bold") },
  { id: "italic", keywords: "emphasis kursiv emph format", title: "Italic", group: "Edit", shortcut: "Mod+I", when: canEmphasize, run: () => emphasizeActive("italic") },
  { id: "formula", keywords: "equation math formula symbol greek fraction root integral sum matrix gleichung formel bruch wurzel", title: "Insert or edit formula…", group: "Edit", shortcut: "Alt+=", when: formulaEditorOpen, run: () => (ui.formula = true) },
  { id: "projectSearch", keywords: "find grep all files everywhere", title: "Search in project", group: "Edit", shortcut: "Mod+Shift+F", when: () => hasProject() && !isCompact(), run: () => openProjectSearch() },
  { id: "projectReplace", keywords: "rename find all files everywhere", title: "Replace in project", group: "Edit", shortcut: "Mod+Shift+H", when: () => hasProject() && !isCompact(), run: () => openProjectSearch({ replace: true }) },
  { id: "outline", keywords: "structure sections chapters toc table of contents navigate", title: "Show document outline", group: "View", shortcut: "Mod+Shift+O", when: () => hasProject() && !isCompact(), run: () => { settings.layout.treeOpen = true; settings.layout.side = "outline"; } },
  { id: "zoteroCite", title: "Insert citation from Zotero…", group: "Edit", when: () => desktop() && ws.active != null && /\.(tex|typ|ltx)$/i.test(ws.active) && !zotero.picking, run: () => citeFromZotero() },
  { id: "zoteroAddCited", title: "Zotero: add cited references missing from the .bib", group: "Edit", when: () => zoteroReachable(desktop()) && hasProject() && !zotero.adding, run: () => addMissingCited() },
  { id: "spellFix", keywords: "spellcheck spell checking", title: "Spelling: suggestions for the word at the cursor", group: "Edit", shortcut: "Mod+.", when: () => ws.active != null && settings.spellcheck, run: () => { if (!ws.editor?.spellMenuAtCursor()) toast({ kind: "info", source: "KernTeX", title: "No misspelled word at the cursor" }); } },
  { id: "toggleSpellcheck", title: "Toggle spell checking", group: "Preferences", run: () => (settings.spellcheck = !settings.spellcheck) },
  { id: "aiAssistants", when: desktop, title: "AI assistants: connect Claude, Cursor, VS Code (MCP)…", group: "AI", run: () => (mcp.dialog = true) },
  { id: "aiToggle", when: desktop, title: "AI assistants: allow / stop sharing the project", group: "AI", run: () => (settings.mcpEnabled = !settings.mcpEnabled) },
  { id: "aiDisconnect", title: "AI assistants: disconnect", group: "AI", when: () => desktop() && mcp.clients.length > 0, run: () => disconnectAgents() },
  { id: "settings", keywords: "preferences options", title: "Settings", group: "Preferences", shortcut: "Mod+,", run: () => (ui.settings = true) },
  { id: "themeLight", title: "Theme: Light", group: "Preferences", run: () => (settings.theme = "light") },
  { id: "themeDark", title: "Theme: Dark", group: "Preferences", run: () => (settings.theme = "dark") },
  { id: "themeSystem", title: "Theme: Follow system", group: "Preferences", run: () => (settings.theme = "system") },
  { id: "toggleCompileOnSave", title: "Toggle compile on save", group: "Preferences", run: () => (settings.compileOnSave = !settings.compileOnSave) },
  { id: "toggleWrap", keywords: "soft wrap word wrap", title: "Toggle line wrapping", group: "Preferences", run: () => (settings.wrap = !settings.wrap) },
  { id: "toggleMenuBar", title: "Toggle menu bar", group: "View", when: () => isTauri && !isMac, run: () => (settings.menuBar = !settings.menuBar) },
  { id: "zoomIn", title: "Editor: larger font", group: "View", shortcut: "Mod+=", run: () => (settings.fontSize = Math.min(FONT_MAX, settings.fontSize + 1)) },
  { id: "zoomOut", title: "Editor: smaller font", group: "View", shortcut: "Mod+-", run: () => (settings.fontSize = Math.max(FONT_MIN, settings.fontSize - 1)) },
  { id: "docs", title: "LaTeX help on CTAN", group: "Help", run: () => openUrl("https://www.ctan.org/") },
  { id: "github", title: "KernTeX on GitHub", group: "Help", run: () => openUrl(LINKS.repo) },
  { id: "about", title: "About KernTeX", group: "Help", run: () => (ui.about = true) },
  { id: "report", title: "Report a problem…", group: "Help", run: () => openUrl(reportProblemUrl()) },
];

export function commandById(id: string) {
  return commands.find((c) => c.id === id);
}

/** Matches a KeyboardEvent against "Mod+Shift+K" style shortcuts. */
function matches(e: KeyboardEvent, shortcut: string) {
  const parts = shortcut.split("+");
  const key = parts.pop()!;
  const mod = parts.includes("Mod");
  const shift = parts.includes("Shift");
  const alt = parts.includes("Alt");
  const ctrlOrMeta = isMac ? e.metaKey : e.ctrlKey;
  if (mod !== ctrlOrMeta || alt !== e.altKey) return false;
  // "=" takes Shift on many layouts (Shift+0 on German keyboards), so Shift doesn't matter for it.
  // macOS: Option+= types "≠", so go by the key's place there.
  if (key === "=") return e.key === "=" || e.key === "+" || (alt && e.code === "Equal");
  if (shift !== e.shiftKey) return false;
  const k = e.key.length === 1 ? e.key.toUpperCase() : e.key;
  return k === key.toUpperCase() || e.key === key;
}

export function handleGlobalKey(e: KeyboardEvent) {
  if (e.defaultPrevented) return; // already handled (e.g. Mod+S inside the editor)
  if (e.key === "Escape" && (ui.palette || ui.settings || ui.newProject || ui.formula)) return; // dialogs handle it
  for (const c of commands) {
    if (!c.shortcut || (c.when && !c.when())) continue;
    if (c.id === "find") continue; // CodeMirror handles Mod+F itself
    if (c.id === "bold" || c.id === "italic") continue; // the editor's own keys: not from a text field elsewhere
    if (c.id === "cancel" && document.activeElement?.closest(".cm-editor")) continue;
    if (matches(e, c.shortcut)) {
      e.preventDefault();
      c.run();
      return;
    }
  }
}
