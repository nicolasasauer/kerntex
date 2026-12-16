<p align="center"><img src="assets/logo/logo.svg" alt="KernTeX logo" width="112"></p>

# KernTeX

[![Written in Rust](https://img.shields.io/badge/written%20in-Rust-dea584?logo=rust&logoColor=white)](#built-with)
[![Tauri 2](https://img.shields.io/badge/Tauri-2-24c8db?logo=tauri&logoColor=white)](https://tauri.app)
[![CI](https://github.com/nicolasasauer/kerntex/actions/workflows/ci.yml/badge.svg)](https://github.com/nicolasasauer/kerntex/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
[![Website](https://img.shields.io/badge/website-kerntex.nicolas--iot.eu-1f2a5c)](https://kerntex.nicolas-iot.eu)

A fast, modern, local LaTeX and Typst editor — file tree, editor and live PDF side by side, with clear error messages, built-in engines and Git built in: import a project from GitHub, write, then commit and push in one click. No account, no cloud, nothing else to install. **Written in Rust.**

**Website & downloads: [kerntex.nicolas-iot.eu](https://kerntex.nicolas-iot.eu)**

<p align="center">
  <img src="docs/screenshots/light.png" alt="KernTeX in light mode" width="49%">
  <img src="docs/screenshots/dark.png" alt="KernTeX in dark mode" width="49%">
</p>

## Quickstart

1. **Download** the installer for your system from [kerntex.nicolas-iot.eu](https://kerntex.nicolas-iot.eu) or the [Releases page](https://github.com/nicolasasauer/kerntex/releases) (Windows `.exe`/`.msi`, Linux `.AppImage`/`.deb`, macOS `.dmg` for Apple Silicon and Intel).
2. **Open KernTeX.** The first start opens a compiled example project that tours LaTeX.
3. **Click “New project”** — or drag a project folder or an Overleaf ZIP onto the window.

**Android:** KernTeX also runs on phones and tablets — with LaTeX (Tectonic) and Git built in, so documents compile on the device. See [docs/android.md](docs/android.md).

No TeX installation needed: KernTeX ships with [Tectonic](https://tectonic-typesetting.github.io), which downloads the LaTeX packages your document uses automatically (the very first compile needs an internet connection).

> **Windows SmartScreen:** the installer isn't code-signed yet, so Windows may show “Windows protected your PC”. Click **More info → Run anyway**.
>
> **macOS Gatekeeper:** the app isn't notarized yet, so macOS may say it “cannot be opened” or “cannot verify” it. Drag KernTeX to *Applications*, try to open it once, then open **System Settings → Privacy & Security** and click **Open Anyway**.

## Features

- **Overleaf-style layout** — file tree, editor with tabs, PDF preview, collapsible problems panel; all panels resizable.
- **Import from GitHub** — paste `owner/repo` or any GitHub link (even one to a file or folder in the repository) on the start screen or in *File → Import from GitHub…*, choose where it goes, and KernTeX clones it and opens it, ready to commit and push. GitLab, Codeberg, Overleaf's Git access and any other Git URL work the same way; private repositories ask for a sign-in.
- **Git built in** — the *Git* tab next to *Files* shows what changed (with a diff per file), suggests a commit message from what changed (e.g. *Add figure “Setup”, revise “Methods”, cite smith2021*; typo fixes and re-wrapped lines are recognised as such), and commits and pushes in one click (*Commit & Push*; *Commit* alone is next to it). Pull with one click, conflicts are shown clearly and never resolved silently. Uses the Git on your computer, so your GitHub sign-in (Git Credential Manager), SSH keys and Overleaf Git access just work. Where no credential helper is set up, KernTeX asks for the username and token itself (with a link to where GitHub, GitLab or Overleaf create one) and can remember it in your system's credential store.
- **File menu** — new, open, import, recent projects and export in the top left; the logo leads back to the start screen.
- **Jump between PDF and source** — double-click a place in the PDF to see the line that made it; Ctrl+click in the editor (Cmd+click on macOS) shows that spot in the PDF. Works for LaTeX and Typst.
- **Clickable PDF links** — table of contents, references and citations jump to their target; web links open in your browser.
- **Save = compile** — `Ctrl+S` saves and compiles (can be turned off); autosave compiles too while builds are quick (under 5 s), so long theses don't build on every pause; compiling shows its live progress (“Typesetting (pass 2)”, “Downloading packages – amsmath.sty”) and can be stopped.
- **Errors you can act on** — every problem says where it came from (LaTeX, a package, BibTeX/Biber, Tectonic, latexmk, the file system), its file and line (click to jump) and how to fix it in plain language. The raw log is one click away.
- **Missing packages** — the editor notices when you use `\includegraphics`, `\toprule`, `\SI` … without loading the package and offers a one-click fix. Hover `\usepackage{…}` to see what a package does.
- **Smart completion** — commands, environments, `\ref{` with all labels of the project and `\cite{` with all entries from your `.bib` files, searchable by key, author, year or title — plus your whole Zotero library, with the entry added to the `.bib` for you ([Cite from Zotero](#cite-from-zotero)).
- **Formulas without knowing the commands** — *Edit → Insert or edit formula…* (`Alt+=`) opens a formula builder: search for what you need in everyday words, English or German (“fraction”, “ungefähr”, “daraus folgt”, “Mitternachtsformel”), click building blocks into place and fill their empty boxes, and see the typeset formula and its LaTeX side by side. It goes in as inline math, on its own line, numbered with a label, or as aligned lines, and packages such as `amssymb` are added to the preamble for you. In a Typst file it writes Typst. Your own `\newcommand`s show up as blocks, favourites and recently used blocks are one click away, and with the cursor in a formula the same shortcut edits it. Hover over any formula in the editor to see it typeset.
- **Spell checking in German and English** — misspelled words in your prose get a wavy underline; commands, math, `\ref`/`\cite` keys, comments and code listings are left alone. Right-click (or `Ctrl+.`) for suggestions, or add a word to the project dictionary (`.kerntex/dictionary.txt`, shared via Git). The language comes from babel / polyglossia, a `% !TEX spellcheck = de-DE` comment or the project settings. Works offline; the dictionaries are built in.
- **Document outline** — a sidebar tab with the parts, chapters and sections of the whole document, including files pulled in with `\input` / `\include` (Typst: headings and `#include`), optionally with figures and tables by caption. Click to jump; the section you are typing in is highlighted, and the outline follows while you type.
- **Search and replace in the whole project** (`Ctrl+Shift+F`, `Cmd+Shift+F` on macOS) — every text file including unsaved changes, with match case, whole word and regular expressions (`$1` in replacements); results are grouped by file, one click jumps there. Replacing can be undone, and files ignored by `.gitignore` and build output are left alone.
- **Command palette** (`Ctrl+K`) with every action and its shortcut — and the same actions in a classic menu bar (File, Edit, View …), which can be hidden in Settings on Windows and Linux; on macOS it is the usual app menu bar.
- **Light and dark mode**, following your system by default. Respects “reduce motion”.
- **LaTeX and Typst** — write classic LaTeX, or try [Typst](https://typst.app), a modern alternative with simpler markup that compiles in milliseconds. Both engines are built in; Typst errors are underlined exactly where they are. New projects let you pick the format; *Take the Typst tour* on the start screen shows what it can do.
- **Images in two clicks** — drag files onto the file tree (or *Add files…*), preview images and PDF figures, insert a ready-made `figure` with one click.
- **Works with AI assistants** — let Claude Code, Claude Desktop, Cursor or VS Code read your project, make edits you see live and can undo, compile and fix errors (MCP). Off by default; one click to connect, one click to disconnect. See [docs/mcp.md](docs/mcp.md).
- **Look under the hood** — *Build details* shows the engine and its version, the document class and every package with its version, plus links to the output folder and the full log. No log flood: it's there when you open it.
- **Safe with your files** — atomic saves, autosave, deleting goes to the system trash, nothing is overwritten without asking. Files changed outside KernTeX (a Git pull, another editor, a sync tool) are reloaded; if you have unsaved edits in one, KernTeX asks which version to keep. Build output lives in `.kerntex/out/`, keeping your folder clean.

### A quick look

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/errors.png" alt="Problems panel with plain-language hints and a one-click fix for a missing package"></td>
    <td width="50%"><img src="docs/screenshots/figures.png" alt="Image preview with Insert figure and Copy includegraphics buttons"></td>
  </tr>
  <tr>
    <td><b>Errors you can act on.</b> Each problem names its source, file and line, and explains the fix. Missing packages are caught while you type and added with one click.</td>
    <td><b>Images made easy.</b> Drag files onto the tree, preview them, and insert a ready-made figure at the cursor.</td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/build-details.png" alt="Build details: engine version, document class and the packages your document uses"></td>
    <td><img src="docs/screenshots/palette.png" alt="Command palette in dark mode"></td>
  </tr>
  <tr>
    <td><b>Under the hood, on request.</b> Build details show the engine, its version and every package with its version — no log flood.</td>
    <td><b>Everything one shortcut away.</b> <kbd>Ctrl</kbd>+<kbd>K</kbd> finds every action, with its keyboard shortcut.</td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/git.png" alt="Git tab with changed files, a suggested commit message and the diff of main.tex"></td>
    <td><img src="docs/screenshots/ai.png" alt="AI assistants dialog in dark mode with Claude Code connected and its recent actions"></td>
  </tr>
  <tr>
    <td><b>Git built in.</b> See what changed, get a suggested commit message, then <i>Commit &amp; Push</i> in one click.</td>
    <td><b>Works with AI assistants.</b> Claude Code, Cursor or VS Code can read, edit and compile your project — every edit visible and undoable.</td>
  </tr>
</table>

## Built with

KernTeX's core is **written in Rust**: file access with path protection, running and cancelling the TeX engine, the log parser that turns TeX output into clear, actionable messages, ZIP import/export and build details. It has no dependency on the UI framework, so the same code also backs the MCP server for AI assistants.

| Part | Technology |
| --- | --- |
| Core logic | **Rust** (`src-tauri/src/core/`) |
| App shell | [Tauri 2](https://tauri.app) (Rust) — small installers, native WebView, low memory |
| TeX engine | [Tectonic](https://tectonic-typesetting.github.io) (Rust + XeTeX), bundled; or your own TeX Live / MiKTeX via latexmk |
| Typst engine | The [Typst](https://typst.app) compiler (Rust), built in as a library |
| Interface | [Svelte 5](https://svelte.dev) + TypeScript, [CodeMirror 6](https://codemirror.net), [pdf.js](https://mozilla.github.io/pdf.js/) |

## Bring your Overleaf projects

KernTeX works on ordinary folders — there's no special project format.

- **From Overleaf:** *Menu → Download → Source*, then drop the ZIP on KernTeX (or *Import ZIP*). The main file is detected automatically (`% !TEX root` and `% !TEX program` are respected).
- **Back to Overleaf:** *Export project as ZIP* and upload it as a new project.
- **For arXiv and journals:** *Export clean ZIP* leaves out auxiliary files but keeps the `.bbl`.

Per-project choices (main file, engine) are stored in `.kerntex/project.json` — commit it so they travel with the project via Git. Build output in `.kerntex/out/` is git-ignored in new projects.

## Cite from Zotero

KernTeX works with [Zotero](https://www.zotero.org) and its [Better BibTeX](https://retorque.re/zotero-better-bibtex/installation/) add-on — no KernTeX plugin, no account. Install Better BibTeX in Zotero and keep Zotero running while you write. Then:

- **Type `\cite{` (Typst: `@`) and a few letters.** Below your project's own entries, KernTeX lists matching references from your whole Zotero library (author, title, year or key). Pick one and its entry is added to your project's `.bib` file automatically.
- **Or use Zotero's own search window:** *Edit → Insert citation from Zotero…* (or the command palette). Pick one or more references, add a page or a note if you like, press Enter — KernTeX inserts `\cite{…}` (Typst: `@key`) at the cursor; inside an existing `\cite{…}` only the keys are added. Missing entries go into the `.bib` as well.
- **Cited keys typed by hand** (or from a co-author): *Zotero: add cited references missing from the .bib* looks them up in Zotero and adds them.

New entries go into the `.bib` file your document uses (`\addbibresource{…}`, `\bibliography{…}`, Typst's `#bibliography("…")`), else into the project's `.bib`, else into a new `references.bib` — KernTeX then tells you the line to add. They are written by Better BibTeX (BibLaTeX format when the document loads `biblatex`, and for Typst), saved right away, and one *Undo* in that file takes them out again. The `.bib` holds only what you cite, so it travels well via Git and to Overleaf. Both can be turned off in *Settings → Zotero*.

**Prefer one exported file for the whole library?** Right-click your library or a collection in Zotero → *Export*, pick **Better BibLaTeX** or **Better BibTeX**, tick **Keep updated** and save it into your project folder. `\cite{` completion then searches it like any `.bib` file — this also works with other tools that write `.bib` files, such as JabRef.

Everything stays on your computer: KernTeX talks to Zotero only through Zotero's local port (`127.0.0.1:23119`).

### Without Zotero running — and on Android (optional)

If Zotero isn't open on the device, KernTeX can use your **online Zotero library** instead (the one Zotero syncs to zotero.org). It's off until you connect it: *Settings → Zotero → Online library → Connect…*, create a read-only key on zotero.org (the link fills in the right options) and paste it. `\cite{` / `@` completion and *add cited references* then work with the online library whenever the local Zotero can't be reached; Zotero on the computer always comes first. The key is stored only on this device, and only search terms and the key are sent to zotero.org. Citation keys are the ones Zotero stores (its citation key field, or a key Better BibTeX pinned into *Extra*); other items get a key like `knuth1984texbook`.

## Use your own TeX distribution

Prefer TeX Live or MiKTeX? Open **Settings → Default engine → latexmk** and pick pdfLaTeX, XeLaTeX or LuaLaTeX — or set it per project. Projects with a `latexmkrc` use latexmk automatically. If a package is missing, KernTeX shows the `tlmgr install …` command, a MiKTeX hint, or offers to switch that project to Tectonic.

## Build from source

Requirements: [Node.js 22+](https://nodejs.org), [Rust (stable)](https://rustup.rs) and the Tauri prerequisites for your OS:

- **Windows:** Microsoft C++ Build Tools and WebView2 (preinstalled on Windows 10/11).
- **Linux (Debian/Ubuntu):** `sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libayatana-appindicator3-dev build-essential`
- **macOS:** Xcode Command Line Tools (`xcode-select --install`).

```sh
npm install
npm run setup:tectonic   # downloads Tectonic into src-tauri/binaries/
npm run build:mcp        # builds kerntex-mcp (lets AI assistants connect) into src-tauri/binaries/
npm run tauri dev        # run the app with hot reload
npm run tauri build -- --config src-tauri/tauri.tectonic.conf.json   # installers with bundled Tectonic
```

`npm run dev` alone starts the UI in a normal browser with a mock backend — handy for working on the interface.

## Contributing

Issues and pull requests are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md) and the UX rules in [DESIGN.md](DESIGN.md). How AI assistants connect is described in [docs/mcp.md](docs/mcp.md); open points are tracked in [docs/roadmap.md](docs/roadmap.md) and as [issues](https://github.com/nicolasasauer/kerntex/issues). Releasing to the Microsoft Store is described in [docs/microsoft-store.md](docs/microsoft-store.md).

## License

[MIT](LICENSE) © Nicolas Sauer. Tectonic is distributed under its own [MIT license](https://github.com/tectonic-typesetting/tectonic/blob/master/LICENSE).
