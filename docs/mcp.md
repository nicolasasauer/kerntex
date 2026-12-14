# AI assistants (MCP server)

KernTeX lets AI assistants — Claude Code, Claude Desktop, Cursor, VS Code and any other [Model Context Protocol](https://modelcontextprotocol.io) client — work on *the project that is open in KernTeX*: read files, make changes you see live and can undo, compile and fix errors. **It is off by default.**

Background, research and design decisions: [mcp-research.md](mcp-research.md).

## Setting it up

1. In KernTeX: click the **robot icon** in the toolbar, or **Command palette (`Ctrl+K`) → “AI assistants”**. The start screen links there too, and the example projects mention it.
2. Click **Connect** next to your assistant:
   - **Claude Code** — KernTeX runs `claude mcp add --scope user kerntex -- <kerntex-mcp>` for you (or copy the command).
   - **Cursor / VS Code** — opens the app's own “Install MCP server” dialog; confirm it there.
   - **Claude Desktop and others** — copy the configuration and paste it into the app's MCP settings (Claude: *Settings → Developer → Edit config*, then restart Claude).
3. Connecting turns on **Allow AI assistants**. That's all — it works with whatever project is open.

While an assistant is connected, the toolbar shows its name. Click it to see what it did, or to disconnect it.

## How it works

```
Agent ──stdio──▶ kerntex-mcp ──named pipe / Unix socket──▶ KernTeX app (rmcp server)
                                                             ├─ core: files on disk
                                                             └─ web UI: editor, undo, compile
```

- **`kerntex-mcp`** (`src-tauri/mcp-proxy`) is a small program installed next to KernTeX. Agents start it as a local (stdio) MCP server. It forwards messages to the running app unchanged.
  - **KernTeX starts on the first tool call, not with the agent.** Agents such as Claude Desktop start their MCP servers when they start and ask for the server's info and tools right away. While KernTeX isn't running, `kerntex-mcp` answers those requests (`initialize`, `ping`, `tools/list`, `server/discover`) itself from a copy of what the app would say (`mcp-proxy/src/offline.json`). The first other request starts KernTeX (or only connects with `--no-launch`); a session that began with `initialize` is opened in the app by replaying the agent's `initialize`. If KernTeX can't be reached, the tool call answers with the reason, and the next call tries again.
  - Its path stays stable across updates: next to the app (Windows installer, `.deb`), as the `kerntex-mcp.exe` execution alias (Microsoft Store), or copied to the app's data folder (AppImage).
- **The app** (`src-tauri/src/mcp`) listens on a named pipe (`\\.\pipe\kerntex-mcp-<user>`) or a Unix socket in `$XDG_RUNTIME_DIR` — no network port.
  - Each connection is served by the official Rust SDK, [`rmcp`](https://github.com/modelcontextprotocol/rust-sdk). It speaks both the stateless MCP spec 2026-07-28 and 2025-11-25, which still uses a handshake.
- Requests that must see what the user sees (unsaved text, undoable edits, compiling with live progress) go to the web UI as `mcp://request` events (`src/lib/mcp.svelte.ts`). Everything else uses `core` directly.

## Tools

| Tool | Arguments | Result |
| --- | --- | --- |
| `list_files` | `include_generated?` | Files of the project and the main file |
| `read_file` | `path`, `start_line?`, `end_line?` | Text as the editor shows it (unsaved changes included), `revision` (tagged with the project), line count |
| `edit_file` | `path`, `edits: [{ old_text, new_text }]`, `expected_revision?` | Each `old_text` must occur exactly once. Applied in the editor as one undoable step; refused if the file changed since `expected_revision` |
| `create_file` | `path`, `content` | Creates a new file (never overwrites); missing folders are created |
| `search` | `query`, `case_sensitive?`, `max_results?` | Matching lines across text files, including unsaved changes |
| `compile` | `timeout_seconds?`, `min_severity?`, `max_diagnostics?` | Saves and compiles like the Compile button; sends progress notifications. Returns `ok`, duration, errors/warnings with file, line and hint. A build with no progress for `timeout_seconds` (default 120; package downloads count as progress) is stopped and reported with `timed_out` |
| `cancel_compile` | — | Stops the running build, whoever started it |
| `get_diagnostics` | `min_severity?`, `max_diagnostics?` | The result of the last compile |
| `new_project` | `name`, `template` | Creates a project from a template (`article`, `report`, `beamer`, `letter`, `blank`, `typst_article`, `typst_report`, `typst_slides`, `typst_letter`, `typst_blank`) in KernTeX's projects folder — after the user confirms in KernTeX — and opens it, so the following calls work on it |

- **Diagnostics:** errors first. Of many similar warnings three are listed and the rest counted; at most `max_diagnostics` entries (default 50, up to 200) are returned, every kind once before any twice. `errors` and `warnings` count everything, and `diagnostics_truncated` says when the list is shorter.
- **Results:** every tool declares an `outputSchema` and returns `structuredContent`.
- **New projects:** `new_project` has no path argument. The project goes into the folder KernTeX's *New project* dialog suggests: next to the most recently opened project, else Documents (Android: the app's projects folder). KernTeX then shows “Create a new project?” with the assistant's name, the template and the folder; until the user agrees nothing is created. Declining, or no answer within 2 minutes, returns an error. After creating it KernTeX opens it (closing the current project, asking first about unsaved changes), and the agent may edit it right away.
- **Project switches:** results name the project. Once the user opens another project, `edit_file` and `create_file` are refused until the agent has read a file there, and a `revision` from the old project never matches.
- **Errors:** failures come back as `isError: true` with a plain-language message saying what to do. If MCP is off, no project is open, or edits aren't allowed, the message says so.
- **Hints for clients:** read-only tools carry `readOnlyHint`.

## Safety

- **Off by default.** While off, every tool call only answers “turned off — ask the user to allow it”; no project data is shared.
- **Only the open project.** Every path goes through `project::resolve` (no absolute paths, no `..`), links that lead outside the project are refused, and `.git`, `.kerntex` and latexmk's configuration (`latexmkrc`, `.latexmkrc`, which latexmk runs as a program on every compile) can't be written. `.git` can't be read either: a remote URL there may hold a sign-in token.
- **New projects only with consent.** `new_project` is the one tool that writes outside the open project: one new folder, named by the agent but placed by KernTeX in its projects folder. The name must be a single folder name (no slashes, `..`, leading or trailing dots, reserved Windows names or special characters), an existing folder is never reused or overwritten, and the user confirms each project in a dialog before it is created and opened. It needs *Allow changes to files*.
- **Visible and undoable.** Agent edits appear live in the editor, show a short notice, and are undone with `Ctrl+Z`. They're written to disk with the next save, autosave or compile, like the user's own typing. The activity list in *AI assistants* shows every call.
- **Read-only mode.** *Allow changes to files* off: agents can read and compile, but not edit or create files or projects.
- **No shell, no network.** The tools can't run commands or fetch URLs; `compile` runs the configured engine only. With latexmk, a project's own `latexmkrc` only runs once the user allowed it for that project, and shell escape only where the user allowed it. A rate limit caps tool calls per agent.
- **Sandboxed engine (Windows, Tectonic).** TeX itself can open any path (`\openout`, `\input`, `\openin`), and Tectonic has no switch to stop it. So on Windows Tectonic runs in an AppContainer (`src-tauri/src/core/sandbox.rs`) that may read the project, write only `.kerntex/out`, use its package cache and download packages. Writes elsewhere and reads of the user's other files are refused by Windows and reported as “Blocked by the sandbox”. Like every app container it can still read what Windows opens to all apps (system files, fonts, Program Files).
  - The first sandboxed build adds access entries for the container to the project folder, `.kerntex/out` and Tectonic's cache; they stay for later builds and grant nothing to other programs.
  - If the sandbox can't be set up (e.g. a FAT or exFAT drive without permissions), the build runs without it and shows a warning. `KERNTEX_ENGINE_SANDBOX=off` turns it off for documents that must read files outside the project.
  - Not sandboxed yet: latexmk (TeX Live's default `openout_any = p` already limits its writes) and Tectonic on macOS and Linux.
- **One click to disconnect** from the toolbar or the command palette.

## Building from source

`cargo build --workspace` (in `src-tauri`) builds the app and `kerntex-mcp` next to each other, which is enough for development. After changing a tool, its description or the server instructions, update `kerntex-mcp`'s copy with `KERNTEX_UPDATE_OFFLINE=1 cargo test proxy_offline` (a test fails until you do). Release builds bundle it via `npm run build:mcp`, which puts it at `src-tauri/binaries/kerntex-mcp-<triple>` for Tauri's `externalBin`.

## Later

- `get_pdf_text` to check the result.
- MCP resources with change subscriptions, e.g. for diagnostics.
- MCP Apps: a PDF preview inside the assistant's chat.
