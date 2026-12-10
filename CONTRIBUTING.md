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

For UI-only work, `npm run dev` serves the interface in a normal browser at http://localhost:1420 with an in-memory mock backend (`src/lib/mock/`). Add `?demo` to the URL to open the example project right away, or `?demo=problems` to also fill the problems panel with made-up warnings. `?demo=firstrun` simulates Tectonic's one-time package download on the first compile. To try the file watcher, run `__mock.externalEdit("main.tex", "new text")` in the browser console (pass `null` to delete the file). `?demo=signin` (or `__mock.requireSignIn()` in the console) makes the next pull/push ask for a Git sign-in; the password `wrong` is rejected. `?mobile` shows the Android UI; with `?mobile&nologin` no Git sign-in is saved, and cloning a URL that contains `private` then asks for one, and one that contains `broken` fails with a Git error (*Sign in with GitHub* is confirmed after a few seconds, `__mock.denyGithub()` declines it).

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
- For UI changes, check the result in light and dark mode (a screenshot in the PR helps), go through the relevant parts of [docs/ui-quality-checklist.md](docs/ui-quality-checklist.md), and run `npm run test:ui` (needs Playwright, see *Screenshots*; it also runs in CI).
- New dependencies only when they clearly save work; justify each one in the PR description.
- Log-parser changes need a test with a real log excerpt.

## Screenshots

The images in the README (`docs/screenshots/`) and for the Microsoft Store (`docs/store/`, 1920×1080) are taken automatically from the browser mock, so they can be refreshed whenever the UI changes:

```sh
npm i --no-save playwright && npx playwright install chromium   # once
npm run screenshots              # all scenes
npm run screenshots -- git dark  # only some
```

The scenes are defined in `scripts/screenshots.mjs`. The GitHub workflow *Screenshots* runs the same script (by hand, and after every release) and opens a pull request when the pictures changed.

## Style

- English in code, comments, commits and docs.
- Small, focused commits with an imperative subject line (“Add clean ZIP export”), body explaining *why* when it isn't obvious.
- Rust: `cargo fmt` (see `src-tauri/rustfmt.toml`). TypeScript/Svelte: 2-space indent, keep components small.
