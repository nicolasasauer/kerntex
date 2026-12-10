# Design review — December 2026

**Goal:** KernTeX should look modern, professional and calm, like a polished editor (VS Code, Zed, Overleaf), with no UI quirks — nothing that looks improvised. This review checks the UI against [ui-quality-checklist.md](ui-quality-checklist.md), fixes the worst quirks, and proposes a tighter design system, applied to three central areas as a sample. It follows the [usability review](usability-review-2026-12.md) (PR #110), which looked at workflows; this one looks at the craft of the UI itself.

## How it was checked

- **The browser mock** (`npm run dev`) in Chromium via Playwright, in every demo mode: start screen, `?demo`, `?demo=problems`, `?demo=firstrun`, `?demo=typst`, `?demo=agent` (with an AI assistant connected), `?demo=signin` — each in light and dark, at 700, 900, 1280 and 1920 px (56 combinations), with a screenshot of each that was looked at by hand.
- **Automatic checks in each combination:** controls smaller than 24 × 24 px, controls without a name, truncated text without a tooltip, text clipped without an ellipsis, horizontal page scroll, text contrast against the real (blended) background, the computed radii, font sizes, weights, gaps, shadows, transition durations and icon sizes in use (to see how many different values there are), and a Tab walk through the main window checking that each stop shows a focus ring.
- **Interaction quirks:** the bounding boxes of all toolbar controls, sidebar tabs and problems-panel controls were recorded, then each toggle, tab and filter was clicked (and each main button pressed and held) and the boxes compared. During a compile, and during a first-run build with package downloads, the boxes were sampled every 40–50 ms.
- **Not covered:** the native shells (title bar, native menus, file dialogs), real Tectonic/Git timings, screen readers (a pass with NVDA/VoiceOver is on the open list), and the Android UI beyond its CSS.

The tests that came out of this are in `scripts/ui-stability.mjs` (`npm run test:ui`, also a CI job). The before/after pictures are taken with `node scripts/design-review-shots.mjs before|after`.

Severity: **high** = visible in normal use and makes the app look unfinished; **medium** = noticeable on a closer look or for some users; **low** = polish. ✅ = fixed in this pull request. *#110* = fixed by the usability-review PR.

## Summary

| # | Finding | Checklist | Sev. | Status |
|---|---|---|---|---|
| 1 | **The Compile button jumps sideways while compiling.** It is centred together with the status next to it, so every status text change moves it. At 1280 px it took 3 positions in a normal build (up to 105 px apart); during a first-run build with downloads it took **15 different positions** in 9 seconds. The project name on the left was squeezed to "Welcome to KernT…" and back as the status grew. | §1 | high | ✅ |
| 2 | **Buttons shrink when pressed** (`transform: scale(0.92–0.97)`): the icon buttons lose 2 px each way, Compile 3 px. In an editor, where people click the same button repeatedly, this reads as wobble. | §1, §3 | medium | ✅ (toolbar, panels, dialogs; rest in rollout) |
| 3 | **The sidebar tabs change when you switch between Files and Git.** On the Files tab the strip shows icons only (its five tools leave too little room), on the Git tab it shows "FILES" and "GIT" labels. The Files tab grows from 28 to 64 px and the Git tab moves 36 px. | §1, §3 | medium | ✅ |
| 4 | **Problems-panel chips jitter.** The selected chip turns bold, so it gets 1–2 px wider and pushes the chips next to it on every click. Switching to *Build details* also hides the filter chips; at 700 px this scrolled the whole window 22 px sideways (the toolbar's logo moved to x = −12). | §1 | medium | ✅ |
| 5 | **"Problems" twice** — as the panel title and as the first view tab next to *Build details* / *Raw log* (also #110). | §8 | low | ✅ |
| 6 | **Too many different values:** 9 border radii (2, 4, 5, 6, 8, 10, 12, 14 px, 999), 7 icon sizes (12, 13, 14, 15, 16, 17, 22), 9 gap sizes, four font weights (700 for some labels), controls 26, 28, 30 and 35 px high next to each other. There was no spacing or type scale, so every component picked its own. | §2 | medium | ✅ tokens; applied to 3 areas |
| 7 | **Status colours as text were below 4.5:1** in light mode: warning count 2.9:1, the connected-AI pill "Claude Code" 3.1:1, info count 4.2:1. Faint text (zero counts, line numbers) 2.6:1 (*#110* raises `--text-faint`). | §9 | medium | ✅ `--*-text` tokens / *#110* |
| 8 | **Dark mode: the selected segment of the theme switch was nearly invisible** — `--surface-raised` on `--surface-2` differ by 2 % lightness. | §15 | medium | ✅ |
| 9 | **Settings opened with the focus ring on "System"** even when "Dark" was selected, so it looked like the current choice (also #110). | §4 | low | ✅ |
| 10 | **The PDF toggle and file-tree toggle** used a `.on` class with no accessible state; screen readers didn't know whether the panel was shown. | §9 | low | ✅ `aria-pressed` |
| 11 | **Narrow windows:** the status ran under the export icon at 700 px and "Page 1 / 4" wrapped (*#110*); toasts cover the bottom panel's header at 700 px. | §12 | medium | ✅ / *#110* / open |
| 12 | **Editor tab close buttons are 22 × 22 px**, under the 24 px minimum (WCAG 2.5.8). | §5 | low | open |
| 13 | **The splitters' focus state** is the same 1 px line in accent colour — hard to see. | §4 | low | open |
| 14 | Several segmented groups (new-project format and template, theme switch) are one Tab stop *per option* and don't react to arrow keys (also #110). | §4 | low | open |

**Good already:** every control has an accessible name; the Tab order is sensible; no JavaScript errors in any mode; no horizontal page scroll at any width (after #110); motion respects "reduce motion"; one icon set (Lucide) throughout, with a single inline exception for the animated Git branch; the first-run download status is honest (no fake percentage); dark mode is designed, not inverted.

## Before and after

### 1. Toolbar during a first-run build

The dashed line marks where *Compile* is when idle. Before, the button wanders with the status text; after, it has one place and the status truncates in its own slot (full text in the tooltip).

**Before** (1280 px, light)

![Toolbar before](design-review/before-toolbar-light.png)

**After**

![Toolbar after](design-review/after-toolbar-light.png)

At 900 px (dark) — before / after:

![Toolbar before, dark](design-review/before-toolbar-dark.png)
![Toolbar after, dark](design-review/after-toolbar-dark.png)

### 2. Sidebar: Files and Git tab

Before, the tab strip changes between the two tabs; after, it is the same on both (labels shown only when the sidebar is wider than 300 px, whatever the tab).

| Before | After |
|---|---|
| ![](design-review/before-sidebar-light.png) | ![](design-review/after-sidebar-light.png) |
| ![](design-review/before-sidebar-dark.png) | ![](design-review/after-sidebar-dark.png) |

### 3. Problems panel and dialogs

One header row: collapse button, the panel's views as underline tabs (the same pattern as the sidebar, with the counts in the *Problems* tab), and the severity filter as a segmented control on the right, which keeps its icons when the panel gets narrow.

| Before | After |
|---|---|
| ![](design-review/before-problems-light.png) | ![](design-review/after-problems-light.png) |
| ![](design-review/before-problems-dark.png) | ![](design-review/after-problems-dark.png) |
| ![](design-review/before-dialog-dark.png) | ![](design-review/after-dialog-dark.png) |

Whole window: [before light](design-review/before-window-light.png) · [after light](design-review/after-window-light.png) · [before dark](design-review/before-window-dark.png) · [after dark](design-review/after-window-dark.png)

## Measured after the changes

| Check | Before | After |
|---|---|---|
| Compile button positions during a build (1280 / 1920 / 700 px) | 3 / 3 / 2 | 1 / 1 / 1 |
| … during a first-run build with downloads | 15 | 1 |
| Controls that change size when pressed | all `.btn`, `.icon-btn`, palette, brand | none in the tested set |
| Sidebar tabs moved by switching Files ↔ Git | 2 of 2 | 0 |
| Problems controls moved by selecting a filter | 2–6 per click | 0 |
| Horizontal window scroll on *Build details* at 700 px | 22 px | 0 |
| Status-colour text below 4.5:1 (light, excluding `--text-faint`) | 3 | 0 |

`npm run test:ui` checks the first four rows (plus the theme switch in Settings). On `main` the tests fail; with this pull request they pass.

## Design direction

### Tokens (in `src/app.css`)

The existing colour tokens stay. New, and documented in the checklist:

| Group | Tokens | Values |
|---|---|---|
| Spacing | `--space-0_5` … `--space-8` | 2, 4, 6, 8, 12, 16, 20, 24, 32 px — a 4 px grid plus 2 and 6 for dense chrome |
| Type | `--text-xs` … `--text-2xl`, `--weight-regular/medium/semibold` | 11, 12, **13**, 15, 20, 28 px; 400, 500, 600 (no 700 in chrome) |
| Sizes | `--control-h-sm/-h/-h-lg`, `--row-h`, `--toolbar-h`, `--panel-head-h`, `--icon-sm`, `--icon` | 24, **28**, 32; 26; 46; 36; 14, 16 |
| Radii | `--radius-xs/-sm/(md)/-lg/-full` | 4, 6, 8, 12, 999 |
| Elevation | `--shadow-sm/-md/-lg` | raised control / menu, popover, toast / dialog |
| Motion | `--dur-fast/--dur/--dur-slow`, `--ease` | 150 / 180 / 240 ms; all 0 with reduce motion |
| Colour additions | `--danger-text`, `--warning-text`, `--success-text`, `--info-text`, `--accent-pressed` | text-safe status colours (≥ 4.5:1 on `--surface` and `--surface-2`), the primary button's pressed fill |

### Shared components

- **`.btn`** — 28 px, medium weight, colour-only hover and press (primary: `--accent-hover`, `--accent-pressed`), disabled without hover.
- **`.icon-btn`** — 28 × 28 px, colour-only press; toggles use `aria-pressed="true"` and show the accent colour.
- **`.seg`** — segmented control for 2–4 exclusive choices; selected segment raised with `--shadow-sm` and a hairline; no weight change. Used by the theme switch and the problems filter.
- **Underline tabs** — sidebar and bottom panel now share one look: 2 px indicator, muted → full text colour, same height (`--panel-head-h`), so the headers of sidebar, editor and bottom panel line up.
- **`.section-label`**, **`.count-badge`** — the small uppercase heading and the count pill, with tabular digits.
- **Dialogs** (`Modal.svelte`) — `--radius-lg`, 15 px semibold title, token spacing, focus on the selected option of a radio group.

### Applied in this pull request

1. **Toolbar and status** (`Toolbar.svelte`): Compile alone in the middle column at a fixed width (Compile and Stop share one box); the status in its own slot at the start of the right column, which truncates in a set order (detail, then download count, then stage; glyph and time always stay) with the full text as a tooltip; elapsed time in tabular digits with a minimum width. Below 900 px the left column gets a fixed width so the status has room; below 1440 px the palette button shows only its icon and shortcut. Icons 16 px; a divider separates document actions from app settings.
2. **Sidebar** (`SideTabs.svelte`, `FileTree.svelte`, `GitPanel.svelte`, `App.svelte`): tab labels depend on the sidebar width (a container on the sidebar), not on the current tab's tools; same header height and tool sizes on both tabs; *Show generated files* is a real toggle (`aria-pressed`).
3. **Problems panel and dialogs** (`ProblemsPanel.svelte`, `Modal.svelte`, `SettingsDialog.svelte`): see above; text-safe status colours for counts.

No behaviour was changed: the same actions, commands and shortcuts. The view tabs of the problems panel now also open the panel when it is collapsed.

## What a full rollout involves

The tokens and shared classes are in place; the remaining work is applying them everywhere and removing the local look-alikes. Size, measured by raw pixel values in component styles: **711 in 32 components** on `main`, 651 after this PR (the rest of the 3 sample areas are icon sizes, borders and one-off measurements that legitimately stay raw).

| Step | What | Size |
|---|---|---|
| 1 | Replace raw spacing, radii, font sizes and durations with tokens in the remaining components: GitPanel (68 raw values), MobileStart (41), MergeDialog (40), StartScreen (35), App (33), McpDialog (31), BuildDetails (27), GitAccountsDialog (26), EditorPane (25), NewProjectDialog, AboutDialog, PdfView, Toasts, CloneDialog, ContextMenu, GitSignInDialog, FilePreview, KeyBar, CommandPalette, GitDiff, ConflictDialog, TreeNode, DiffTable. Mostly mechanical; each needs a light/dark look at 700 and 1280 px. | ~500 values, 2–3 days |
| 2 | Remove the remaining press-scale effects (StartScreen cards, NewProjectDialog, MobileStart, KeyBar) — on Android replace them with a ripple-like fill (M3). | half a day |
| 3 | Unify icon sizes to 14/16 px (today 12–22 px) and component-local segmented groups (NewProjectDialog format/template) onto `.seg` with roving tabindex and arrow keys (finding 14). | 1 day |
| 4 | Editor tab bar: 24 px close targets (finding 12), `--panel-head-h`, the same tab component as sidebar and bottom panel. Context menu and command palette: `--shadow-md`, token spacing. | 1 day |
| 5 | Open findings: toasts above the bottom panel in narrow windows (11), visible splitter focus (13), a screen-reader pass (NVDA, VoiceOver, Orca), 200 % zoom pass. | 1–2 days |
| 6 | Extend `npm run test:ui` with the static audit used here (target size, names, contrast, truncation without tooltip, distinct token values per page) so regressions show up in CI. | 1 day |

**In total about 7–9 working days**, best done area by area in small pull requests (each with before/after screenshots from `scripts/design-review-shots.mjs`), so it doesn't collide with feature work. Nothing in it touches application logic.
