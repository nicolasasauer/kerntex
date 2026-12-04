# The Flutter shell and the core as a library

KernTeX's domain logic (`src-tauri/src/core/`) doesn't depend on Tauri. The
crate `src-tauri/ffi/` (`kerntex-ffi`) offers it as a C library, so a user
interface that isn't a WebView can use the same core: project files,
compiling, diagnostics, SyncTeX, spell checking, ZIP and Git.

## How it is built

The `kerntex` crate has a Cargo feature `app` (on by default) that holds
everything Tauri: `commands.rs`, `run()` and the `kerntex` executable.
`kerntex-ffi` depends on `kerntex` without it, so neither Tauri nor a WebView
is compiled or linked:

```sh
cd src-tauri
cargo build -p kerntex-ffi --release   # kerntex_ffi.dll / libkerntex_ffi.so / .dylib
cargo test -p kerntex-ffi              # end to end, including a Typst build
```

Build the library on its own (`-p kerntex-ffi`). In a build of the whole
workspace Cargo turns `app` on for it too.

## The interface

Three functions and one callback, all JSON in UTF-8
(`src-tauri/ffi/src/lib.rs`):

| Function | What |
| --- | --- |
| `kerntex_start(config, sink)` | Once at start. `config`: `{"projects": …, "data": …, "cache": …}`, the folders for the user's projects, private data and recreatable data. `sink`: the callback. Returns null, or an error as JSON. Calling it again only replaces the callback (Flutter hot restart) |
| `kerntex_call(id, command, args)` | Runs a command on its own thread and returns at once |
| `kerntex_free(text)` | Gives back a string the library handed out |

The callback gets one string per message and frees it with `kerntex_free`.
It is called from worker threads (in Dart: `NativeCallable.listener`). A
message is the answer to a call,

```json
{"id": 7, "ok": true, "value": {"repo": true, "branch": "main"}}
{"id": 8, "ok": false, "error": {"source": "git", "title": "…", "detail": "…", "hint": "…"}}
```

or an event:

```json
{"event": "compile://progress", "payload": {"stage": "Typesetting", "detail": null, "elapsedMs": 420}}
```

## Commands

The names, arguments and results are those of the Tauri app, listed in
`src/lib/api.ts` with their types in `src/lib/types.ts`; events are
`compile://progress`, `git://progress`, `git://askpass`,
`git://askpass-closed` and `fs://changed`. `src-tauri/ffi/src/shell.rs` is the
complete list. Differences:

- **Not there:** the MCP server and the menu bar (desktop only), Zotero's
  local citation picker, and `upload_file` / `upload_zip` (a native shell has
  real file paths: use `import_files` and `import_zip`).
- **Added:** `pdf_path {root, mainFile}` returns the compiled PDF's path (or
  null), because a native PDF view opens the file itself.
- `new_project` and `import_zip` use the projects folder when `parent` /
  `destParent` is left out; `platform_info` also returns `version`.

On Android `kerntex_start` prepares the environment Tectonic and Git need in
the app sandbox, exactly as the Tauri app does (`src-tauri/src/mobile.rs`,
[android.md](android.md)).

When a command is added to `commands.rs` that a phone or tablet needs, add it
to `shell.rs` too. Both are thin wrappers: the logic belongs in `core`.

## The Flutter shell (`mobile/`)

An **experimental** Android app with a native interface around this library.
The released Android app is still the Tauri one ([android.md](android.md));
the shell has its own application id
(`io.github.nicolasasauer.kerntex.flutter`), installs next to it and is never
published by the workflows.

| Part | Where | What |
| --- | --- | --- |
| Bridge | `mobile/lib/backend/` | `NativeBackend` loads `libkerntex_ffi.so` with `dart:ffi` and matches answers to calls by id; `Api` is `src/lib/api.ts` in Dart, `models.dart` the types |
| State | `mobile/lib/state/` | `Workspace`: one open project (open files, saving with the content tag, compiling, diagnostics, Git); `Settings` |
| Screens | `mobile/lib/screens/` | Start (projects, new, clone, import ZIP), workspace (Files, Edit, PDF, Problems, Git; side by side from 840 dp), settings, Git sign-ins |
| Editor | `src/embed/editor.ts` → `mobile/assets/editor/` | The desktop's CodeMirror set-up (`src/lib/latex/editor.ts`) as one page in a WebView: highlighting, completion, snippets, diagnostics, spell checking. The only web part; the shell talks to it through `window.kerntex.*` and the `KernTeXHost` channel |
| PDF | `mobile/lib/widgets/pdf_view.dart` | PDFium (`pdfrx`), opened from the file `pdf_path` returns |
| Design | `mobile/lib/theme.dart` | The tokens of `src/app.css`, in both themes ([DESIGN.md](../DESIGN.md) applies here too) |

### Building and running

```sh
npm run build:embed                                   # the editor page → mobile/assets/editor/
node scripts/flutter/build-rust.mjs x86_64 --debug    # the core → mobile/android/app/src/main/jniLibs/
cd mobile && flutter run
```

`build-rust.mjs` needs the Android NDK and the Rust targets
(`rustup target add aarch64-linux-android x86_64-linux-android`). Run it on
Linux, macOS or WSL: OpenSSL is built from source, and its build doesn't
cross-compile for Android from a Windows shell. For LaTeX and Git on the
device, also put `libtectonic.so` and `libgit.so` into the same `jniLibs/<abi>/`
folders (`scripts/android/build-tectonic.sh` and `build-git.sh`, or the
`jniLibs-*` artifacts of the Android workflow); without them Typst projects
still compile.

The Android workflow builds test APKs on every run (artifact
`KernTeX-flutter-android`), signed with the debug key.

### Tests

```sh
cd src-tauri && cargo build -p kerntex-ffi
cd ../mobile && flutter analyze && flutter test
```

`test/app_test.dart` drives the screens with a fake backend and a fake
editor; `test/native_backend_test.dart` runs the real core through `dart:ffi`
on the machine that runs the tests (creating a project, compiling Typst,
saving against the content tag, errors). CI runs both (`ci.yml`, job *Flutter
shell*). There is no test on a device yet.

### What is missing

Compared with the Tauri app on Android:

- Resolving a Git merge conflict side by side: conflicts are edited by hand
  in the file, or the merge is aborted.
- Zotero search in the editor, and citing from it.
- **Open with / Share → KernTeX** on a ZIP (importing through the file picker
  works).
- An end-to-end test on the emulator like `scripts/android/e2e.mjs`.
- An iOS build: the core and the shell are meant to allow one, but nothing
  for it exists yet.
