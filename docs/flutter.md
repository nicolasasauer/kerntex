# The core as a library (for a Flutter shell)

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
