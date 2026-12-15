// App-wide preferences, persisted in localStorage (per machine).
import type { Engine, TexFlavor } from "./types";
import { mergeStored } from "./settingsRules";

export type ThemePref = "system" | "light" | "dark";
export type AutoCompile = "always" | "fast" | "off";

export interface RecentProject {
  root: string;
  name: string;
  openedAt: number;
}

const KEY = "kerntex.settings.v1";

const defaults = {
  theme: "system" as ThemePref,
  engine: "tectonic" as Engine,
  flavor: "pdflatex" as TexFlavor,
  compileOnSave: true,
  /** Whether autosave also compiles: always, only while builds are quick, or never. */
  autoCompile: "fast" as AutoCompile,
  autosave: true,
  autosaveDelayMs: 1500,
  fontSize: 14,
  wrap: true,
  /** Key that takes the highlighted autocomplete suggestion. */
  completionAccept: "tab" as "tab" | "enter" | "both",
  /** Underline misspelled words in LaTeX files. */
  spellcheck: true,
  showGenerated: false,
  pdfZoom: "fit-width" as "fit-width" | "fit-page" | number,
  recent: [] as RecentProject[],
  /** Desktop: folder the last repository was cloned into; empty = Documents. */
  cloneParent: "",
  welcomed: false,
  /** MCP server: AI agents may work on the open project. Off until the user turns it on. */
  mcpEnabled: false,
  /** When off, agents may read and compile but not change files. */
  mcpAllowEdits: true,
  /** Search the Zotero library in `\cite{` / `@` completion (Zotero with Better BibTeX running). */
  zoteroSearch: true,
  /** Cited Zotero entries missing from the project's .bib are added to it. */
  zoteroAutoBib: true,
  /** Ask the Git remote for new commits in the background (fetch only, never changes files). */
  autoFetch: true,
  /** Project folders whose documents may run programs while compiling with
   *  latexmk (`-shell-escape`). Kept on this computer, not in the project, so a
   *  downloaded project can't allow it for itself. */
  shellEscapeProjects: [] as string[],
  /** Project folders whose latexmkrc the user trusts. latexmk runs that file as a
   *  program on every compile, so a downloaded project can't vouch for itself. */
  latexmkrcProjects: [] as string[],
  /** Native menu bar (File / Edit / View …) in the desktop app. */
  menuBar: true,
  /** Document outline: also list figures and tables (with their captions). */
  outlineFloats: false,
  /** Project search options. */
  searchCase: false,
  searchWord: false,
  searchRegex: false,
  /** Formula builder: blocks used last (ids, newest first), favourites, and the form chosen last. */
  formulaRecent: [] as string[],
  formulaFavorites: [] as string[],
  formulaMode: "display" as "inline" | "display" | "numbered" | "lines",
  layout: { tree: 240, pdf: 0.45, problems: 200, treeOpen: true, pdfOpen: true, problemsOpen: false, side: "files" as SidePanel },
};

export type Settings = typeof defaults;

/** What the sidebar shows. */
export type SidePanel = "files" | "outline" | "search" | "git";

function load(): Settings {
  try {
    const raw = localStorage.getItem(KEY);
    if (raw) {
      return mergeStored(defaults, JSON.parse(raw));
    }
  } catch {
    /* private mode or corrupt: use defaults */
  }
  return structuredClone(defaults);
}

export const settings: Settings = $state(load());

let timer: ReturnType<typeof setTimeout> | undefined;
$effect.root(() => {
  $effect(() => {
    const snapshot = JSON.stringify(settings);
    clearTimeout(timer);
    timer = setTimeout(() => {
      try {
        localStorage.setItem(KEY, snapshot);
      } catch {
        /* ignore */
      }
    }, 200);
  });
});

export function addRecent(root: string, name: string) {
  settings.recent = [{ root, name, openedAt: Date.now() }, ...settings.recent.filter((r) => r.root !== root)].slice(0, 12);
}

/** The projects "Open recent" lists: newest first, without the open one. */
export function recentOthers(openRoot: string | undefined, max = 6): RecentProject[] {
  return settings.recent.filter((r) => r.root !== openRoot).slice(0, max);
}

export function removeRecent(root: string) {
  settings.recent = settings.recent.filter((r) => r.root !== root);
}

// --- Theme ---
const media = typeof window !== "undefined" ? window.matchMedia("(prefers-color-scheme: dark)") : null;
let systemDark = $state(media?.matches ?? false);
media?.addEventListener("change", (e) => (systemDark = e.matches));

/** Android reports its dark mode itself (the WebView may not follow it). */
export function setSystemDark(dark: boolean) {
  systemDark = dark;
}

export function effectiveTheme(): "light" | "dark" {
  return settings.theme === "system" ? (systemDark ? "dark" : "light") : settings.theme;
}
