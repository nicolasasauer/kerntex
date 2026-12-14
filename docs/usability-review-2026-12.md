# Usability review — December 2026

Reviewed from two points of view: a **student writing their first thesis** (new to LaTeX, wants to get going and understand errors) and an **experienced LaTeX user coming from Overleaf** (expects Overleaf's shortcuts, navigation and error handling).

**How:** the Svelte UI with the mock backend (`npm run dev`), driven by Playwright. The flows covered were the start screen, new project from template, the example project (`?demo`), first-run package download (`?demo=firstrun`), editing with completion (`\sec…`, `\ref{`, `\cite{`), compile with errors (`?demo=problems` plus `\foo`), the problems panel, build details and raw log, the command palette, settings, the Git panel (with and without a remote), the file-tree context menu, image preview and Typst (`?demo=typst`). Each was rendered in light and dark at 1440×860, 900×700, 760×600 and 700×600, and the screenshots were looked at by hand. Keyboard order was checked by tabbing through the main window, labels by a DOM scan for unnamed controls (none found), and contrast by computing the ratios of the colour tokens in `src/app.css`.

Not covered: anything only the real backend shows (native dialogs, real Tectonic logs, Git over the network) and the Android UI.

Severity: **high** = blocks or seriously slows a common task; **medium** = noticeable friction or an accessibility gap; **low** = polish.
Effort: **small** = under an hour, local change; **medium** = a day or so; **large** = a feature.
✅ = fixed in the same pull request as this report. "done" = fixed later (status checked against the code on 14 December 2026).

## Top 10

| # | Screen | Problem | Sev. | Effort | Status |
|---|---|---|---|---|---|
| 1 | Editor | No **document outline**. In an 80-page thesis, getting to a chapter or section means scrolling or Ctrl+F. Overleaf users rely on its file outline. | high | medium | ✅ (#112) |
| 2 | Editor | **Ctrl+B toggles the sidebar**, while Overleaf, Word and most editors use it for bold. There are no bold or italic shortcuts at all (Ctrl+I only selects the enclosing syntax node, CodeMirror's default). Overleaf users will hit this within minutes. | high | small–medium | done: Ctrl+B / Ctrl+I are bold and italic, the sidebar is Ctrl+Shift+B |
| 3 | Editor | **Search covers only the current file.** No project-wide search (and replace) across `chapters/*.tex`, which theses rely on (renaming a label, a term, a macro). | high | medium | ✅ (#112) |
| 4 | Toolbar | **Narrow windows (< 820 px):** the compile status ran under the icons on the right (the text overlapped the Export button), and the PDF's "Page 1 / 4" wrapped onto two lines. | medium | small | ✅ |
| 5 | Everywhere | **Faint text had 2.6:1 contrast** in light mode (`--text-faint` #98a0ae on white), well below WCAG AA. It is used for real information: palette categories, folder hints in the Git list, shortcuts in context menus, diff line numbers. Now 4.4:1 (light) and 4.9:1 (dark). | medium | small | ✅ |
| 6 | Command palette | **Common search words found nothing:** "synctex", "search", "download", "preferences", "recompile". SyncTeX in particular is a well-known term that led nowhere. Commands now carry hidden `keywords`. | medium | small | ✅ |
| 7 | Problems | **Messages without a hint were shown bare**, e.g. hyperref's "Token not allowed in a PDF string", against DESIGN.md §3 ("if the cause is unknown, say so honestly and point to the raw log"). They now say so and point to the raw log. Real hints for the most common of these messages are still to do. | medium | small (+ medium) | ✅ / open |
| 8 | After compile | **Errors are easy to miss.** After a failed compile the problems panel stays closed. The only signs are "1 error" in the toolbar and a small count in the status bar, and the error underline is usually outside the visible part of the editor. A beginner presses Ctrl+S, sees an unchanged PDF and doesn't know why. Suggestion: open the panel automatically the first time a build ends with errors (a setting, on by default), or at least briefly highlight the status. | medium | small | done: the panel opens when a build has errors |
| 9 | Layout | **The sidebar doesn't give way in narrow windows.** At 700 px wide it keeps its 240 px, and the editor gets about 250 px, about 25 characters per line. Suggestion: collapse the sidebar automatically below ~900 px and bring it back when the window is wider again. | medium | small–medium | done: the sidebar floats over the editor in narrow windows |
| 10 | Git panel | **Wording.** The no-remote card read "…(Overleaf: Menu → Git).Your commits…" with a missing space (✅). The same panel says "Save & Push" there and "Commit & Push" elsewhere for nearly the same action; pick one term. | low | small | ✅ / open |

## All findings

### Start screen and new project

| Screen | Problem | Sev. | Suggestion | Effort | Status |
|---|---|---|---|---|---|
| Start screen | "Open folder" says "Any folder with .tex files", but Typst projects open too. | low | "Any folder with .tex or .typ files". | small | ✅ |
| New project | Location is empty on first start. "Choose a folder…" is set in the monospace value font, so it reads like a path. *Create project* then opens a folder picker, which works but is a surprise. | low | Default to `Documents/KernTeX` (as on later starts), and show the placeholder in the muted UI font. | small | open |
| New project | Format and template are built as `role="radio"` buttons but don't react to arrow keys. Each is its own Tab stop: 7 stops before the name field. | low | Roving tabindex: one Tab stop per group, arrows move the choice. | small | done |
| Example project | The tour's comments are hard-wrapped at 80 characters, so in a narrower editor (soft wrap on) they look ragged ("…Every section shows the / % source next to…"). The first impression is a bit messy. | low | One sentence per comment line, or shorter lines. | small | open |

### Editor and completion

| Screen | Problem | Sev. | Suggestion | Effort | Status |
|---|---|---|---|---|---|
| Editor | No outline (see Top 10 #1). | high | Sidebar tab *Outline*: sections, figures and tables from all `\input` files; click to jump; highlight the current section. | medium | ✅ (#112) |
| Editor | Ctrl+B is the sidebar; no bold or italic (see #2). | high | Ctrl+B / Ctrl+I wrap the selection in `\textbf{}` / `\emph{}` (Typst: `*…*` / `_…_`). Move the sidebar to Ctrl+Shift+B or Ctrl+\\ . | small–medium | done |
| Editor | No project-wide search (see #3). | high | Ctrl+Shift+F: results grouped by file, then replace. | medium | ✅ (#112) |
| Editor | Keyboard users leave the editor with Esc, then Tab (CodeMirror's convention), because Tab indents or accepts a suggestion. Nothing tells them this. | low | Mention it in the shortcuts list (feature idea 5) and in the editor's `aria-describedby`. | small | done: said in the editor's description for screen readers and in the command palette |
| Completion | `\cite{` lists keys, authors and titles, which is good. Command suggestions show only a short name ("Section"), with no hint of arguments or which package a command needs. | low | Show the signature and package in the info pane (completions.ts already knows many). | medium | open |

### Compile, problems panel and quick fixes

| Screen | Problem | Sev. | Suggestion | Effort | Status |
|---|---|---|---|---|---|
| Toolbar | Status overlapped the icons in narrow windows (see #4). | medium | Below 820 px: hide engine label, download count and palette shortcut; cut off the stage with an ellipsis. | small | ✅ |
| Problems | Bare messages without a hint (see #7). | medium | Fallback text (done). Then add hints for the commonest unexplained ones (hyperref PDF-string tokens, `Label(s) may have changed`, font shape substitutions). | small / medium | ✅ / open |
| Problems | Errors easy to miss after compiling (see #8). | medium | Open the panel on the first failing build. | small | done |
| Problems | The overfull-box hint always suggests loading `microtype`, even when the document already loads it (the example project does). | low | In `core/diagnostics.rs`, leave out that part when the preamble already loads microtype. | small | done in #137 |
| Problems | "Problems" appears twice: as the panel title and as the first view tab next to *Build details* / *Raw log*. | low | Rename the tab "List", or turn the three tabs into the panel's header. | small | done |
| Problems | No way to jump from a problem to the matching spot in the raw log. Experienced users want the context (the lines before `!`). | low | "Show in log" on each problem, scrolling the raw log to it and highlighting it. | medium | open |
| First run | The download progress is clear and calm: files, MB, "this happens once". | — | — | — | good |

### PDF preview and SyncTeX

| Screen | Problem | Sev. | Suggestion | Effort | Status |
|---|---|---|---|---|---|
| PDF toolbar | "Page 1 / 4" wrapped onto two lines in narrow windows. | low | `white-space: nowrap`. | small | ✅ |
| Palette | SyncTeX couldn't be found by name (see #6). The PDF's tooltip ("Double-click to show the source line") and the palette entry ("Show in PDF … Ctrl+click") are good once found. | medium | Keywords (done). | small | ✅ |

### Git panel

| Screen | Problem | Sev. | Suggestion | Effort | Status |
|---|---|---|---|---|---|
| No remote | Missing space before "Your commits are uploaded…". | low | — | small | ✅ |
| No remote | "Save & Push" vs "Commit & Push" (see #10). | low | Use "Commit & Push" throughout; "Save" for the URL alone is fine. | small | open |
| Git panel | The commit-message suggestion ("Edit "Introduction", add appendix.tex") is very helpful. | — | — | — | good |

### Settings, palette and accessibility

| Screen | Problem | Sev. | Suggestion | Effort | Status |
|---|---|---|---|---|---|
| Settings | One long scrolling list (Appearance, Compiling, Zotero, Git, …) with no way to jump to a section and no search. | low | A sticky section index on the left, or a filter field. | medium | open |
| Settings | Opened with Ctrl+, the focus ring lands on *System* in the theme switch even when *Dark* is selected, which looks like the current choice. | low | Focus the selected segment (or the dialog itself). | small | done |
| Tokens | `--text-faint` contrast (see #5). | medium | Darker in light mode, lighter in dark mode. | small | ✅ |
| Tokens | `--warning` (#d9822b, 2.9:1) and `--success` (#2f9e44, 3.5:1) are used as text colour for the Git status letters (M, U) in light mode. | low | Darker text variants (`--warning-text`, `--success-text`) for text use; keep the current colours for icons and borders. | small | done |
| Main window | Focus order and visible focus are good: toolbar → sidebar tabs → tree tools → files → tabs → editor. Every control has a name (no unnamed buttons found). | — | — | — | good |
| Toasts | Toasts sit bottom-right over the PDF (and over the editor in narrow windows). They disappear after 3.5 s, so this is minor. | low | Move them above the status bar, out of the content area, in narrow windows. | small | open |
| Layout | The sidebar doesn't give way in narrow windows (see #9). | medium | Collapse it automatically below ~900 px. | small–medium | done |

### Typst

| Screen | Problem | Sev. | Suggestion | Effort | Status |
|---|---|---|---|---|---|
| Typst tour | Works well in dark mode; same layout and status as LaTeX. Comments wrap raggedly, as in the LaTeX tour. | low | As for the LaTeX tour. | small | open |

## Feature ideas

These follow from the review. None is in [roadmap.md](roadmap.md) or the GitHub issues as of 2026-12-10.

1. **Document outline** (sidebar tab) — ✅ done in #112. *Why:* the most-used way to move around a long document in Overleaf and TeXstudio. A thesis has 5–10 chapter files, and the file tree doesn't show what is in them. The parser that finds `\section`/`\label` for completion can provide it.
2. **Project-wide search and replace** (Ctrl+Shift+F) — ✅ done in #112. *Why:* renaming a label, a term or a macro across chapter files is routine. Today it means opening every file and pressing Ctrl+F in each.
3. **Formatting shortcuts and Overleaf-compatible keys.** Ctrl+B and Ctrl+I for bold and italic, Ctrl+/ shown as "toggle comment", and an optional "Overleaf keymap" preset. *Why:* habits carry over; a shortcut that does something unexpected (sidebar instead of bold) feels like a bug.
4. **Word count** (whole document and the current chapter, without commands and comments, optionally including footnotes). *Why:* theses and papers have word limits, and Overleaf has this in its menu. Students look for it right before submitting.
5. **Keyboard shortcut overview** (`?` or Ctrl+/ in the palette), generated from the command registry. *Why:* shortcuts are in tooltips, but there is no single place to learn them. It would also explain Esc, Tab to leave the editor.
6. **"Recompile from scratch" / clean build output.** *Why:* the first thing experienced users try when references or the table of contents are stuck ("Label(s) may have changed"). Overleaf offers it next to Recompile. Today you have to delete `.kerntex/out` by hand.
7. **"Ready to submit?" check** before *Export clean ZIP* or *Export PDF*: undefined references or citations, `??` in the PDF, overfull boxes over a few pt, missing fonts, TODO markers, an empty `\author`. *Why:* students hand in PDFs with "??" all the time. KernTeX already has all the diagnostics, so this is only a summary at the right moment.
8. **Automatic local snapshots** (on every successful compile, kept for N days, browsable like a short history and restorable per file), independent of Git. *Why:* Overleaf's history is a safety net that beginners rely on without knowing Git. The Git panel helps those who already use Git; snapshots protect everyone else from "I deleted half my chapter yesterday".
9. **Inline error lens:** show the first error's one-line hint as a widget right under the line in the editor, not only as an underline and in the panel. *Why:* together with finding #8, the error message appears where the student is looking. A jump to it from the toolbar status already exists.
10. **Narrow-window layout mode:** below ~900 px, show the editor and PDF as two tabs (like the phone layout) instead of three columns side by side. *Why:* laptops with split screens or docked windows are common. The compact phone layout already exists and could be reused for narrow desktop windows.

## Fixed in this pull request

- Toolbar: no overlap in narrow windows (≤ 820 px); the PDF page counter no longer wraps (`Toolbar.svelte`, `PdfView.svelte`).
- Contrast: `--text-faint` raised to 4.4:1 (light) and 4.9:1 (dark) (`app.css`).
- Command palette: commands can carry hidden `keywords` (SyncTeX, search, download, preferences, recompile …) (`commands.svelte.ts`, `CommandPalette.svelte`).
- Problems panel: messages without a hint now say so and point to the raw log (`ProblemsPanel.svelte`).
- Git panel: missing space in the no-remote card (`GitPanel.svelte`).
- Start screen: "Open folder" mentions `.typ` files too (`StartScreen.svelte`).
