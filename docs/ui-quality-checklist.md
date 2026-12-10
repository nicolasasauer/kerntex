# UI quality checklist

KernTeX should feel like a finished editor — calm, predictable and quiet, on the level of VS Code, Zed or Overleaf — and never like a quick prototype. This list turns that into checks. It complements [DESIGN.md](../DESIGN.md), which stays the binding short version; this file is the long one that reviewers and contributors tick off.

**How to use it.** For a UI change, go through the sections the change touches. Items marked **[auto]** are checked by `npm run test:ui` (`scripts/ui-stability.mjs`) or can be checked with the audit approach in [design-review-2026-12.md](design-review-2026-12.md); the rest need a look in the browser mock (`npm run dev`, `?demo`, `?demo=problems`, `?demo=firstrun`, `?demo=typst`, `?demo=agent`, `?demo=signin`, `?mobile`), in light and dark, at 700, 900, 1280 and 1920 px.

**Sources** (abbreviated in brackets after each item):

| Tag | Source |
|---|---|
| WCAG | [WCAG 2.2](https://www.w3.org/TR/WCAG22/), level AA (criterion number given) |
| Fluent | [Microsoft Fluent 2](https://fluent2.microsoft.design/) and the [Windows app design guidelines](https://learn.microsoft.com/windows/apps/design/) |
| HIG | [Apple Human Interface Guidelines](https://developer.apple.com/design/human-interface-guidelines/) (macOS) |
| M3 | [Material Design 3](https://m3.material.io/) (Android) |
| NN | [Nielsen's 10 usability heuristics](https://www.nngroup.com/articles/ten-usability-heuristics/) (number given) |
| UX | [Laws of UX](https://lawsofux.com/) (law named) |
| VSC | [VS Code UX guidelines](https://code.visualstudio.com/api/ux-guidelines/overview) and its behaviour as reference editor; Zed and Linear as references for calm chrome |
| GTK | [GNOME Human Interface Guidelines](https://developer.gnome.org/hig/) (Linux) |
| CWV | Web performance practice: [Core Web Vitals](https://web.dev/articles/vitals) (CLS, INP), RAIL |
| KT | Our own rule, from KernTeX reviews (not on any of the lists above) |

---

## 1. Stability: nothing moves unless the user moves it

The single most visible sign of an unfinished UI is a control that jumps.

- [ ] **A control never moves when it is clicked or pressed.** Press feedback is a colour change (background, border), never `transform: scale()`, a border width change or a padding change. **[auto]** [KT, Fluent "pressed state", HIG]
- [ ] **A control never moves when its own state or label changes** — Compile ↔ Stop, a toggle on ↔ off, a tab selected ↔ not. Buttons whose label changes get a fixed width sized for the longest label. **[auto]** [KT, CWV CLS]
- [ ] **A selected item doesn't change its font weight** (bold changes the width and pushes its neighbours). Selection is shown by colour, fill or an indicator line. **[auto]** [KT]
- [ ] **Live status has a fixed slot.** Text that updates while work runs (compile stage, download counts, elapsed time, Git progress) lives in a box whose position doesn't depend on its content; it truncates rather than pushes. Nothing around it moves. **[auto]** [KT, CWV CLS]
- [ ] **Numbers that tick use tabular figures** (`font-variant-numeric: tabular-nums`) and a minimum width (e.g. `9.9 s` → `10 s`). [KT, Fluent typography]
- [ ] **No layout shift when content arrives**: placeholders reserve the space of what loads (PDF pages, lists, details). [CWV CLS]
- [ ] **Hover never changes layout** — no borders or icons appearing that add width; hidden row actions take their space even when invisible (`visibility`/`opacity`, not `display`). [KT, VSC]
- [ ] **Panels resize without reflowing the toolbar.** Opening or closing the sidebar, PDF or problems panel changes the panes, never the toolbar. **[auto]** [KT]
- [ ] **Focus doesn't change shape.** The focus ring is an outline that adds no size. [WCAG 2.4.7, KT]
- [ ] **Dialogs measure their final size once.** A dialog doesn't grow when an async part loads; reserve its space or show a skeleton. [KT]

## 2. Layout, spacing and visual consistency

- [ ] **Spacing comes from the scale** in `src/app.css` (`--space-*`: 2, 4, 6, 8, 12, 16, 20, 24, 32 px). No other values. [Fluent "spacing ramp", M3 "4dp grid", KT]
- [ ] **One control height**: buttons, inputs, selects, segmented controls and icon buttons are `--control-h` (28 px); small variants `--control-h-sm`, large `--control-h-lg`. Things side by side line up. [Fluent "size", VSC]
- [ ] **Type comes from the scale** (`--text-xs` … `--text-2xl`; 13 px body) and three weights (400, 500, 600). 11 px only for uppercase section labels and badges. [Fluent "type ramp", HIG typography, M3 type scale]
- [ ] **Radii come from the scale** (`--radius-xs` 4, `--radius-sm` 6, `--radius` 8, `--radius-lg` 12, `--radius-full`): xs for badges and `kbd`, sm for controls and rows, md for cards and menus, lg for dialogs. Nested corners: inner radius = outer radius − padding. [Fluent "shapes", M3 shape scale]
- [ ] **Elevation has three levels**: `--shadow-sm` (raised controls), `--shadow-md` (menus, popovers, toasts), `--shadow-lg` (dialogs). Dark mode uses stronger shadows plus a border, not lighter surfaces alone. [Fluent "elevation", M3 elevation]
- [ ] **Colours only from tokens** (DESIGN.md §5). Status colours as text use the `*-text` variants (`--danger-text`, `--warning-text`, `--success-text`, `--info-text`), which meet 4.5:1. [WCAG 1.4.3, KT]
- [ ] **Few accent colours**: one accent (blue) for primary actions, selection and focus; red/amber/green/blue only for meaning (error, warning, success, info). [DESIGN.md §6, UX "Von Restorff effect"]
- [ ] **Alignment**: panel headers in the same row have the same height (`--panel-head-h`), so their bottom borders form one line across sidebar, editor tabs and PDF bar. [KT, UX "Law of Common Region"]
- [ ] **Grouping by proximity**, not by boxes: fewer borders and cards; a divider only between groups that are really separate. [UX "Law of Proximity", Zed/Linear]
- [ ] **Density**: dense where people work (tree, tabs, problems), roomy where they decide (start screen, dialogs). [VSC, Fluent]

## 3. Shared components and their states

Every interactive element has all of these states, visibly different in both themes:

| State | Rule |
|---|---|
| Rest | Clear affordance: a button looks clickable, a label doesn't. [NN 4, HIG] |
| Hover | `--hover` background or a stronger border, within `--dur-fast`. [Fluent] |
| Pressed | `--pressed` background (primary: `--accent-pressed`); no scale. [Fluent, KT] |
| Focus (keyboard) | 2 px `--accent` outline via `:focus-visible`, never removed without a replacement. [WCAG 2.4.7, 2.4.11] |
| Selected / on | Colour or indicator, not weight; toggles use `aria-pressed`, tabs `aria-selected`, radios `aria-checked`. [WCAG 4.1.2, KT] |
| Disabled | 45–50 % opacity, no hover reaction, tooltip says why when it isn't obvious. [HIG, NN 1] |
| Busy | Spinner or progress in place, the control keeps its size. [NN 1, KT] |

- [ ] **Use the shared classes** (`app.css`): `.btn` (+ `primary`, `danger`, `ghost`), `.icon-btn` (toggles: `aria-pressed`), `.seg` (segmented control / filter), `.section-label`, `.count-badge`, `.input`, `.switch`, `kbd`. A component-local look-alike needs a reason. [KT]
- [ ] **Tabs** (sidebar, editor, bottom panel): underline indicator, same height and same look everywhere; the strip doesn't change when the selection changes. **[auto]** [VSC, Fluent "tab list"]
- [ ] **Segmented controls** for 2–4 exclusive options (theme, severity filter): one box, selected segment raised. [HIG "segmented control", Fluent]
- [ ] **List rows** (tree, Git changes, problems): `--row-h`, `--radius-sm`, hover/pressed/selected backgrounds, text truncates with the full path in a tooltip. [VSC]
- [ ] **Dialogs**: `Modal.svelte`; title 15 px semibold; close button top right with "Close (Esc)"; primary action bottom right (Windows/Linux) or last (macOS order may differ — see §11); Esc closes; focus trapped inside; focus returns to the opener. [WCAG 2.1.2, 2.4.3, HIG, Fluent]
- [ ] **Menus and context menus**: `--shadow-md`, keyboard navigable (arrows, Enter, Esc), shortcuts right-aligned in `--text-faint`, destructive items last and red. [HIG, Fluent, VSC]
- [ ] **Toasts**: only for results of something the user did or something that happened in the background; never for errors that need action (those go where the problem is); don't cover the control the user is using. [NN 1, M3 "snackbar"]
- [ ] **Tooltips**: on every icon-only button, with the shortcut; appear after a short delay, never cover the thing they describe, are dismissable (Esc) and don't vanish when the pointer moves onto them. [WCAG 1.4.13, DESIGN.md §4]
- [ ] **One icon set**: Lucide only (inline SVGs only where Lucide's own path is animated, e.g. the Git branch). Sizes: `--icon` 16 px in toolbars and headers, `--icon-sm` 14 px inline with text, 13 px in 12 px text. Same stroke width everywhere. [KT, Fluent "iconography"]

## 4. Keyboard and focus

- [ ] **Everything works with the keyboard**: every action reachable by Tab/arrows or a shortcut, every command in the palette (`Ctrl+K`). [WCAG 2.1.1, DESIGN.md §4]
- [ ] **No keyboard traps**; the editor's Tab is documented (Esc, then Tab leaves it). [WCAG 2.1.2]
- [ ] **Focus order follows the visual order**: toolbar → sidebar → editor → PDF → bottom panel. [WCAG 2.4.3]
- [ ] **Visible focus on every focusable element**, including splitters, rows, tabs and the PDF; the focus ring isn't hidden behind another element. [WCAG 2.4.7, 2.4.11 (focus not obscured)]
- [ ] **Groups use roving tabindex**: a radio group, tab list or segmented control is one Tab stop; arrows move inside. [WAI-ARIA APG]
- [ ] **Dialogs put focus on the right element** (the first field, or the selected option of a group — not an unselected one that then looks chosen). [WCAG 2.4.3, KT]
- [ ] **Shortcuts follow platform conventions** and don't clash with common editor shortcuts (Ctrl+B = bold in most editors). [HIG, Fluent, VSC]
- [ ] **Single-key shortcuts** only when focus is in a list, or can be turned off. [WCAG 2.1.4]

## 5. Pointer, touch and hit targets

- [ ] **Targets at least 24 × 24 px** (or 24 px spacing around a smaller one); 28 px is our default; 44 px (HIG) / 48 dp (M3) on touch. **[auto: audit]** [WCAG 2.5.8, HIG, M3]
- [ ] **Clicks act on release**, so a press can be cancelled by moving away. [WCAG 2.5.2]
- [ ] **Drag has an alternative** (resizable panels can also be toggled; files can be added via a button). [WCAG 2.5.7]
- [ ] **Drag & drop shows where it lands**: drop target highlighted, invalid targets refuse visibly, Esc cancels. [HIG, Fluent]
- [ ] **Splitters** have a wider grab area than their visible line, the resize cursor, and a double-click or keyboard way to reset. [VSC]
- [ ] **No hover-only functions on touch** (Android: row actions always visible). [M3]

## 6. Motion

- [ ] **150–250 ms**: `--dur-fast` (150) for colour, `--dur` (180) for state changes, `--dur-slow` (240) for panels and dialogs; one easing (`--ease`). [DESIGN.md §7, Fluent "motion", M3 "easing and duration"]
- [ ] **Motion only where it orients** (a panel opening, a PDF cross-fade, a toast entering); not on hover, not on every number change, no bounce or overshoot in desktop chrome. [DESIGN.md §7, UX "Doherty threshold"]
- [ ] **Reduce motion**: with `prefers-reduced-motion`, durations are 0 and indeterminate bars become static. [WCAG 2.3.3, HIG]
- [ ] **Nothing flashes** more than three times a second. [WCAG 2.3.1]
- [ ] **Spinners only after ~300 ms** for operations that are usually faster, to avoid flicker. [UX "Doherty threshold", NN 1]

## 7. States: empty, loading, error, offline

- [ ] **Empty states say what goes here and how to get it** (one sentence plus the action), e.g. "Compile to check your document for problems." [NN 10, M3]
- [ ] **Loading states** show what is loading, in place, at the final size (skeleton or spinner in a reserved box). [NN 1, CWV]
- [ ] **Long operations show progress**: stage, counts, elapsed time, a way to cancel. [DESIGN.md §2, NN 1, NN 3]
- [ ] **Errors say where, what and how to fix** (DESIGN.md §3); the unknown case says so honestly and points to the raw log. [NN 9]
- [ ] **Offline / no network** (Tectonic package download, Git): a clear message naming the network as the cause, and what still works. [NN 9, KT]
- [ ] **Success is quiet**: a check mark and a word, not a celebration. [KT, Zed/Linear]

## 8. Text, truncation and microcopy

- [ ] **Truncated text has a tooltip** with the full text (file names, paths, status). **[auto: audit]** [VSC, WCAG 1.4.13]
- [ ] **Truncate in the middle for paths** where the end matters (`chapters/…/intro.tex`), at the end for prose. [HIG]
- [ ] **No text clipped without an ellipsis**, no text overlapping other elements at 700 px. **[auto: audit]** [KT]
- [ ] **Consistent wording**: one term per concept ("Compile", not "Build"/"Run"; "Commit & Push", not also "Save & Push"; "Problems", "Raw log", "Build details"). Keep a glossary when translating. [NN 4]
- [ ] **Sentence case** for buttons, menu items, headings; Title Case nowhere; uppercase only for small section labels. [Fluent "writing", M3, GTK]
- [ ] **Buttons are verbs** ("Compile", "Commit & Push", "Load version on disk"), dialogs' buttons say what happens, never just "OK"/"Yes". [HIG, Fluent]
- [ ] **Plain, calm tone**: no exclamation marks except greetings, no blame ("Couldn't find …", not "You entered an invalid …"), no jargon without a hint. [Fluent "voice", NN 2]
- [ ] **Ellipsis "…" on commands that ask for more input** before acting ("Add files…", "Open folder…"). [HIG, Fluent]
- [ ] **Numbers and units**: "2 files · 4.5 MB", correct singular/plural, a non-breaking space between number and unit. [KT]

## 9. Accessibility beyond keyboard

- [ ] **Contrast**: text 4.5:1 (large text 3:1), icons and control borders that carry meaning 3:1, focus ring 3:1 — in both themes. **[auto: audit]** [WCAG 1.4.3, 1.4.11]
- [ ] **Colour is never the only signal**: severity has an icon and a word; Git status has a letter; diff has +/−. Check with a colour-blindness simulation (deuteranopia, protanopia). [WCAG 1.4.1]
- [ ] **Names and roles**: every control has an accessible name (`aria-label` for icon-only), tabs/radios/toggles expose their state. **[auto: audit]** [WCAG 4.1.2]
- [ ] **Status messages are announced** (`role="status"`, `aria-live="polite"`) without moving focus: compile status, toasts, Git progress. [WCAG 4.1.3]
- [ ] **Zoom and text size**: usable at 200 % browser/WebView zoom and with the OS text size increased; nothing clipped at 320 CSS px for reflowable content (dialogs, start screen). [WCAG 1.4.4, 1.4.10]
- [ ] **Text spacing**: no loss of content when line height is 1.5 and letter spacing 0.12 em. [WCAG 1.4.12]
- [ ] **Headings and landmarks**: dialogs have a title, panels have labelled regions, the start screen has a heading structure. [WCAG 1.3.1, 2.4.6]
- [ ] **Screen reader pass** (NVDA on Windows, VoiceOver on macOS, Orca on Linux, TalkBack on Android) for: open project, compile, read the first error, jump to it. [WCAG, platform guides]
- [ ] **Consistent help**: the help entry points (About, Report a problem, palette) are in the same place on every screen. [WCAG 3.2.6]
- [ ] **No redundant entry**: data the user typed once (Git name, remote URL) isn't asked again. [WCAG 3.3.7]
- [ ] **Accessible authentication**: sign-in can use paste and password managers; no cognitive tests. [WCAG 3.3.8]

## 10. Error prevention and recovery

- [ ] **Undo for everything that edits text**, including quick fixes and AI edits (one undo step each). [NN 3]
- [ ] **Unsaved changes are protected**: closing a tab, the project or the app with unsaved edits asks or saves; external changes never overwrite silently. [NN 5, DESIGN.md §9]
- [ ] **Destructive actions** go to the trash, or confirm with the consequence spelled out, the safe option focused. [NN 5, HIG]
- [ ] **Inputs validate while typing** where it helps (file names, remote URLs) and say what is wrong next to the field. [NN 5, WCAG 3.3.1, 3.3.3]
- [ ] **Recognition over recall**: recent projects, recent commands, suggestions for file names and labels. [NN 6]

## 11. Platform conventions

- [ ] **Windows**: Segoe UI Variable, Fluent-like controls, dialog buttons "Primary, Cancel" right-aligned, `Ctrl` shortcuts, title-bar dark mode follows the theme. [Fluent]
- [ ] **macOS**: `⌘` shortcuts shown with symbols, app menu with About/Settings/Quit, Settings via `⌘,`, dialog buttons with the default on the right, no menu bar duplicated in the window. [HIG]
- [ ] **Linux**: works with both light and dark GTK themes, system font, no dependency on a specific desktop. [GTK]
- [ ] **Android**: 48 dp targets, system back closes dialogs and panels before leaving, edge-to-edge with safe areas, no hover-only UI, the IME doesn't cover the focused input. [M3]
- [ ] **Native dialogs** for open/save/folder pickers. [HIG, Fluent]

## 12. Windows, DPI and resizing

- [ ] **Every width from 700 to 1920 px works** (and the phone layout below): no horizontal page scroll, no overlap, priority-based hiding (labels → secondary info → icons) instead of wrapping. **[auto: audit]** [KT, Fluent "responsive"]
- [ ] **HiDPI**: crisp at 100, 125, 150, 200 % scaling; 1 px borders stay 1 px; icons are SVG. [Fluent, HIG]
- [ ] **Multi-monitor**: dialogs and menus open on the window's screen; moving between screens with different scaling re-renders the PDF sharply. [Fluent]
- [ ] **Window state**: size, position, panel sizes restored on the next start. [VSC]

## 13. Performance and jank

- [ ] **Feedback within 100 ms** for every input (DESIGN.md §1); interaction to next paint under 200 ms. [UX "Doherty threshold", CWV INP]
- [ ] **Typing latency**: no noticeable delay in a 5,000-line file, with completion and spell checking on. [DESIGN.md §8, VSC]
- [ ] **PDF scrolling at 60 fps**; pages render lazily without blank flashes; zoom keeps the scroll anchor. [KT]
- [ ] **No long tasks on the main thread** during compile updates (status events are throttled). [CWV]
- [ ] **Animations use `transform`/`opacity` only** (no layout-triggering properties). [CWV]

## 14. Discoverability and onboarding

- [ ] **The first screen answers "what can I do here"** (start screen actions, example project). [NN 6, NN 10]
- [ ] **Every feature is in the command palette**, with keywords for common synonyms. [DESIGN.md §4, VSC]
- [ ] **Tooltips name the shortcut**, menus show it. [DESIGN.md §4]
- [ ] **Progressive disclosure**: advanced options behind a section or "More", not in the main toolbar. [UX "Hick's law", NN 8]
- [ ] **No more than ~7 visible items per toolbar group.** [UX "Miller's law", "Hick's law"]

## 15. Dark mode parity

- [ ] **Designed, not inverted**: every surface, border, shadow, status colour and syntax colour has its own dark value. [DESIGN.md §5, HIG "dark mode"]
- [ ] **Same hierarchy in both themes**: selected, hover and disabled states are as clearly distinguishable in dark as in light (check segmented controls and selected rows especially — low-contrast fills disappear in dark). [KT]
- [ ] **No pure black or pure white** surfaces; elevation in dark shown by slightly lighter surfaces plus borders. [M3, HIG]
- [ ] **Images and the PDF** don't glare: PDF background and figure previews have a dark frame. [DESIGN.md §5]

## 16. Localisation readiness

- [ ] **No text in images**; strings in one place (preparing the UI translations on the roadmap). [Fluent "globalization"]
- [ ] **Room for 30–40 % longer text** (German): labels truncate or wrap gracefully; fixed widths only where the longest translation fits. [Fluent, KT]
- [ ] **No concatenated sentences** from fragments; plurals via a plural function. [Fluent]
- [ ] **Dates, numbers, sizes** formatted with the locale. [Fluent, HIG]

## 17. Notifications and background work

- [ ] **Background events are visible but not loud**: Git pull results, external file changes, AI assistant edits appear in context (the file, the tab), with a toast only as a summary. [NN 1, KT]
- [ ] **No notification storms**: repeated events are merged ("3 files changed"). [KT]
- [ ] **Everything that runs can be seen and stopped** (compile, Git, downloads, AI assistant connection). [NN 3]

---

## Tells of generic AI-generated UI

Patterns that make an interface look generated rather than designed. Avoid them; a reviewer who spots one should ask for a reason.

1. **Gradients and glows** on buttons, headers or text, especially purple-to-blue; glassmorphism blur on surfaces that don't overlap anything.
2. **Everything is a card**: rounded boxes with shadows nested in rounded boxes with shadows; borders around every group.
3. **Emoji as icons** in buttons and headings (🚀 ✨ 🎉), or a mix of icon sets and sizes.
4. **Oversized radii everywhere** (16–24 px on small controls) and pill shapes for things that aren't tags.
5. **Inconsistent scales**: 9 different radii, 7 icon sizes, gaps of 3/5/6/7/10/14 px side by side — the values of whoever wrote each component.
6. **Bouncy or springy animations** on hover and press, `scale(0.95)` on every button, staggered fade-ins of list items.
7. **Weight changes on selection** (tabs and chips go bold), so things jitter.
8. **Status text that pushes controls around** while something runs.
9. **Too many accent colours**: every section its own colour, coloured icons for decoration.
10. **Marketing tone in the product**: "Supercharge your writing!", "Magic", exclamation marks, "Oops!" errors, celebratory toasts for routine actions.
11. **Fake precision**: percentages that aren't real, progress bars that restart, "Almost there…".
12. **Centred everything** — centred text in lists and forms, hero-style layouts inside a tool.
13. **Low-contrast grey on grey** "for elegance", placeholder text as label.
14. **Decorative illustrations and badges** ("NEW", "PRO", "AI") with no function.
15. **Default component-library look** left untouched (same shadows, same blue, same spacing as every template).
16. **Hover-only discoverability** for important actions; tooltips as the only label for unfamiliar icons.
17. **Generic copy**: "Something went wrong", "Error", "Success!", "Click here".
18. **Ragged alignment**: header bottoms that don't line up across columns, baselines that differ between icon and text, icons not optically centred.
