// Mirrors the serde types in src-tauri/src/core (camelCase).

export type ErrorSource = "fileSystem" | "engine" | "archive" | "git" | "zotero" | "app";

export interface AppError {
  source: ErrorSource;
  title: string;
  detail: string | null;
  hint: string | null;
  /** Set for errors the UI handles specially. */
  code?: "changedOnDisk" | "deletedOnDisk" | "synctexMissing" | "gitSignIn";
}

/** A rectangle on a PDF page in big points (1/72 in) from its top-left corner. */
export interface PdfRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** SyncTeX source → PDF: the page (1-based) and the text lines a source line became. */
export interface PdfSpot {
  page: number;
  boxes: PdfRect[];
  /** The line actually found (the nearest one with output if the asked line has none). */
  line: number;
}

/** SyncTeX PDF → source: project-relative file and 1-based line. */
export interface SourceSpot {
  file: string;
  line: number;
}

/** A path that changed on disk outside KernTeX (`fs://changed`). */
export interface FsChange {
  path: string;
  exists: boolean;
}

export interface FileNode {
  name: string;
  path: string;
  isDir: boolean;
  generated: boolean;
  children: FileNode[];
}

export type Engine = "tectonic" | "latexmk";
export type TexFlavor = "pdflatex" | "xelatex" | "lualatex";

export interface ProjectSettings {
  version: number;
  mainFile?: string;
  engine?: Engine;
  flavor?: TexFlavor;
  /** Spell-checking language or "off"; unset: from the document or the app's language. */
  spellLanguage?: SpellLang | "off";
}

export type SpellLang = "de-DE" | "en-US";

export interface SpellResult {
  /** Language the file was checked in; null: spell checking is off for it. */
  language: SpellLang | null;
  /** Misspelled words as [from, to) editor positions. */
  misspelled: [number, number][];
  /** Those of them in a passage of the other language (\foreignlanguage …). */
  other?: [number, number][];
}

export interface BuildHints {
  flavor: TexFlavor | null;
  hasLatexmkrc: boolean;
}

export interface ProjectInfo {
  root: string;
  name: string;
  tree: FileNode[];
  mainFile: string | null;
  settings: ProjectSettings;
  hints: BuildHints;
}

export type Severity = "error" | "warning" | "info";

export interface Diagnostic {
  severity: Severity;
  source: string;
  file: string | null;
  line: number | null;
  /** 1-based exact position, where known (Typst; LaTeX missing-package errors). */
  column?: number;
  endLine?: number;
  endColumn?: number;
  message: string;
  hint: string | null;
  /** One-click fixes the build worked out, best first. */
  fixes?: Fix[];
}

/** Replace `old` between two positions (1-based lines, 1-based UTF-16 columns). */
export interface TextEdit {
  file: string;
  line: number;
  column: number;
  endLine: number;
  endColumn: number;
  old: string;
  new: string;
}

export type Fix =
  | { kind: "edit"; label: string; edits: TextEdit[] }
  | { kind: "addPackage"; label: string; package: string }
  | { kind: "useEngine"; label: string; engine: Engine; flavor?: TexFlavor }
  | { kind: "allowShellEscape"; label: string };

export interface CompileRequest {
  root: string;
  mainFile: string;
  engine: Engine;
  flavor: TexFlavor;
  /** latexmk only: let the document run programs (`-shell-escape`). */
  shellEscape?: boolean;
}

export interface PackageRef {
  name: string;
  date: string | null;
  version: string | null;
  description: string | null;
}

export interface BuildDetails {
  program: string | null;
  format: string | null;
  documentClass: PackageRef | null;
  packages: PackageRef[];
  passes: number;
  enginePath: string | null;
  outDir: string | null;
  logPath: string | null;
}

export interface CompileResult {
  ok: boolean;
  canceled: boolean;
  pdfPath: string | null;
  diagnostics: Diagnostic[];
  durationMs: number;
  log: string;
  engineLabel: string;
  details: BuildDetails;
}

export interface Progress {
  stage: string;
  detail: string | null;
  elapsedMs: number;
  /** Package downloads so far in this build; null until the first one. */
  downloads?: DownloadProgress | null;
}

/** Overall download progress: counts only grow. No engine reports a total, so there is no percentage. */
export interface DownloadProgress {
  files: number;
  /** Bytes that arrived so far; null where they can't be measured. */
  bytes: number | null;
}

export interface EngineStatus {
  tectonic: string | null;
  latexmk: string | null;
  tectonicCacheReady: boolean;
  tectonicVersion: string | null;
  latexmkVersion: string | null;
  tectonicCacheDir: string | null;
  typstVersion: string;
}

export interface LabelRef {
  name: string;
  file: string;
  line: number;
}

export interface CiteRef {
  key: string;
  kind: string;
  title: string | null;
  /** Family names; a trailing "others" stays as it is. */
  authors: string[];
  year: string | null;
  file: string;
}

/** A reference picked in Zotero's citation picker (src-tauri/src/core/zotero.rs). */
export interface ZoteroPick {
  citationKey: string;
  /** Page, chapter … (`label` says which, e.g. "page"). */
  locator: string | null;
  label: string | null;
  prefix: string | null;
  suffix: string | null;
  suppressAuthor: boolean;
}

/** An item in the Zotero library (src-tauri/src/core/zotero_library.rs). */
export interface ZoteroFound {
  key: string;
  title: string | null;
  /** Family names (or an organisation's name). */
  authors: string[];
  year: string | null;
  /** CSL type: "book", "article-journal" … */
  kind: string;
  /** The library in Zotero: "My Library", a group's name, or "zotero.org" (online library). */
  library: string;
  /** Online library only: the item's key on zotero.org. */
  item?: string;
}

/** The connected zotero.org account (src-tauri/src/core/zotero_web.rs). */
export interface ZoteroAccount {
  username: string;
  userId: number;
}

export interface ProjectRefs {
  labels: LabelRef[];
  citations: CiteRef[];
  /** Keys cited in .tex / .typ files, each once. */
  cited: string[];
}

export type Template =
  | "blank" | "article" | "report" | "beamer" | "letter"
  | "typstBlank" | "typstArticle" | "typstReport" | "typstSlides" | "typstLetter";

// --- Git (src-tauri/src/core/git.rs) ---

export type ChangeKind = "modified" | "added" | "deleted" | "renamed" | "untracked" | "conflicted";

export interface GitChange {
  path: string;
  oldPath: string | null;
  kind: ChangeKind;
  /** A conflict where one side deleted the file and the other changed it. */
  deletedBy?: "you" | "remote" | "both";
}

/**
 * How a conflicted file is settled. `asIs`, `mine` and `theirs` never send
 * text, so a read that is slow or fails can't empty the file.
 */
export type Resolution = { kind: "text"; content: string } | { kind: "mine" } | { kind: "theirs" } | { kind: "asIs" } | { kind: "delete" };

export interface CommitInfo {
  hash: string;
  subject: string;
  /** Unix seconds. */
  time: number;
}

export interface GitStatus {
  gitVersion: string | null;
  repo: boolean;
  branch: string | null;
  upstream: string | null;
  ahead: number;
  behind: number;
  remote: string | null;
  remoteUrl: string | null;
  hasCommits: boolean;
  lastCommit: CommitInfo | null;
  merging: boolean;
  identity: { name: string; email: string } | null;
  changes: GitChange[];
}

/** One commit in the history list (see `git::log`). */
export interface LogEntry {
  hash: string;
  short: string;
  subject: string;
  body: string;
  author: string;
  email: string;
  /** Unix seconds (author date). */
  time: number;
  merge: boolean;
  /** Branches and tags pointing here, e.g. "main", "origin/main", "tag: v1.0". */
  refs: string[];
  /** On the current branch, not on its upstream yet. */
  unpushed: boolean;
}

export interface HistoryPage {
  commits: LogEntry[];
  more: boolean;
}

/** A file a commit changed. `additions`/`deletions` are null for binary files. */
export interface CommitFile {
  path: string;
  oldPath: string | null;
  kind: ChangeKind;
  additions: number | null;
  deletions: number | null;
}

export interface PullResult {
  updated: boolean;
  conflicts: string[];
}

export interface GitProgress {
  op: "pull" | "push" | "clone";
  line: string;
}

/** Git asks for a sign-in (no credential helper answered; see core/askpass.rs). */
export interface GitPrompt {
  id: number;
  kind: "username" | "password" | "other";
  /** Git's own text, e.g. "Username for 'https://github.com':". */
  text: string;
  host: string | null;
  url: string | null;
  /** Whose password is asked for. */
  username: string | null;
  /** Where a token is created on well-known hosts. */
  help: { url: string; label: string; hint: string; username: string | null } | null;
  /** Where the sign-in can be remembered; null = nowhere safe. */
  remember: { label: string; configured: boolean; plainText: boolean } | null;
}

// --- MCP server (src-tauri/src/mcp) ---

export interface McpClient {
  id: number;
  name: string;
}

export interface McpSetup {
  /** Absolute path of the `kerntex-mcp` command, if found. */
  command: string | null;
  /** Why `command` is missing, in plain language. */
  problem: string | null;
  endpoint: string;
  /** The Claude Code CLI, if installed. */
  claudeCode: string | null;
}

/** A request from the MCP server that needs the editor. */
export interface McpRequest {
  id: number;
  op: "read" | "apply" | "buffers" | "created" | "compile" | "confirm_new_project" | "open_project";
  args: Record<string, unknown>;
}

export interface McpActivity {
  client: string;
  tool: string;
  detail: string;
  ok: boolean;
  error: string | null;
  /** Added by the UI. */
  at?: number;
}

// --- Mobile ---

export interface PlatformInfo {
  /** Android: touch UI, projects live inside the app. */
  mobile: boolean;
  /** Default folder for new projects. */
  projectsDir: string;
  /** Git sign-ins are kept by KernTeX (no system credential manager). */
  managesGitLogins: boolean;
  /** “Sign in with GitHub” (a code to confirm in the browser) is offered. */
  githubSignIn: boolean;
}

export interface ProjectEntry {
  root: string;
  name: string;
  kind: "latex" | "typst" | "other";
  /** Unix seconds. */
  modified: number;
  git: boolean;
}

/** “Sign in with GitHub”: the code to confirm on github.com. */
export interface GithubUserCode {
  userCode: string;
  verificationUri: string;
}

/** One look at whether the code was confirmed. */
export interface GithubProgress {
  /** Set once the sign-in is saved. */
  login: GitLogin | null;
  /** GitHub couldn't be reached this time. */
  offline: boolean;
}

export interface GitLogin {
  host: string;
  username: string;
}

/** Project-wide search (core/search.rs). */
export interface SearchQuery {
  query: string;
  caseSensitive: boolean;
  wholeWord: boolean;
  regex: boolean;
}

/** Positions are 1-based; columns count UTF-16 code units, like the editor. */
export interface SearchMatch {
  line: number;
  column: number;
  endLine: number;
  endColumn: number;
  /** The line, cut around the match if long ("…" marks a cut). */
  preview: string;
  previewFrom: number;
  previewTo: number;
}

export interface FileMatches {
  path: string;
  matches: SearchMatch[];
  /** Content tag of the file on disk as searched; null when the editor's unsaved text was searched. */
  tag: string | null;
  buffer: boolean;
}

export interface SearchResults {
  files: FileMatches[];
  matchCount: number;
  filesSearched: number;
  truncated: boolean;
  skippedLarge: string[];
}

export interface MatchAt {
  line: number;
  column: number;
}

export interface ReplaceTarget {
  path: string;
  expected: string | null;
  only: MatchAt[] | null;
}

export interface ReplaceOutcome {
  replaced: { path: string; original: string; tag: string; count: number }[];
  failed: { path: string; reason: string }[];
}
