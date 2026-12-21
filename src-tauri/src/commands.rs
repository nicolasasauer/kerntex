//! Tauri commands: thin wrappers around `core`. No logic lives here beyond
//! argument plumbing, threading and event emission.

use crate::core::archive;
use crate::core::askpass::{self, Answer, Prompts};
use crate::core::compile::{self, CancelHandle, CompileRequest, CompileResult, EngineStatus};
use crate::core::error::{AppError, ErrorSource, Result};
use crate::core::git::{self, CommitFile, CommitInfo, GitCancel, GitStatus, HistoryPage, PullResult};
use crate::core::github;
use crate::core::menu::MenuSpec;
#[cfg(desktop)]
use crate::core::menu::{self, MenuStyle, NativeItem, TopMenu};
use crate::core::project::{self, FileNode, ProjectInfo, BUILD_DIR};
use crate::core::refs::{self, ProjectRefs};
use crate::core::search::{self, MatchAt, ReplaceOutcome, ReplaceTarget, SearchQuery, SearchResults};
use crate::core::settings::{self, ProjectSettings};
use crate::core::spell::{self, Lang, SpellResult};
use crate::core::synctex::{self, PdfSpot, SourceSpot};
use crate::core::templates::{self, Template};
use crate::core::typst_sync;
use crate::core::watch::{self, ProjectWatcher};
use crate::core::zotero;
use crate::core::zotero_library::{Found, Wanted};
use crate::core::zotero_web;
use crate::mcp::{self, Hub};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
#[cfg(desktop)]
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Emitter, Manager, State};
#[cfg(desktop)]
use tauri::{Window, Wry};

#[derive(Default)]
pub struct AppState {
    pub compile: CancelHandle,
    pub git: GitCancel,
    /// Sign-in prompts of a running pull/push, waiting for the user.
    pub prompts: Prompts,
    /// “Sign in with GitHub”, while it waits for the user's confirmation.
    pub github: Arc<github::SignIn>,
    /// Watches the open project for changes made outside KernTeX.
    pub watcher: Mutex<Option<ProjectWatcher>>,
    /// Parsed SyncTeX file of the last PDF ↔ source jump (LaTeX; Typst keeps
    /// the document of its last build in `core::typst_sync`).
    pub synctex: Arc<synctex::Cache>,
    /// The native menu bar, once the frontend has described it.
    pub menu: Mutex<Option<NativeMenu>>,
}

/// The menu bar as built, so state changes only toggle items.
#[cfg(desktop)]
pub struct NativeMenu {
    layout: Vec<TopMenu>,
    items: HashMap<String, MenuItem<Wry>>,
    /// macOS always shows its menu bar.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    shown: bool,
}

/// Android and iOS have no menu bar.
#[cfg(mobile)]
pub struct NativeMenu;

/// Runs blocking core work off the main thread.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| AppError::new(ErrorSource::App, "Internal task failed").detail(e.to_string()))?
}

#[tauri::command]
pub async fn detect_engines() -> EngineStatus {
    tauri::async_runtime::spawn_blocking(compile::detect_engines).await.unwrap_or(EngineStatus {
        tectonic: None,
        latexmk: None,
        tectonic_cache_ready: false,
        tectonic_version: None,
        latexmk_version: None,
        tectonic_cache_dir: None,
        typst_version: crate::core::typst_engine::TYPST_VERSION.into(),
    })
}

#[tauri::command]
pub async fn open_project(root: String) -> Result<ProjectInfo> {
    blocking(move || project::open(Path::new(&root))).await
}

#[tauri::command]
pub async fn read_tree(root: String) -> Result<Vec<FileNode>> {
    blocking(move || project::read_tree(Path::new(&root))).await
}

#[tauri::command]
pub fn project_exists(root: String) -> bool {
    Path::new(&root).is_dir()
}

#[tauri::command]
pub async fn read_file(root: String, path: String) -> Result<String> {
    blocking(move || project::read_text(Path::new(&root), &path)).await
}

/// `expected`: content tag of the text the editor loaded; the save is refused
/// if the file changed on disk since (see `project::write_text_checked`).
#[tauri::command]
pub async fn write_file(root: String, path: String, content: String, expected: Option<String>) -> Result<()> {
    blocking(move || project::write_text_checked(Path::new(&root), &path, &content, expected.as_deref())).await
}

/// Starts watching `root` (replacing any earlier watch); batches of changes
/// arrive as `fs://changed` events.
#[tauri::command]
pub fn watch_project(app: AppHandle, state: State<'_, AppState>, root: String) -> Result<()> {
    let mut slot = state.watcher.lock().unwrap_or_else(|e| e.into_inner());
    if slot.as_ref().is_some_and(|w| w.root() == Path::new(&root)) {
        return Ok(());
    }
    *slot = None;
    // Another project: forget the kept Typst document of the previous one.
    typst_sync::release(Some(Path::new(&root)));
    let event_root = root.clone();
    let w = watch::watch(Path::new(&root), move |changes| {
        let _ = app.emit("fs://changed", serde_json::json!({ "root": event_root, "changes": changes }));
    })?;
    *slot = Some(w);
    Ok(())
}

#[tauri::command]
pub fn unwatch_project(state: State<'_, AppState>) {
    *state.watcher.lock().unwrap_or_else(|e| e.into_inner()) = None;
    // The project was closed.
    typst_sync::release(None);
}

#[tauri::command]
pub async fn create_file(root: String, path: String) -> Result<()> {
    blocking(move || project::create_file(Path::new(&root), &path)).await
}

#[tauri::command]
pub async fn create_dir(root: String, path: String) -> Result<()> {
    blocking(move || project::create_dir(Path::new(&root), &path)).await
}

#[tauri::command]
pub async fn rename_path(root: String, from: String, to: String) -> Result<()> {
    blocking(move || project::rename(Path::new(&root), &from, &to)).await
}

#[tauri::command]
pub async fn trash_path(root: String, path: String) -> Result<()> {
    blocking(move || project::trash(Path::new(&root), &path)).await
}

/// Copies files/folders from anywhere into the project (drag & drop, "Add files…").
#[tauri::command]
pub async fn import_files(root: String, dir: String, sources: Vec<String>) -> Result<Vec<String>> {
    blocking(move || {
        let sources: Vec<PathBuf> = sources.into_iter().map(PathBuf::from).collect();
        project::import_files(Path::new(&root), &dir, &sources)
    })
    .await
}

/// Raw bytes of a project file (image / PDF previews), without JSON number arrays.
#[tauri::command]
pub async fn read_binary(root: String, path: String) -> Result<tauri::ipc::Response> {
    blocking(move || project::read_bytes(Path::new(&root), &path).map(tauri::ipc::Response::new)).await
}

#[tauri::command]
pub async fn scan_refs(root: String) -> Result<ProjectRefs> {
    blocking(move || {
        let root = PathBuf::from(root);
        let tree = project::read_tree(&root)?;
        Ok(refs::scan(&root, &tree))
    })
    .await
}

/// Project-wide search. `buffers`: the editor's unsaved text by project path,
/// searched instead of the files on disk.
#[tauri::command]
pub async fn search_project(root: String, query: SearchQuery, buffers: HashMap<String, String>) -> Result<SearchResults> {
    blocking(move || search::search(Path::new(&root), &query, &buffers)).await
}

/// Replaces in files without unsaved edits, on disk (each only if unchanged since the search).
#[tauri::command]
pub async fn replace_in_files(
    root: String,
    query: SearchQuery,
    replacement: String,
    targets: Vec<ReplaceTarget>,
) -> Result<ReplaceOutcome> {
    blocking(move || search::replace_in_files(Path::new(&root), &query, &replacement, &targets)).await
}

/// The replaced text of an editor buffer, with the same rules as [`replace_in_files`]; the editor applies it (undoable).
#[tauri::command]
pub async fn replace_in_text(
    query: SearchQuery,
    replacement: String,
    text: String,
    only: Option<Vec<MatchAt>>,
) -> Result<search::TextReplaced> {
    blocking(move || {
        let m = search::Matcher::new(&query)?;
        let (text, count) = search::replace_text(&m, &search::to_lf_owned(text), &replacement, only.as_deref())?;
        Ok(search::TextReplaced { text, count })
    })
    .await
}

/// Opens Zotero's citation picker (Better BibTeX) and waits for the picks.
#[tauri::command]
pub async fn zotero_pick() -> Result<Vec<zotero::Pick>> {
    blocking(zotero::pick).await
}

fn zotero_web_file(app: &AppHandle) -> Result<PathBuf> {
    let dir = app
        .path()
        .app_local_data_dir()
        .map_err(|e| AppError::new(ErrorSource::App, "No folder for KernTeX's data").detail(e.to_string()))?;
    Ok(dir.join("zotero-web.json"))
}

fn zotero_account(app: &AppHandle) -> Option<zotero_web::Account> {
    zotero_web::load(&zotero_web_file(app).ok()?)
}

/// Searches the Zotero library (title, creator, year, citation key): the
/// local Zotero, else the online library if connected.
#[tauri::command]
pub async fn zotero_search(app: AppHandle, query: String) -> Result<Vec<Found>> {
    let account = zotero_account(&app);
    blocking(move || zotero_web::search_anywhere(account.as_ref(), &query)).await
}

/// The Zotero items behind these citation keys (unknown keys are left out).
#[tauri::command]
pub async fn zotero_resolve(app: AppHandle, keys: Vec<String>) -> Result<Vec<Found>> {
    let account = zotero_account(&app);
    blocking(move || zotero_web::resolve_anywhere(account.as_ref(), &keys)).await
}

/// `.bib` text for these entries (Better BibTeX locally, zotero.org online).
#[tauri::command]
pub async fn zotero_export(app: AppHandle, wanted: Vec<Wanted>, biblatex: bool) -> Result<String> {
    let account = zotero_account(&app);
    blocking(move || zotero_web::export_anywhere(account.as_ref(), &wanted, biblatex)).await
}

/// The connected zotero.org account, if any (never the key).
#[tauri::command]
pub fn zotero_web_account(app: AppHandle) -> Option<zotero_web::AccountInfo> {
    zotero_account(&app).map(|a| a.info())
}

/// Checks an API key with zotero.org and saves it.
#[tauri::command]
pub async fn zotero_web_connect(app: AppHandle, api_key: String) -> Result<zotero_web::AccountInfo> {
    let file = zotero_web_file(&app)?;
    blocking(move || zotero_web::connect(&file, &api_key)).await
}

/// Forgets the API key.
#[tauri::command]
pub async fn zotero_web_disconnect(app: AppHandle) -> Result<()> {
    let file = zotero_web_file(&app)?;
    blocking(move || zotero_web::disconnect(&file)).await
}

#[tauri::command]
pub async fn save_project_settings(root: String, settings: ProjectSettings) -> Result<()> {
    blocking(move || settings::save(Path::new(&root), &settings)).await
}

/// Misspelled words in `text` (the editor's content of `path`), in editor positions.
#[tauri::command]
pub async fn spell_check(
    root: String,
    path: String,
    text: String,
    main_file: Option<String>,
    fallback: Option<String>,
) -> Result<SpellResult> {
    blocking(move || spell::check_file(Path::new(&root), &path, &text, main_file.as_deref(), fallback.as_deref())).await
}

#[tauri::command]
pub async fn spell_suggest(language: Lang, word: String) -> Result<Vec<String>> {
    blocking(move || spell::speller().suggest(language, &word)).await
}

#[tauri::command]
pub async fn spell_add_word(root: String, word: String) -> Result<()> {
    blocking(move || spell::add_project_word(Path::new(&root), &word)).await
}

#[tauri::command]
pub async fn tex_root(root: String, path: String) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || settings::tex_root(Path::new(&root), &path)).await.ok().flatten()
}

#[tauri::command]
pub async fn new_project(parent: String, name: String, template: Template) -> Result<String> {
    blocking(move || templates::new_project(Path::new(&parent), &name, template).map(|p| p.display().to_string())).await
}

/// Creates (or reuses) the example project in the user's Documents folder
/// (on Android: the app's projects folder).
#[tauri::command]
pub async fn welcome_project(app: AppHandle, fresh: bool) -> Result<String> {
    let docs = documents_dir(&app)?;
    blocking(move || templates::ensure_welcome(&docs, fresh).map(|p| p.display().to_string())).await
}

/// Creates (or reuses) the Typst tour in the user's Documents folder.
#[tauri::command]
pub async fn typst_welcome_project(app: AppHandle, fresh: bool) -> Result<String> {
    let docs = documents_dir(&app)?;
    blocking(move || templates::ensure_typst_welcome(&docs, fresh).map(|p| p.display().to_string())).await
}

/// Where new projects go by default: Documents on the desktop, the app's
/// private projects folder on Android.
fn documents_dir(app: &AppHandle) -> Result<PathBuf> {
    #[cfg(target_os = "android")]
    {
        Ok(app.state::<crate::mobile::Dirs>().projects.clone())
    }
    #[cfg(not(target_os = "android"))]
    {
        let paths = app.path();
        paths
            .document_dir()
            .or_else(|_| {
                // No XDG user-dirs config (minimal Linux setups): ~/Documents if present, else ~.
                paths.home_dir().map(|h| if h.join("Documents").is_dir() { h.join("Documents") } else { h })
            })
            .map_err(|e| AppError::new(ErrorSource::FileSystem, "Couldn't find your Documents folder").detail(e.to_string()))
    }
}

#[tauri::command]
pub async fn import_zip(zip: String, dest_parent: String) -> Result<String> {
    blocking(move || archive::import_zip(Path::new(&zip), Path::new(&dest_parent)).map(|p| p.display().to_string())).await
}

#[tauri::command]
pub async fn export_zip(root: String, dest: String, clean: bool) -> Result<usize> {
    blocking(move || archive::export_zip(Path::new(&root), Path::new(&dest), clean)).await
}

fn pdf_path(root: &str, main_file: &str) -> Result<PathBuf> {
    let root = Path::new(root);
    project::resolve(root, main_file)?;
    let stem = Path::new(main_file).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(root.join(BUILD_DIR).join("out").join(format!("{stem}.pdf")))
}

/// The compiled PDF as raw bytes (no JSON number arrays).
#[tauri::command]
pub async fn read_pdf(root: String, main_file: String) -> Result<tauri::ipc::Response> {
    blocking(move || {
        let p = pdf_path(&root, &main_file)?;
        std::fs::read(&p).map(tauri::ipc::Response::new).map_err(|e| AppError::io("open the PDF", &p, e))
    })
    .await
}

#[tauri::command]
pub async fn export_pdf(root: String, main_file: String, dest: String) -> Result<()> {
    blocking(move || {
        let p = pdf_path(&root, &main_file)?;
        std::fs::copy(&p, &dest).map(|_| ()).map_err(|e| AppError::io("export the PDF to", Path::new(&dest), e))
    })
    .await
}

#[tauri::command]
pub async fn compile(
    app: AppHandle,
    state: State<'_, AppState>,
    hub: State<'_, Arc<Hub>>,
    request: CompileRequest,
) -> Result<CompileResult> {
    let cancel = state.compile.clone();
    let hub = hub.inner().clone();
    let progress_hub = hub.clone();
    let result = blocking(move || {
        // Stops a running build first and waits for it (one build at a time).
        compile::compile(&request, &cancel, |p| {
            progress_hub.compile_progress(&p);
            let _ = app.emit("compile://progress", p);
        })
    })
    .await;
    // Agents read the outcome through the MCP tools `compile` / `get_diagnostics`.
    hub.record_compile(&result);
    result
}

/// Source → PDF: where `line` of `file` was typeset (`None`: nowhere, e.g. a
/// file the main document doesn't include).
#[tauri::command]
pub async fn synctex_forward(
    state: State<'_, AppState>,
    root: String,
    main_file: String,
    file: String,
    line: u32,
) -> Result<Option<PdfSpot>> {
    let cache = state.synctex.clone();
    blocking(move || cache.forward(Path::new(&root), &main_file, &file, line)).await
}

/// PDF → source: the line behind the point (`x`, `y` in big points from the
/// page's top-left corner) on `page` (1-based).
#[tauri::command]
pub async fn synctex_backward(
    state: State<'_, AppState>,
    root: String,
    main_file: String,
    page: u32,
    x: f64,
    y: f64,
) -> Result<Option<SourceSpot>> {
    let cache = state.synctex.clone();
    blocking(move || cache.backward(Path::new(&root), &main_file, page, x, y)).await
}

#[tauri::command]
pub fn cancel_compile(state: State<'_, AppState>) -> bool {
    state.compile.cancel()
}

// ---------- Git ----------

#[tauri::command]
pub async fn git_status(root: String) -> Result<GitStatus> {
    blocking(move || git::status(Path::new(&root))).await
}

#[tauri::command]
pub async fn git_diff(root: String, path: String, old_path: Option<String>) -> Result<String> {
    blocking(move || git::diff(Path::new(&root), &path, old_path.as_deref())).await
}

/// A file's raw bytes in the last commit (`commit: None`), in a commit, or
/// (`before`) in that commit's parent: for the image and PDF diff.
#[tauri::command]
pub async fn git_file_bytes(root: String, commit: Option<String>, before: bool, path: String) -> Result<tauri::ipc::Response> {
    blocking(move || git::file_bytes(Path::new(&root), commit.as_deref(), before, &path).map(tauri::ipc::Response::new)).await
}

#[tauri::command]
pub async fn git_log(root: String, path: Option<String>, skip: u32, limit: Option<u32>) -> Result<HistoryPage> {
    blocking(move || git::log(Path::new(&root), path.as_deref(), skip, limit.unwrap_or(git::HISTORY_PAGE))).await
}

#[tauri::command]
pub async fn git_commit_files(root: String, hash: String) -> Result<Vec<CommitFile>> {
    blocking(move || git::commit_files(Path::new(&root), &hash)).await
}

#[tauri::command]
pub async fn git_commit_diff(root: String, hash: String, path: String, old_path: Option<String>) -> Result<String> {
    blocking(move || git::commit_diff(Path::new(&root), &hash, &path, old_path.as_deref())).await
}

#[tauri::command]
pub async fn git_discard(root: String, path: String, old_path: Option<String>) -> Result<()> {
    blocking(move || git::discard(Path::new(&root), &path, old_path.as_deref())).await
}

#[tauri::command]
pub async fn git_suggest_message(root: String) -> Result<String> {
    blocking(move || git::suggest_message(Path::new(&root))).await
}

#[tauri::command]
pub async fn git_init(root: String) -> Result<()> {
    blocking(move || git::init(Path::new(&root))).await
}

#[tauri::command]
pub async fn git_commit(root: String, message: String) -> Result<CommitInfo> {
    blocking(move || git::commit(Path::new(&root), &message)).await
}

/// Sign-in prompts go to the UI as `git://askpass` events; the answer comes
/// back through [`git_askpass_respond`]. `git://askpass-closed` tells the UI
/// that a prompt ended without an answer (timeout).
fn git_ask(app: &AppHandle, prompts: &Prompts) -> git::Ask {
    let (app, prompts) = (app.clone(), prompts.clone());
    Arc::new(move |prompt| {
        prompts.ask(
            prompt,
            |p| {
                let _ = app.emit("git://askpass", p);
            },
            |id| {
                let _ = app.emit("git://askpass-closed", id);
            },
            askpass::PROMPT_TIMEOUT,
        )
    })
}

#[tauri::command]
pub async fn git_pull(app: AppHandle, state: State<'_, AppState>, root: String) -> Result<PullResult> {
    let cancel = state.git.clone();
    let ask = git_ask(&app, &state.prompts);
    blocking(move || {
        git::pull(
            Path::new(&root),
            &cancel,
            |p| {
                let _ = app.emit("git://progress", p);
            },
            &ask,
        )
    })
    .await
}

#[tauri::command]
pub async fn git_push(app: AppHandle, state: State<'_, AppState>, root: String) -> Result<()> {
    let cancel = state.git.clone();
    let ask = git_ask(&app, &state.prompts);
    blocking(move || {
        git::push(
            Path::new(&root),
            &cancel,
            |p| {
                let _ = app.emit("git://progress", p);
            },
            &ask,
        )
    })
    .await
}

#[tauri::command]
pub fn git_cancel(state: State<'_, AppState>) -> bool {
    state.prompts.cancel_all();
    state.git.cancel()
}

/// The user's answer to a `git://askpass` prompt; `None` = canceled.
#[tauri::command]
pub fn git_askpass_respond(state: State<'_, AppState>, id: u64, answer: Option<Answer>) -> bool {
    state.prompts.respond(id, answer)
}

#[tauri::command]
pub async fn git_set_remote(root: String, url: String) -> Result<()> {
    blocking(move || git::set_remote(Path::new(&root), &url)).await
}

#[tauri::command]
pub async fn git_set_identity(root: String, name: String, email: String) -> Result<()> {
    blocking(move || git::set_identity(Path::new(&root), &name, &email)).await
}

#[tauri::command]
pub async fn git_abort_merge(root: String) -> Result<()> {
    blocking(move || git::abort_merge(Path::new(&root))).await
}

/// Asks the remote what's new. `quiet`: the background check, which never
/// asks for a sign-in and can't be canceled; otherwise like pull.
#[tauri::command]
pub async fn git_fetch(app: AppHandle, state: State<'_, AppState>, root: String, quiet: bool) -> Result<GitStatus> {
    let cancel = if quiet { git::GitCancel::default() } else { state.git.clone() };
    let ask = git_ask(&app, &state.prompts);
    blocking(move || {
        git::fetch(
            Path::new(&root),
            &cancel,
            |p| {
                let _ = app.emit("git://progress", p);
            },
            (!quiet).then_some(&ask),
        )
    })
    .await
}

/// Settles a conflicted file: chosen text, one side's whole file, as it is, or deleted.
#[tauri::command]
pub async fn git_resolve_conflict(root: String, path: String, resolution: git::Resolution) -> Result<()> {
    blocking(move || git::resolve_conflict(Path::new(&root), &path, &resolution)).await
}

// ---------- MCP server (see crate::mcp) ----------

/// Delivers the MCP hub's requests to the web UI as events.
pub struct TauriFrontend(pub AppHandle);

impl mcp::Frontend for TauriFrontend {
    fn emit(&self, event: &str, payload: serde_json::Value) {
        let _ = self.0.emit(event, payload);
    }
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpConfig {
    pub enabled: bool,
    pub allow_edits: bool,
    pub root: Option<String>,
    pub name: Option<String>,
    pub main_file: Option<String>,
    /// Where new projects go by default (for the `new_project` tool).
    pub projects_dir: Option<String>,
}

/// The UI reports what the user allows and which project is open.
#[tauri::command]
pub fn mcp_configure(hub: State<'_, Arc<Hub>>, config: McpConfig) {
    let project = config.root.map(|root| mcp::Project {
        root: PathBuf::from(root),
        name: config.name.unwrap_or_default(),
        main_file: config.main_file,
    });
    let projects_dir = config.projects_dir.filter(|d| !d.is_empty()).map(PathBuf::from);
    hub.configure(mcp::Config { enabled: config.enabled, allow_edits: config.allow_edits, project, projects_dir });
}

/// The UI's answer to an `mcp://request` event.
#[tauri::command]
pub fn mcp_respond(hub: State<'_, Arc<Hub>>, id: u64, ok: bool, value: Option<serde_json::Value>, error: Option<String>) {
    hub.respond(
        id,
        if ok { Ok(value.unwrap_or(serde_json::Value::Null)) } else { Err(error.unwrap_or_else(|| "KernTeX couldn't do that.".into())) },
    );
}

#[tauri::command]
pub fn mcp_clients(hub: State<'_, Arc<Hub>>) -> Vec<mcp::ClientInfo> {
    hub.clients()
}

#[tauri::command]
pub fn mcp_disconnect(hub: State<'_, Arc<Hub>>) {
    hub.disconnect_all();
}

/// The `kerntex-mcp` command to give to AI assistants.
#[tauri::command]
pub async fn mcp_setup(app: AppHandle) -> mcp::setup::McpSetup {
    let data = app.path().app_local_data_dir().ok();
    tauri::async_runtime::spawn_blocking(move || mcp::setup::setup(data.as_deref())).await.unwrap_or_else(|e| mcp::setup::McpSetup {
        command: None,
        problem: Some(e.to_string()),
        endpoint: String::new(),
        claude_code: None,
    })
}

/// Opens Cursor's or VS Code's "add MCP server" dialog for `kerntex-mcp`.
#[tauri::command]
pub async fn mcp_install_link(app: AppHandle, target: String) -> Result<()> {
    use tauri_plugin_opener::OpenerExt;
    let data = app.path().app_local_data_dir().ok();
    let setup = tauri::async_runtime::spawn_blocking(move || mcp::setup::setup(data.as_deref()))
        .await
        .map_err(|e| AppError::new(ErrorSource::App, "Internal task failed").detail(e.to_string()))?;
    let command =
        setup.command.ok_or_else(|| AppError::new(ErrorSource::App, "kerntex-mcp wasn't found").hint(setup.problem.unwrap_or_default()))?;
    let link = mcp::setup::install_link(&target, &command)
        .ok_or_else(|| AppError::new(ErrorSource::App, "Unknown AI assistant").detail(target.clone()))?;
    app.opener().open_url(link, None::<&str>).map_err(|e| {
        AppError::new(ErrorSource::App, "The link didn't open")
            .detail(e.to_string())
            .hint("Is the app installed? Otherwise copy the configuration and add it in the app's MCP settings.")
    })
}

/// Runs `claude mcp add --scope user kerntex -- <kerntex-mcp>`.
#[tauri::command]
pub async fn mcp_add_to_claude_code(app: AppHandle) -> Result<String> {
    let data = app.path().app_local_data_dir().ok();
    blocking(move || {
        let setup = mcp::setup::setup(data.as_deref());
        let command = setup
            .command
            .ok_or_else(|| AppError::new(ErrorSource::App, "kerntex-mcp wasn't found").hint(setup.problem.unwrap_or_default()))?;
        mcp::setup::add_to_claude_code(&command).map_err(|e| AppError::new(ErrorSource::App, "Couldn't connect Claude Code").detail(e))
    })
    .await
}

// ---------- Mobile ----------

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformInfo {
    /// Android (touch UI, projects live in the app).
    pub mobile: bool,
    /// Default folder for new projects.
    pub projects_dir: String,
    /// Git sign-ins are managed by KernTeX (no system credential manager).
    pub manages_git_logins: bool,
    /// “Sign in with GitHub” (device flow) is offered for those sign-ins.
    pub github_sign_in: bool,
}

#[tauri::command]
pub fn platform_info(app: AppHandle) -> PlatformInfo {
    PlatformInfo {
        mobile: cfg!(any(target_os = "android", target_os = "ios")),
        projects_dir: documents_dir(&app).map(|p| p.display().to_string()).unwrap_or_default(),
        manages_git_logins: git::credentials_file().is_some(),
        github_sign_in: git::credentials_file().is_some() && github::available(),
    }
}

#[tauri::command]
pub async fn list_projects(app: AppHandle) -> Result<Vec<project::ProjectEntry>> {
    let dir = documents_dir(&app)?;
    blocking(move || project::list_projects(&dir)).await
}

/// Deletes a project from the app's projects folder (Android).
#[tauri::command]
pub async fn delete_project(app: AppHandle, root: String) -> Result<()> {
    let dir = documents_dir(&app)?;
    blocking(move || project::delete_project(&dir, Path::new(&root))).await
}

/// Clones a repository into a new folder under `dest_parent` (the desktop's
/// choice) or the projects folder; progress arrives as `git://progress`.
#[tauri::command]
pub async fn git_clone(app: AppHandle, state: State<'_, AppState>, url: String, dest_parent: Option<String>) -> Result<String> {
    let dir = match dest_parent.filter(|d| !d.trim().is_empty()) {
        Some(d) => PathBuf::from(d),
        None => documents_dir(&app)?,
    };
    let cancel = state.git.clone();
    let ask = git_ask(&app, &state.prompts);
    blocking(move || {
        git::clone(
            &dir,
            &url,
            &cancel,
            |p| {
                let _ = app.emit("git://progress", p);
            },
            &ask,
        )
        .map(|p| p.display().to_string())
    })
    .await
}

fn credentials() -> Result<PathBuf> {
    git::credentials_file().ok_or_else(|| {
        AppError::new(ErrorSource::Git, "Sign-ins are managed by your system's Git")
            .hint("On the desktop, Git's credential manager handles sign-ins.")
    })
}

#[tauri::command]
pub fn git_logins() -> Vec<git::GitLogin> {
    git::credentials_file().map(|f| git::logins(&f)).unwrap_or_default()
}

#[tauri::command]
pub async fn git_save_login(host: String, username: String, token: String) -> Result<git::GitLogin> {
    blocking(move || git::save_login(&credentials()?, &host, &username, &token)).await
}

#[tauri::command]
pub async fn git_remove_login(host: String) -> Result<()> {
    blocking(move || git::remove_login(&credentials()?, &host)).await
}

/// Where a GitHub sign-in that waits for its confirmation is kept.
fn github_state() -> Result<PathBuf> {
    Ok(credentials()?.with_file_name("github-sign-in.json"))
}

/// Starts “Sign in with GitHub”: returns the code to confirm on github.com.
#[tauri::command]
pub async fn github_sign_in_start(state: State<'_, AppState>) -> Result<github::UserCode> {
    let file = github_state()?;
    let sign_in = state.github.clone();
    blocking(move || sign_in.start(&file)).await
}

/// The code that still waits for its confirmation (also after an app restart).
#[tauri::command]
pub fn github_sign_in_pending(state: State<'_, AppState>) -> Option<github::UserCode> {
    state.github.pending(&github_state().ok()?)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GithubProgress {
    /// Set once the code was confirmed and the sign-in is saved.
    pub login: Option<git::GitLogin>,
    /// GitHub couldn't be reached this time; the next poll tries again.
    pub offline: bool,
}

/// Asks GitHub once whether the code was confirmed; saves the sign-in if so.
#[tauri::command]
pub async fn github_sign_in_poll(state: State<'_, AppState>) -> Result<GithubProgress> {
    let credentials = credentials()?;
    let file = github_state()?;
    let sign_in = state.github.clone();
    blocking(move || match sign_in.poll(&file)? {
        github::Progress::Waiting { offline } => Ok(GithubProgress { login: None, offline }),
        github::Progress::Granted(g) => {
            Ok(GithubProgress { login: Some(git::save_login(&credentials, github::HOST, &g.username, &g.token)?), offline: false })
        }
    })
    .await
}

#[tauri::command]
pub fn github_sign_in_cancel(state: State<'_, AppState>) {
    if let Ok(file) = github_state() {
        state.github.cancel(&file);
    }
}

/// A file picked on the device: its name (folders stripped) and base64 content.
fn upload(name: &str, data: &str) -> Result<(String, Vec<u8>)> {
    use base64::Engine;
    let name = Path::new(name).file_name().map(|n| n.to_string_lossy().into_owned()).filter(|n| !n.is_empty() && n != "." && n != "..");
    let name = name.ok_or_else(|| AppError::new(ErrorSource::App, "The file has no name"))?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data.trim())
        .map_err(|e| AppError::new(ErrorSource::App, "The file didn't arrive intact").detail(e.to_string()).hint("Try adding it again."))?;
    Ok((name, bytes))
}

/// Writes uploaded bytes to a fresh temp folder as `name`; the folder is removed on drop.
struct TempUpload(PathBuf, PathBuf);
impl TempUpload {
    fn new(name: &str, bytes: &[u8]) -> Result<Self> {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("kerntex-upload-{stamp}"));
        std::fs::create_dir_all(&dir).map_err(|e| AppError::io("create", &dir, e))?;
        let file = dir.join(name);
        std::fs::write(&file, bytes).map_err(|e| AppError::io("save", &file, e))?;
        Ok(Self(dir, file))
    }
}
impl Drop for TempUpload {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Adds a file picked on the device to folder `dir` of the project; returns its project path.
#[tauri::command]
pub async fn upload_file(root: String, dir: String, name: String, data: String) -> Result<Vec<String>> {
    blocking(move || {
        let (name, bytes) = upload(&name, &data)?;
        let tmp = TempUpload::new(&name, &bytes)?;
        project::import_files(Path::new(&root), &dir, std::slice::from_ref(&tmp.1))
    })
    .await
}

/// Imports an uploaded ZIP (e.g. an Overleaf download) as a new project.
#[tauri::command]
pub async fn upload_zip(app: AppHandle, name: String, data: String) -> Result<String> {
    let dir = documents_dir(&app)?;
    blocking(move || {
        let (name, bytes) = upload(&name, &data)?;
        let tmp = TempUpload::new(&name, &bytes)?;
        archive::import_zip(&tmp.1, &dir).map(|p| p.display().to_string())
    })
    .await
}

/// Exports to a file in the app's cache, for sharing or saving through Android.
/// kind: "pdf" | "zip" | "clean-zip". Returns the file's absolute path.
#[tauri::command]
pub async fn export_for_share(app: AppHandle, root: String, main_file: Option<String>, kind: String) -> Result<String> {
    let base = app
        .path()
        .app_cache_dir()
        .map_err(|e| AppError::new(ErrorSource::FileSystem, "Couldn't find the app's cache folder").detail(e.to_string()))?
        .join("share");
    blocking(move || {
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).map_err(|e| AppError::io("create", &base, e))?;
        let name = Path::new(&root).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "project".into());
        match kind.as_str() {
            "pdf" => {
                let main = main_file.ok_or_else(|| AppError::new(ErrorSource::App, "No main file").hint("Choose the main file first."))?;
                let src = pdf_path(&root, &main)?;
                let stem = Path::new(&main).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| name.clone());
                let dest = base.join(format!("{stem}.pdf"));
                std::fs::copy(&src, &dest)
                    .map_err(|e| AppError::io("export the PDF from", &src, e).hint("Compile the document first, then export the PDF."))?;
                Ok(dest.display().to_string())
            }
            "zip" | "clean-zip" => {
                let dest = base.join(format!("{name}.zip"));
                archive::export_zip(Path::new(&root), &dest, kind == "clean-zip")?;
                Ok(dest.display().to_string())
            }
            other => Err(AppError::new(ErrorSource::App, format!("Unknown export “{other}”"))),
        }
    })
    .await
}

/// Event a menu click emits; the payload is the command id.
pub const MENU_EVENT: &str = "menu://command";

/// Builds, updates, shows or hides the native menu bar from the frontend's
/// command registry (see `core::menu`). Synchronous, so it runs on the main
/// thread like all menu work.
#[cfg(mobile)]
#[tauri::command]
pub fn set_menu(spec: MenuSpec) -> Result<()> {
    // Phones and tablets have no menu bar; every action is in the command palette.
    let _ = spec;
    Ok(())
}

#[cfg(desktop)]
#[tauri::command]
pub fn set_menu(window: Window, state: State<'_, AppState>, spec: MenuSpec) -> Result<()> {
    let failed = |e: tauri::Error| {
        AppError::new(ErrorSource::App, "Couldn't update the menu bar")
            .detail(e.to_string())
            .hint("Every action is still in the command palette (Ctrl+K).")
    };
    let style = MenuStyle::current();
    let mut current = state.menu.lock().unwrap_or_else(|e| e.into_inner());
    let layout = menu::layout(&spec.commands, &spec.recent, style);
    match current.as_mut() {
        Some(m) if menu::same_structure(&m.layout, &layout) => {
            for (old, new) in
                m.layout.iter().flat_map(|t| t.sections.iter().flatten()).zip(layout.iter().flat_map(|t| t.sections.iter().flatten()))
            {
                if old.enabled != new.enabled {
                    if let Some(item) = m.items.get(&new.id) {
                        item.set_enabled(new.enabled).map_err(failed)?;
                    }
                }
            }
            m.layout = layout;
        }
        // Nothing to rebuild while the menu bar is off and was never built.
        None if !spec.visible && style == MenuStyle::Standard => return Ok(()),
        _ => {
            let (built, items) = build_menu(&window, &layout).map_err(failed)?;
            // macOS has one menu bar for the whole app (replacing Tauri's default one).
            #[cfg(target_os = "macos")]
            window.app_handle().set_menu(built).map_err(failed)?;
            #[cfg(not(target_os = "macos"))]
            window.set_menu(built).map_err(failed)?;
            #[cfg(target_os = "linux")]
            {
                // Queued after the menu's own main-thread work, so its widgets exist.
                let w = window.clone();
                window.run_on_main_thread(move || gtk_shortcut_labels(&w)).map_err(failed)?;
            }
            *current = Some(NativeMenu { layout, items, shown: true });
        }
    }
    // macOS can't hide its menu bar (the setting isn't offered there).
    #[cfg(not(target_os = "macos"))]
    if let Some(m) = current.as_mut() {
        if m.shown != spec.visible {
            if spec.visible { window.show_menu() } else { window.hide_menu() }.map_err(failed)?;
            m.shown = spec.visible;
        }
    }
    Ok(())
}

#[cfg(desktop)]
type BuiltMenu = (Menu<Wry>, HashMap<String, MenuItem<Wry>>);

#[cfg(desktop)]
fn build_menu(window: &Window, layout: &[TopMenu]) -> tauri::Result<BuiltMenu> {
    let menu = Menu::new(window)?;
    let mut items = HashMap::new();
    for top in layout {
        let sub = Submenu::new(window, &top.title, true)?;
        for (i, section) in top.sections.iter().enumerate() {
            if i > 0 {
                sub.append(&PredefinedMenuItem::separator(window)?)?;
            }
            for e in section {
                if let Some(native) = e.native {
                    sub.append(&native_item(window, native)?)?;
                    continue;
                }
                if !e.children.is_empty() {
                    // A submenu (File → Open recent); its items are always enabled.
                    let nested = Submenu::new(window, &e.label, e.enabled)?;
                    for c in &e.children {
                        nested.append(&MenuItem::with_id(window, &c.id, &c.label, c.enabled, None::<&str>)?)?;
                    }
                    sub.append(&nested)?;
                    continue;
                }
                // Only macOS gets a real accelerator; elsewhere the shortcut is part of the label, see `core::menu`.
                let item = MenuItem::with_id(window, &e.id, &e.label, e.enabled, e.accelerator.as_deref())?;
                sub.append(&item)?;
                items.insert(e.id.clone(), item);
            }
        }
        menu.append(&sub)?;
        #[cfg(target_os = "macos")]
        match top.title.as_str() {
            menu::WINDOW_MENU_TITLE => sub.set_as_windows_menu_for_nsapp()?,
            menu::HELP_MENU_TITLE => sub.set_as_help_menu_for_nsapp()?,
            _ => {}
        }
    }
    Ok((menu, items))
}

/// The platform's own menu items (macOS app, Edit and Window menus).
#[cfg(desktop)]
fn native_item(window: &Window, item: NativeItem) -> tauri::Result<PredefinedMenuItem<Wry>> {
    use NativeItem::*;
    match item {
        Undo => PredefinedMenuItem::undo(window, None),
        Redo => PredefinedMenuItem::redo(window, None),
        Cut => PredefinedMenuItem::cut(window, None),
        Copy => PredefinedMenuItem::copy(window, None),
        Paste => PredefinedMenuItem::paste(window, None),
        SelectAll => PredefinedMenuItem::select_all(window, None),
        Services => PredefinedMenuItem::services(window, None),
        Hide => PredefinedMenuItem::hide(window, None),
        HideOthers => PredefinedMenuItem::hide_others(window, None),
        ShowAll => PredefinedMenuItem::show_all(window, None),
        Quit => PredefinedMenuItem::quit(window, None),
        CloseWindow => PredefinedMenuItem::close_window(window, None),
        Minimize => PredefinedMenuItem::minimize(window, None),
        Zoom => PredefinedMenuItem::maximize(window, None),
        Fullscreen => PredefinedMenuItem::fullscreen(window, None),
    }
}

/// GTK shows a tab in a label as a plain gap. Moves the shortcut after the
/// tab into the item's accelerator *label* (right-aligned, like Windows does
/// with the tab) without registering an accelerator, see `core::menu`.
#[cfg(target_os = "linux")]
fn gtk_shortcut_labels(window: &Window) {
    use gtk::prelude::*;
    let Ok(vbox) = window.default_vbox() else { return };
    let bars = vbox.children().into_iter().filter_map(|w| w.downcast::<gtk::MenuBar>().ok());
    let menus = bars.flat_map(|bar| bar.children()).filter_map(|w| w.downcast::<gtk::MenuItem>().ok()?.submenu());
    for item in menus.flat_map(|m| m.downcast::<gtk::Menu>().map(|m| m.children()).unwrap_or_default()) {
        let Some(label) = item.downcast_ref::<gtk::MenuItem>().and_then(|i| i.child()).and_then(|c| c.downcast::<gtk::AccelLabel>().ok())
        else {
            continue;
        };
        let text = label.label();
        let Some((title, shortcut)) = text.split_once('\t') else { continue };
        let Some(accel) = menu::gtk_accelerator(shortcut) else { continue };
        let (key, mods) = gtk::accelerator_parse(&accel);
        if key != 0 {
            label.set_label(title);
            label.set_accel(key, mods);
        }
    }
}

/// A crash report from an earlier run that the user hasn't seen yet (core/crash.rs).
/// Nothing is sent: the app offers to open a pre-filled GitHub issue.
#[tauri::command]
pub fn take_crash_report() -> Option<crate::core::crash::CrashReport> {
    crate::core::crash::take_unseen(crate::core::crash::dir()?)
}

/// Opens the folder with the local crash reports.
#[tauri::command]
pub fn open_crash_folder(app: AppHandle) -> Result<()> {
    use tauri_plugin_opener::OpenerExt;
    let dir = crate::core::crash::dir().ok_or_else(|| AppError::new(ErrorSource::App, "No crash reports folder"))?;
    app.opener()
        .open_path(dir.to_string_lossy(), None::<&str>)
        .map_err(|e| AppError::new(ErrorSource::App, "The folder didn't open").detail(e.to_string()))
}

/// The Microsoft Store product id (Partner Center).
const STORE_PRODUCT_ID: &str = "9N1BJ7BFR7T7";

/// Installed from the Microsoft Store: the executable lives in the MSIX package folder.
#[tauri::command]
pub fn is_store_install() -> bool {
    cfg!(windows) && std::env::current_exe().is_ok_and(|p| p.to_string_lossy().to_ascii_lowercase().contains(r"\windowsapps\"))
}

/// Opens the Store's "Rate and review" page for KernTeX.
#[tauri::command]
pub fn open_store_review(app: AppHandle) -> Result<()> {
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .open_url(format!("ms-windows-store://review/?ProductId={STORE_PRODUCT_ID}"), None::<&str>)
        .map_err(|e| AppError::new(ErrorSource::App, "The Microsoft Store didn't open").detail(e.to_string()))
}
