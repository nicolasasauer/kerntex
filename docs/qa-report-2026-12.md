# QA report — December 2026

A systematic test pass over KernTeX 0.5.1 (`main` at `adbd661`). For each feature: what was tested, how, what passed, and the bugs found, fixed (with a test that failed before the fix) or left open with a reason. At the end there is a checklist for what only a real Windows or macOS machine can verify.

## How it was tested

| Layer | Where | Result |
| --- | --- | --- |
| Rust unit and end-to-end tests (`cargo test --workspace`) | Ubuntu 24.04, TeX Live 2023 (latexmk 4.83, pdfTeX, XeTeX, LuaTeX, BibTeX, biber, minted 2.9 + Pygments), git 2.43 | 249 passed, 2 ignored (as before) — including the latexmk end-to-end tests, which used to be skipped in this environment |
| Script and frontend-module tests (`npm run test:scripts`) | Node 22 | 54 passed |
| New: Playwright against the browser mock (`npm run test:e2e`, `tests/e2e/`) | Chromium | 7 passed |
| `npm run check`, `npm run build`, `cargo fmt --check`, `cargo clippy -D warnings` | | clean |
| One-off probes (not committed): 600-page document with 200 `\input` files, Typst package import without network, BibTeX/biber/minted/listings through the real pipeline, a real full disk (64 KB tmpfs), an exploratory UI tour in both themes | | see below |
| Three read-only audits with real reproductions: security (OWASP Top 10 and the MCP/LLM-agent risks: prompt injection, confused deputy, excessive agency), Git edge cases, and "does each quick fix really fix" | | findings below |

**Not possible here:** the real Tectonic. This environment's network blocks `github.com` release downloads and Tectonic's bundle server (`relay.fullyjustified.net`), and `packages.typst.org`. The blocked Typst package server was used as the "no network on the first compile" test (see *Compiling*). Tectonic's own first-run download, its sandbox on Windows and the Tectonic end-to-end tests must be run where `KERNTEX_TECTONIC` can be set (the CI runners do this).

## Bugs fixed in this pass

Each has a test that failed on the old code and passes now (✔ = run against the old code to confirm).

| # | Area | Bug | Fix | Test |
| --- | --- | --- | --- | --- |
| 1 | Saving | Two saves of the same file at once (autosave + Ctrl+S, Ctrl+S held) used **one shared temp file**: one save could rename the other's half-written temp file into place (a truncated file on disk), the other then failed. | Unique temp file per write; temp file removed if writing fails (disk full); data flushed (`sync_all`) before the rename. | `project::concurrent_writes_never_mix` |
| 2 | Saving | The second of two overlapping saves sent the *old* fingerprint and reported the first save as **"changed outside KernTeX"** — a false conflict toast. | Saves of one file are queued in the UI (`saveFile` chains per path). | e2e *two saves of the same file at once…* ✔ |
| 3 | Saving | Saving a **symlinked file** (e.g. `refs.bib → ~/library.bib`) replaced the link with a plain copy; the shared file was never updated. | Writes go to the link's target. | `project::saving_through_a_symlink_keeps_the_link` |
| 4 | Saving | A **read-only file** was silently replaced (rename over it works on Linux/macOS). | Refused with “… is read-only” and a hint; nothing is written. | `project::read_only_files_are_not_replaced` |
| 5 | Compiling | **Compile spam:** the UI marked a build as running only after saving, so two `compile()` calls in quick succession both started an engine; the backend then let both run and overwrote one engine's handle with the other (an orphaned engine writing into the same output folder). | UI marks the build running before it awaits anything; the core (`CancelHandle`) makes builds take turns: a new build stops the running one and waits for it, and a waiting build that is no longer the newest gives up. The duplicated wait loops in `commands.rs` and the FFI shell are gone. | e2e *Ctrl+S held: builds never overlap* ✔, `compile::builds_take_turns_and_only_the_newest_waiting_one_runs` |
| 6 | Compiling | **Stop while the engine was still starting** (creating folders, spawning) did nothing: there was no process to kill yet, so the build ran to the end. Same for Typst before its worker started. | A cancel during start-up is remembered; the engine is killed the moment it starts. | `compile::cancel_while_starting_stops_the_engine` |
| 7 | Compiling | **SIGPIPE:** pdfTeX prints the raw bytes of broken UTF-8 input (e.g. `Ä` inside `lstlisting`) to the terminal. KernTeX stopped reading at the first such line, the pipe closed and the engine died *before writing its log*: the Problems panel only said “latexmk (pdfLaTeX) stopped with exit code 32”. | Engine output is read as bytes, decoded leniently, and always drained to the end. Now the error points at `main.tex:5`. | `compile::output_that_isnt_utf8_is_still_read_to_the_end` ✔, `compile::latexmk_reports_invalid_utf8_in_listings` ✔ |
| 8 | Compiling | **minted with shell escape allowed still failed** on minted < 3.0 (TeX Live ≤ 2023, e.g. Ubuntu 24.04, older MiKTeX): minted 2 writes its `.pyg` file into `-outdir` but runs Pygments in the project folder. The user followed KernTeX's own advice and got “Missing Pygments output”, or with `cache=false` only “exit code 12”. | Detected from the log (minted v2 + `runsystem(pygmentize`): explained, with a one-click fix that adds `outputdir=.kerntex/out` to `\usepackage{minted}`. | `compile::latexmk_minted_with_shell_escape_compiles_after_the_fix` ✔ (fails without the fix, compiles after applying it) |
| 9 | Files | **Renaming the folder that holds the main file** left the saved main file pointing at the old path: the next compile failed with “Main file doesn't exist”. | Main file follows a renamed parent folder. | e2e *renaming the folder that holds the main file…* ✔ |
| 10 | Files | **Changing only the case of a name** (`main.tex` → `Main.tex`) was refused as “already exists” on case-insensitive file systems (Windows, macOS). | Allowed when the only “clash” is the file itself; a real second file is still refused. | `project::rename_changes_only_the_case` (the Windows/macOS half is in the manual checklist) |
| 11 | MCP | **`search` read files outside the project through symlinks**: `read_file` refused `notes.tex → ~/.ssh/id_rsa`, but `search` returned its matching lines. | `search` skips files whose real path is outside the project. | `mcp::tests::search_does_not_follow_links_out_of_the_project` ✔ |
| 12 | Settings | A `.kerntex/project.json` with **one value this version doesn't know** (written by a newer KernTeX, or a hand edit) or with a **UTF-8 BOM** reset *all* project settings (main file, engine …), and the next save overwrote the file. | Lenient load: BOM stripped; only the values that can't be read fall back to defaults. | `settings::settings_survive_unknown_values_and_a_bom` |
| 13 | Settings | `% !TEX root/program/spellcheck` was ignored in files that **start with a BOM** (Notepad). | BOM stripped first. | `settings::magic_comment_after_a_bom` |
| 14 | SyncTeX | One file name in a **legacy encoding** in a `.synctex.gz` made the whole file “damaged”: no jumping in either direction. | Decoded leniently, like uncompressed SyncTeX files already were. | covered by the existing SyncTeX tests; manual: see checklist |
| 15 | ZIP import | A **ZIP made by the macOS Finder** (`proj/…` plus `__MACOSX/…`, `.DS_Store`) wasn't unwrapped: the project landed one folder too deep. A **failed import** (damaged entry, disk full) left a half project behind, and the next try became `proj-2`. | Mac metadata ignored when finding the top folder; the new folder is removed on failure. | `archive::finder_zip_is_unwrapped_and_failed_imports_leave_nothing` |
| 16 | Citations | **Indented `.bib` entries** (`  @book{…}`) ran to the end of the file: entry `a` got entry `b`'s year/title in the completion tooltip, and large files were scanned quadratically. | An entry ends at its matching closing brace. | `refs::indented_bib_entries_stay_apart` |
| 17 | Git | **Edits inside a submodule** showed up as a change; *Commit* then said “Nothing to commit”, forever. | `status --ignore-submodules=dirty` (a moved submodule commit is still shown). | `git::dirty_submodules_are_not_a_change` ✔ |
| 18 | Git | `git rm --cached f` listed `f` **twice** (deleted + untracked); the Git panel's keyed list throws on duplicate keys, which breaks the panel. | One entry per path (shown as modified). | `git::parses_odd_status_entries` ✔ |
| 19 | Git | An untracked file whose **name starts with a space** lost it (diff/open pointed at a file that doesn't exist). | Exactly one separator stripped. | same ✔ |
| 20 | Git | The **upstream branch was deleted/renamed on the remote**: every push pulled first and failed with “Git couldn't pull”, so the commits never left the computer. | A gone upstream is treated like none: the next push publishes the branch again. | same ✔ |
| 21 | Git | A **remote URL with spaces** (`/home/u/My Drive/thesis.git`) was cut at the first space. | `remote -v` split on the tab. | same ✔ |
| 22 | Git | **Push with an upstream of another name** (`thesis` tracking `origin/main`) failed with Git's `push.default=simple` refusal, shown as “Git couldn't push”. | Push names the target (`origin HEAD:refs/heads/main`), consistent with pull. | `git::pushes_to_an_upstream_with_another_name` ✔ |
| 23 | Git | In a project that is a **subfolder of a repository**, a once-committed `.kerntex/out/…` file was committed again (`commit -- .` takes files as on disk). | `.kerntex/out` excluded from that commit's pathspec. | existing `subfolder_project_commits_only_its_folder` still passes; reproduced by hand |
| 24 | Git | ***Commit & Push* on a detached HEAD** committed first and then failed — a commit on no branch, easy to lose. | Stops before committing with an explanation (plain *Commit* still works). | manual (the mock has no detached HEAD) |
| 25 | Store | The **rating prompt could appear twice on the same day** (the second needed only 5 more builds, not 3 more days). | A second prompt needs three new days of use. | `scripts/rating.test.mjs` ✔ |
| 26 | Crash reports | The crash-report issue URL was cut at 5000 *characters* before encoding; backtraces (spaces, `/`, `:`, newlines) triple when encoded, so the URL was often > 10 KB and GitHub's “new issue” page failed. | Cut by encoded length (≤ 6500). | `scripts/url-text.test.mjs` ✔ |
| 27 | **Security** | **A project folder laid out like a bare Git repository** (`HEAD`, `objects/`, `refs/`, a `config` with `core.fsmonitor = <command>`) ran that command as soon as the Git panel read the status, i.e. on opening a downloaded or unzipped project. An AI agent could create those files too. | Every Git call runs with `-c safe.bareRepository=explicit`: such a folder is just “not a repository”. | `git::a_planted_bare_repository_runs_nothing` (reproduced with git 2.43 first) |
| 28 | **Security** | **An MCP agent could run any program**: it could write `latexmkrc`, and latexmk runs that file as Perl on every compile, shell escape or not. Then it only had to call `compile`. `docs/mcp.md` promised “no shell”. | Agents can't create or edit `latexmkrc` / `.latexmkrc` (any case, any spelling of the path). | `mcp::tests::agents_cant_write_latexmk_configuration` ✔ |
| 29 | **Security** | **A downloaded project with a `latexmkrc`** switched to latexmk by itself and ran that file on the first compile without asking. | Asked once per project (“Run the latexmkrc of …?”), remembered on this computer like the shell-escape permission. A refusal holds until the project is reopened, so autosave doesn't ask again and again. | e2e *a project's latexmkrc runs only after the user allowed it* |
| 30 | Security | Zotero picks went into `\cite[…][…]{…}` unescaped: a key like `x}\input{/etc/passwd}\cite{y` (from a hostile program on Zotero's local port, or an Extra field) became code in the document. | Keys lose characters no BibTeX key has (`{}\,%#~`, spaces); notes lose `\{}%#`, a `]` is brace-protected. | `scripts/zotero-cite.test.mjs` ✔ |
| 31 | Security | The Git login store (Android) was written with the default permissions and only then `chmod 600`. | Created with mode 600 from the first byte. | `git::saved_logins_are_private_from_the_start` |
| 32 | Quick fixes | **“Add \usepackage{…}” broke the preamble** when the last `\usepackage` spans several lines (`\usepackage[colorlinks=true,⏎ linkcolor=blue]{hyperref}`): the new line landed inside the option list, 1 error became 6. | Inserted after the end of the whole command (brackets matched, comments skipped). | `scripts/usepackage-pos.test.mjs` ✔ |
| 33 | Quick fixes | **In files with Windows line endings, every fix that removes a line was refused** with “The file changed since the last build — compile again”, which offered the same fix again. Hit e.g. *Remove \usepackage{inputenc}* in Overleaf templates on Windows. | Edits are compared without `\r`. `applyEdits` moved to `src/lib/textEdits.ts`. Overlapping edits are now refused too. | `scripts/text-edits.test.mjs` ✔ |
| 34 | Quick fixes | `\citep` with **biblatex** loaded offered *Add \usepackage{natbib}*, which clashes with biblatex (4 new errors). `\setmainfont` under **pdfLaTeX** offered *Add \usepackage{fontspec}*, which stops pdfTeX outright. | natbib: a hint to use `\usepackage[natbib]{biblatex}` or `\parencite`, and no harmful fix. fontspec: the engine switch first. | `compile::latexmk_missing_package_fixes_lead_to_a_good_build` (applies the fixes step by step until the build is clean) |
| 35 | Settings | Stored settings were merged without checks: `recent: null` threw on every project open; an autosave delay of `0`, negative or `"abc"` autosaved and compiled on every keystroke; an unknown engine went straight to the compiler. | Each stored value must match its default's type or allowed choices, and numbers are clamped (`src/lib/settingsRules.ts`). | `scripts/settings.test.mjs` |
| 36 | Settings | The font-size slider allowed 10–24, but the zoom shortcuts went 9–28 (slider stuck at 24 while showing “28px”). | One shared range, 9–28. | covered by `settings.test.mjs` (clamping) |
| 37 | Messages | “Exported 1 files”. | Singular. | — |

## Tested and passed

### Projects and templates
- Welcome project and every template compile without warnings with latexmk (`latexmk_compiles_welcome_and_templates`, now actually run).
- Main-file detection, `% !TEX root`, Typst main detection; `% !TEX root` cycles can't loop (one hop only).
- New file/folder with Windows-invalid names refused; rename onto an existing name refused; trash.
- ZIP: zip-slip (`..`, absolute, backslashes) refused by `enclosed_name`; export *clean* drops by-products, keeps `.bbl`.

### Editor and files
- CRLF: kept on save, editor holds `\n` only (e2e). Mixed endings are saved as CRLF if any CRLF is present (acceptable, noted).
- Non-UTF-8 and binary files: refused with a clear message (“isn't a text file” / “is a binary file (PNG image)”).
- File watcher: clean tab reloads silently; tab with unsaved edits becomes a conflict and nothing is overwritten (e2e); deleted clean file closes its tab (e2e); external rename = delete + create (tab closes, or conflict if dirty).
- Paths with spaces, umlauts and emoji in the project folder and in `\input` names: compile, diagnostics and SyncTeX both ways (`latexmk_with_unusual_paths`).

### Compiling
- latexmk end-to-end: errors with file/line/hint, cancel kills the whole process tree.
- **Circular `\input`** (a → b → a): ends in under a second with an error, no hang (`latexmk_circular_input_ends_with_an_error`).
- **Large document** (≈ 600 pages, 200 `\input` files, debug build): latexmk build 3.7 s, label/citation scan 4 ms, first SyncTeX lookup 1.4 s (parses the whole `.synctex.gz`), every further lookup < 1 ms.
- BibTeX: missing entry reported from the LaTeX and the BibTeX side; biber/biblatex: clean.
- minted without shell escape: explained, with *Switch to listings* and *Allow shell escape*.
- **No network on the first Typst compile**: error after 0.3 s at the `#import` line, source *Typst*, hint “check … that you're online”.
- Compile spam and cancel at start-up: see bugs 5 and 6.

### Robustness probes
- **Disk full** (a real 64 KB file system): saving says “Couldn't save “main.tex”: No space left on device” with a hint, the file on disk keeps its old content, no temp file is left behind, and a small new file can still be created.
- **Exploratory tour** of the UI (browser mock, light and dark): no console errors; all 46 commands in the palette; every visible button, link and field has an accessible name.
- **Typing in a 5,000-line file**: median 16 ms per key press until the next frame, p95 30 ms (DESIGN.md target: no noticeable latency).

### Git
Checked with real repositories: unborn branch, no remote/no upstream, non-ASCII/emoji/quoted paths (`-z` + `quotepath=false`), renames, DU/UD/DD and binary conflicts, CRLF in conflict markers, history size (only `log -1`), git missing (install screen), MERGE_HEAD from a subfolder. Plus bugs 17–24.

### MCP server
Path escapes (`..`, absolute, UNC, symlinks) refused for every tool after bug 11; writes into `.git`/`.kerntex` refused under any spelling; read-only mode enforced on every write tool; per-client rate limit.

## Open bugs (not fixed here, with reason)

| Area | Bug | Why open |
| --- | --- | --- |
| SyncTeX (macOS) | A file whose name is stored **NFD** on disk (copied from an old HFS+ volume, some ZIPs) but written NFC in `\input{…}` isn't found by forward search; same for a case-only difference on macOS. | Needs Unicode normalisation (a new dependency, `unicode-normalization`) — to be justified in its own PR. Verify on macOS first (checklist). |
| Git | A **nested repository** (a cloned folder inside the project) is committed as a broken gitlink without warning; its diff is empty. A submodule's diff is empty too. | Needs a UI decision (exclude and warn vs. offer “add as submodule”). |
| Git | Project in a **subfolder of a repository during a merge with conflicts outside the folder**: the panel says “all conflicts resolved”, the commit then fails. | Needs a repository-wide conflict list in the panel — UI work for the Git panel owner. |
| Git | *Change remote URL* edits `origin` even when the panel shows another remote (e.g. `overleaf`). The panel shows a URL with an embedded token (`https://user:token@…`) as is. | Small, but touches the remote dialog; left for the Git panel. |
| ZIP import | No size limit: a zip bomb fills the disk (the half import is now removed afterwards). | Needs a sensible limit for real projects with large figures; product decision. |
| Crash reports | A panic that is caught (inside a blocking task) is reported as a crash at the next start (“closed unexpectedly”) although the app kept running. | Needs a design for “recovered” reports. |
| Settings | Settings keys a newer version adds are dropped when this version saves the file. | Harmless today (settings version 1); keep in mind for the first new key. |
| File watcher | It watches `.git` and `node_modules` too (notify can't exclude folders): a huge repository can hit Linux's inotify limit. KernTeX then warns and still checks on save. | Acceptable; the warning is clear. |
| MCP on Windows | The named pipe `kerntex-mcp-<user>` has a predictable name in a namespace all users share: another local user could create it first, while KernTeX isn't running, and pose as KernTeX to the user's AI agent. | Needs a Windows machine to fix and test (an owner-only DACL, and the proxy checking the server's user). In the checklist. |
| Shell escape / latexmkrc permissions | Both are remembered per project *path*: a different, untrusted project unpacked to the same path would inherit them. Renaming or moving a trusted project loses them (the safe direction). Settings has no switch yet to withdraw the latexmkrc permission. | A per-project ID in `.kerntex/` would be better; a small settings change for the Settings owner. |
| Git remote URLs with a token | `https://user:token@…` is shown as is in the Git panel (tooltip and edit field), and Git's error text isn't redacted. | Redacting the shown URL needs the edit field to keep the real one; left for the Git panel. |
| Quick fixes | For XeTeX, the engine switch always offers Tectonic, also to latexmk users. | That is deliberate (an existing test asserts it); noted in case latexmk (XeLaTeX) is wanted. |
| Two windows / two app instances on one project | Saves are protected by the on-disk fingerprint (conflict instead of overwrite), but two instances compiling at the same time write into the same `.kerntex/out/` — builds only take turns within one instance. | A lock file per output folder would fix it; rare. See checklist. |
| Android | Only the shared Rust core (FFI crate tests) ran here; the Android app itself wasn't run. | No emulator in this environment. |

## Manual checklist — Windows and macOS

Use a test project `C:\Users\<you>\Documents\QA Ärger 📄\thesis` (Windows) or `~/Documents/QA Ärger 📄/thesis` (macOS) with `main.tex`, `chapters/intro.tex`, `refs.bib`, an image.

### Windows (10 and 11, x64; ARM64 if PR #105 is merged)
0. **From issue #3, still open**: the first-run notice and the offline hint (network off); *Stop* during a latexmk build really ends `pdflatex.exe`/`biber.exe` (process-tree kill with `taskkill /T` is still untested on Windows); drag files from Explorer at 125 % and 150 % display scaling, so they land in the folder under the pointer; the SmartScreen warning matches the README; “reduce motion” turns animations off.
1. **Installer (MSI/NSIS)**: install without admin rights; the start-menu entry starts KernTeX in under 1 s; uninstall removes the app but keeps `%APPDATA%\…\settings` only if documented.
2. **Store build (MSIX)**: install from the Store (or `Add-AppxPackage` on the release MSIX); first compile downloads the Tectonic bundle with progress; the rating prompt appears only after 5 good builds on 3 different days, and never twice in one day (bug 25); *Rate KernTeX* opens the Store review page.
3. **MAX_PATH**: create `C:\…\a\very\long\nested\folder\…` so that `.kerntex\out\chapters\<name>.aux` exceeds 260 characters; open, edit, save, compile (Tectonic and latexmk), export ZIP, Git commit. Expected: works, or a clear error naming the path — never a silent failure.
4. **File locking**: open `main.pdf` from `.kerntex\out` in Acrobat Reader (it locks the file), then compile: expect a clear “file is in use” message, not a hang. Open `main.tex` in Word/Notepad++ while saving in KernTeX: save works or says why. Keep a file open in another editor and rename it in KernTeX's tree.
5. **Case-only rename** (bug 10): rename `intro.tex` → `Intro.tex` in the tree: succeeds, the tab follows, Git shows a rename.
6. **Read-only file** (bug 4): *Properties → Read-only* on `intro.tex`, edit, save: message “is read-only”, edits stay in the editor.
7. **Tectonic sandbox**: a document with `\input{C:/Windows/win.ini}` must fail with the sandbox message; on a FAT/exFAT USB stick the “ran without its sandbox” warning appears.
8. **Compile spam** (bugs 5–6): hold Ctrl+S for 3 s in a document that takes ~2 s to build: Task Manager shows at most one `tectonic.exe`/`pdflatex.exe` at a time; press *Stop* right after *Compile*: the build stops.
9. **Paths with umlauts and emoji**: compile, click an error (jumps to the line), SyncTeX both ways, Git commit/push.
10. **Git for Windows sign-in**: push to a private HTTPS repo without stored credentials: the KernTeX sign-in dialog appears (not a console window); wrong password → clear error.
11. **CRLF**: a repo with `core.autocrlf=true`: open, edit one line, save: `git diff` shows one changed line. Then a document with `\usepackage[utf8]{inputenc}` compiled with Tectonic: *Remove \usepackage{inputenc}* works (bug 33).
12. **MCP named pipe** (open bug): with KernTeX closed, a second Windows user starts a fake server on `\\.\pipe\kerntex-mcp-<first user>`; then the first user's agent connects. Record whether it reaches the fake server.
13. **latexmkrc** (bug 29): open a project with a `latexmkrc` that writes a marker file; the first compile asks first; *Don't compile* writes nothing.

### macOS (Apple Silicon and Intel)
1. **DMG**: drag to Applications; first start (unsigned: right-click → Open); start-up under 1 s afterwards.
2. **Menu bar (PR #109)**: the app menu is named *KernTeX* with About, Settings… (⌘,), Hide/Hide Others/Show All, Quit (⌘Q); File/Edit/View/Window/Help follow macOS order; ⌘S, ⌘Z/⇧⌘Z, ⌘F, ⌘K work from the menu *and* the keyboard; Edit → Copy/Paste work in the editor, the command palette and dialogs; Window → Minimize (⌘M); menu items are disabled when no project is open; the menu items match the command palette's names and shortcuts.
3. **Case-only rename** and **NFD names** (open bug): copy a folder with `Einführung.tex` from a ZIP made on Windows, `\input{Einführung}` typed in KernTeX: compile, then *Show in PDF* from that file — note whether forward search finds it.
4. **File watcher**: edit `main.tex` in TextEdit while KernTeX has unsaved edits → conflict dialog; `git checkout` of another branch in Terminal → tabs reload.
5. **Read-only and locked files**: `chmod a-w chapters/intro.tex`, save in KernTeX → “is read-only”; `chflags uchg` (locked in Finder) → clear error.
6. **Symlinked bib** (bug 3): `ln -s ~/Zotero/library.bib refs.bib`, edit and save in KernTeX: `ls -l` still shows the link; the library file changed.
7. **minted** with MacTeX 2023 (minted 2.x) and shell escape allowed: the *Add outputdir* fix appears and works (bug 8); with MacTeX 2024+ minted compiles directly.
8. **Zotero**: with Zotero 7 running, *Insert citation* finds items; with Zotero closed, a clear message.

## Running the new tests

```sh
npm run test:scripts            # includes rating and URL-length tests
npm i --no-save playwright && npx playwright install chromium   # once
npm run test:e2e                # workspace races against the browser mock
cd src-tauri && cargo test      # latexmk end-to-end tests run where latexmk is installed
```
