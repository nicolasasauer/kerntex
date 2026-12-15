# Contributing to KernTeX

Thanks for helping! Bug reports, ideas and pull requests are all welcome.

Found a security problem? Please report it privately: see [SECURITY.md](SECURITY.md).

## Setup

See *Build from source* in the [README](README.md). In short:

```sh
npm install
npm run setup:tectonic
npm run tauri dev
```

For UI-only work, `npm run dev` serves the interface in a normal browser at http://localhost:1420 with an in-memory mock backend (`src/lib/mock/`). Add `?demo` to the URL to open the example project right away, or `?demo=problems` to also fill the problems panel with made-up warnings. `?demo=firstrun` simulates Tectonic's one-time package download on the first compile. To try the file watcher, run `__mock.externalEdit("main.tex", "new text")` in the browser console (pass `null` to delete the file). `?demo=signin` (or `__mock.requireSignIn()` in the console) makes the next pull/push ask for a Git sign-in; the password `wrong` is rejected. `?mobile` shows the Android UI; with `?mobile&nologin` no Git sign-in is saved, and cloning a URL that contains `private` then asks for one, and one that contains `broken` fails with a Git error; on the desktop too, *Import from GitHub* with a URL that contains `missing` fails as a repository that doesn't exist (*Sign in with GitHub* is confirmed after a few seconds, `__mock.denyGithub()` declines it).

## Project layout

| Path | What |
| --- | --- |
| `src-tauri/src/core/` | All domain logic in plain Rust (no Tauri): project files, compiling, log parsing, ZIP, settings, templates, Git (via the system `git`) |
| `src-tauri/src/commands.rs` | Thin Tauri command wrappers |
| `src-tauri/ffi/` | The same commands as a C library, without Tauri, for a Flutter shell ([docs/flutter.md](docs/flutter.md)) |
| `mobile/` | An experimental Flutter shell for Android around that library; `src/embed/` is its editor page ([docs/flutter.md](docs/flutter.md)) |
| `src-tauri/templates/` | New-project templates and the welcome project |
| `src/lib/` | Frontend state (`workspace.svelte.ts`), API, commands/shortcuts, CodeMirror setup, LaTeX knowledge base |
| `src/components/` | Svelte 5 components |
| `scripts/macos/` | The macOS menu bar end-to-end test (see below) |
| `scripts/` | Build and release helpers (Tectonic download, MSIX, version, release notes, screenshots, Android), and the tests for them and for some frontend modules (`*.test.mjs`) |

## Before you open a pull request

All of these must pass (CI runs them on Ubuntu, Windows and macOS):

```sh
npm run check          # svelte-check / TypeScript
npm run build
npm run test:scripts
cd src-tauri
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test             # end-to-end tests run where latexmk / Tectonic are available
```

Set `KERNTEX_TECTONIC=/path/to/tectonic` to run the Tectonic end-to-end test locally.

- Follow [DESIGN.md](DESIGN.md) — especially feedback within 100 ms, clear error messages, and both themes.
- For UI changes, check the result in light and dark mode (a screenshot in the PR helps), go through the relevant parts of [docs/ui-quality-checklist.md](docs/ui-quality-checklist.md), and run `npm run test:ui` (needs Playwright and axe-core, see *Screenshots*; it also runs in CI).
- New dependencies only when they clearly save work; justify each one in the PR description.
- Log-parser changes need a test with a real log excerpt.

## The macOS menu bar

On macOS the menu bar follows the platform's conventions (`src-tauri/src/core/menu.rs`): an app menu, native Edit and Window items, real ⌘ key equivalents. The workflow *macOS menu* (`.github/workflows/macos-menu.yml`) checks it on a GitHub-hosted Mac. It runs on pull requests that touch the menu or the command registry, on pushes to `main`, and by hand (*Actions → macOS menu → Run workflow*). It builds a debug `KernTeX.app`, starts it on the runner's fresh account (so the example project opens), and runs `scripts/macos/menu-e2e.sh`:

1. **Structure.** `scripts/macos/ax.js` reads the menu bar through the Accessibility API, and `scripts/macos/check-menu.mjs` compares it with the command registry: the menus and their order (app menu, File, Edit, View, Build, Git, AI, Preferences, Window, Help); About, Settings… (⌘,), Services, Hide, Quit in the app menu; Undo / Redo / Cut / Copy / Paste / Select All first in Edit; every command in its menu, in registry order, with the key equivalent its shortcut should give; no key equivalent used twice, and ⌘Q / ⌘H / ⌘M / ⌘W only for the system's items.
2. **Use.** ⌘A ⌘C in the editor copies (the web view only gets ⌘C through the native Edit → Copy); ⌘V pastes and ⌘S saves within a second (before autosave would); *File → Save (and compile)* clicked in the menu saves; *KernTeX → Settings…*, ⌘, and *KernTeX → About KernTeX* open their dialogs (checked through the focused element); ⌘Q quits.

**Reading a failure.** The step *Menu bar end to end* prints the menu bar as read on the Mac, every problem as an annotation (e.g. `File → Save (and compile): key equivalent none, expected ⌘S`), and a PASS / FAIL summary (also on the run's summary page). The artifact *macos-menu-e2e* holds `menu.json` (the raw dump), `app.log`, and a screenshot after each step. If the step *Allow UI scripting* fails, the runner image changed its Accessibility setup: that is an infrastructure problem, not a menu bug (see `scripts/macos/accessibility.sh`).

What it can't check: how the menu looks, behaviour with several windows, and anything that needs a person (Services, Dictation, the Help menu's search field).

## Screenshots

The images in the README (`docs/screenshots/`) and for the Microsoft Store (`docs/store/`, 1920×1080) are taken automatically from the browser mock, so they can be refreshed whenever the UI changes:

```sh
npm i --no-save playwright axe-core@4.14.0 && npx playwright install chromium   # once
npm run screenshots              # all scenes
npm run screenshots -- git dark  # only some
```

The scenes are defined in `scripts/screenshots.mjs`. The GitHub workflow *Screenshots* runs the same script (by hand, and after every release) and opens a pull request when the pictures changed.

## Style

- English in code, comments, commits and docs.
- Small, focused commits with an imperative subject line (“Add clean ZIP export”), body explaining *why* when it isn't obvious.
- Rust: `cargo fmt` (see `src-tauri/rustfmt.toml`). TypeScript/Svelte: 2-space indent, keep components small.
