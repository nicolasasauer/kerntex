# Roadmap & open points

What KernTeX doesn't do yet, roughly in order of how much it would help. The architecture already leaves room for each item (see [DESIGN.md](../DESIGN.md)).

## Usability gaps (known, not yet built)

| Item | Why it matters | Planned |
| --- | --- | --- |
| **SyncTeX** — double-click in the PDF jumps to the source line, Ctrl+click in the source jumps to the PDF | One of the most-used features in Overleaf; finding a spot in a long document is tedious without it. The engine already writes `.synctex.gz`. | v0.2 |
| **File watcher** — notice files changed outside KernTeX (Git pull, another editor, sync tools) | Today the editor keeps showing the old text until the file is reopened; saving could then overwrite the external change. | v0.2 |
| **Spell checking** (German / English) | Expected by anyone writing prose; e.g. LTeX / LanguageTool, optional. | v0.2 |
| **UI translations** | The UI is English; strings should be collected so German and other languages can be added. | open |

## Later phases

All tracked as [GitHub issues](https://github.com/nicolasasauer/kerntex/issues), labelled by version.

- **v0.2** — SyncTeX, file watcher, spell checking
- **v0.3** — Git panel (#13; first step done, see below). Sign-in prompt for tokens (`GIT_ASKPASS`, #33 part 1) is done. "Sign in with GitHub" is done on Android (OAuth device flow, `core/github.rs`). Next: clone from URL, "Publish to GitHub"; later optional local-LLM commit messages (#26). The MCP server for AI assistants is done: [docs/mcp.md](mcp.md)
- **v0.4** — device sync and real-time collaboration via a self-hostable server (`kerntex-sync`)
- **Microsoft Store** — MSIX package is built by the release workflow; see [docs/microsoft-store.md](microsoft-store.md)
- **Android / tablet** — same app on Android tablets and phones (Tauri 2 supports Android). Goal: **compile on the device**, so no server is required. A self-hosted server (the v0.4 relay) is an optional extra for syncing and for devices that can't compile locally — never a requirement, and never a server you don't control.
- **Typst** — stage 1 done (built-in compiler, templates, Typst tour, highlighting, exact error positions, `@`/`#` completion, jumping between PDF and source (#49)). Stage 2: completion and tooltips from Typst's own IDE support, live preview while typing (#16)
- **macOS** — `.dmg` for Apple Silicon and Intel from the release workflow (#15); not notarized until code signing is decided (#17)
- **Later** — code signing, auto-update

## Done since v0.1 planning

- **Formula builder and formula preview** (stage 1): *Insert formula…* (`Alt+=`, as in Word) with about 200 building blocks (`src/lib/math/catalog.ts`) found by English and German everyday words or by command, empty boxes (□) that the next block or Tab fills, a KaTeX preview whose boxes can be clicked, the LaTeX beside it, four ways to insert (inline, display, `equation` with a suggested unique label, `align`), and missing packages added to the preamble. Inside an existing formula the result goes in as it is. Hovering over a formula in a `.tex` file shows it typeset (`src/lib/latex/mathRanges.ts` finds the formulas). KaTeX loads on first use, so start-up is unchanged; tests in `scripts/formula.test.mjs`. Stage 2: edit an existing formula in the builder, Typst output, recently used and favourite blocks, the document's own `\newcommand`s as blocks and in the preview.
- **Native menu bar** (#7): File, Edit, View, Build, Git, AI, Preferences and Help, built from the command palette's registry (`src/lib/commands.svelte.ts` → `core/menu.rs`), so every item runs the same command, shows its shortcut and is greyed out when it doesn't apply (e.g. no project open). On Windows and Linux it is in the window and shown by default; *Settings → Show menu bar* hides it (the toolbar's File button comes back). On macOS it follows the platform: the app menu with *About KernTeX*, *Settings…* (⌘,), Services, Hide and Quit, the system's Edit and Window items, Full Screen in View, and real ⌘ key equivalents. Android has no menu bar.
- **Document outline** (usability review 2026-12, #1): sidebar tab *Outline* (`Ctrl+Shift+O`) with `\part` … `\subparagraph` (starred and KOMA `\addchap`/`\addsec` too) from the main file and every file it pulls in with `\input`, `\include`, `\subfile` or `\import`, figures and tables by caption as an optional filter, and Typst headings. Click jumps to the line; the section at the cursor is highlighted; levels collapse. Parsed in the frontend (`src/lib/latex/outline.ts`) so it follows the editor buffer while typing without a backend round trip; tests in `scripts/outline.test.mjs`.
- **Project-wide search and replace** (usability review 2026-12, #3): sidebar tab *Search* (`Ctrl+Shift+F`, replace `Ctrl+Shift+H`; `Cmd` on macOS). Searches every text file including unsaved buffers, with match case, whole word and regular expressions; results grouped by file with the line around each match. Replace one, per file or all: open files change in the editor (Ctrl+Z), others are written atomically and only if unchanged since the search; *Undo replace* restores all of them. Respects `.gitignore` and skips binaries, generated files, `.kerntex/out` and files over 4 MB (`core/search.rs`).
- **Download progress on the very first compile**: while Tectonic (or Typst) downloads packages, the toolbar shows how many files and how many megabytes have arrived so far, with a calm indeterminate bar under the status (the count stays while TeX typesets in between, and the bar disappears when the build ends; *Stop* cancels as before). No engine says how many files a document will need, so there is deliberately no percentage. Bytes are measured from the growth of Tectonic's package cache and counted directly for Typst (`core/downloads.rs`).
- **Calmer auto-compile** (#4): autosave compiles only while builds take under 5 s; longer documents compile on `Ctrl+S` or *Compile*. Setting *Compile on autosave*: only for quick documents / always / never.
- **Missing packages point at `\usepackage`** (#5): the error jumps to the package name in the `\usepackage` / `\documentclass` line, not the line after it.
- **Git panel, step 1** (#13): *Git* tab in the sidebar with branch, ahead/behind, changed files with a diff view, rule-based commit message suggestion (names the changed sections, figures, tables, citations, references and packages; tells typo fixes and re-wrapped lines from real edits; `core/changes.rs`), *Commit & Push* (commit → pull → push) and *Commit*, pull, set up Git for a project (with `.gitignore` for `.kerntex/out/`), add a remote URL, set name/email, merge conflicts listed with *Abort merge*. Uses the system `git`; pull/push show progress and can be cancelled.
- MCP server: AI assistants (Claude Code, Claude Desktop, Cursor, VS Code …) can read, edit (undoably), search and compile the open project; one-click setup, activity list, read-only mode. See [docs/mcp.md](mcp.md).
- Add files by drag & drop onto the file tree (into the folder under the pointer) or via *Add files…*; name clashes become `name-2.ext`, nothing is overwritten.
- Preview for images and PDF figures, with "Insert figure" and "Copy `\includegraphics`".
- *Build details* tab: engine and version, TeX program, LaTeX format, document class, every package with version and date (the ones your document loads, and on request their dependencies), links to the output folder, the full log and the Tectonic package cache.
