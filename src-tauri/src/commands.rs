//! Tauri commands: thin wrappers around `core`. No logic lives here beyond
//! argument plumbing, threading and event emission.

use crate::core::archive;
use crate::core::compile::{self, CancelHandle, CompileRequest, CompileResult, EngineStatus};
use crate::core::error::{AppError, ErrorSource, Result};
use crate::core::git::{self, CommitInfo, GitCancel, GitStatus, PullResult};
use crate::core::project::{self, FileNode, ProjectInfo, BUILD_DIR};
use crate::core::refs::{self, ProjectRefs};
use crate::core::settings::{self, ProjectSettings};
use crate::core::spell::{self, Lang, SpellResult};
use crate::core::synctex::{self, PdfSpot, SourceSpot};
use crate::core::templates::{self, Template};
use crate::core::typst_sync;
use crate::core::watch::{self, ProjectWatcher};
use crate::mcp::{self, Hub};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(Default)]
pub struct AppState {
    pub compile: CancelHandle,
    pub git: GitCancel,
    /// Watches the open project for changes made outside KernTeX.
    pub watcher: Mutex<Option<ProjectWatcher>>,
    /// Parsed SyncTeX file of the last PDF ↔ source jump (LaTeX; Typst keeps
    /// the document of its last build in `core::typst_sync`).
    pub synctex: Arc<synctex::Cache>,
}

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
    let mut slot = state.watcher.lock().unwrap();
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
    *state.watcher.lock().unwrap() = None;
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
        return Ok(app.state::<crate::mobile::Dirs>().projects.clone());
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
        // Only one build at a time: stop a running one and wait for it to wind down.
        if cancel.cancel() {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while cancel.is_running() && std::time::Instant::now() < deadline {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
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

#[tauri::command]
pub async fn git_pull(app: AppHandle, state: State<'_, AppState>, root: String) -> Result<PullResult> {
    let cancel = state.git.clone();
    blocking(move || {
        git::pull(Path::new(&root), &cancel, |p| {
            let _ = app.emit("git://progress", p);
        })
    })
    .await
}

#[tauri::command]
pub async fn git_push(app: AppHandle, state: State<'_, AppState>, root: String) -> Result<()> {
    let cancel = state.git.clone();
    blocking(move || {
        git::push(Path::new(&root), &cancel, |p| {
            let _ = app.emit("git://progress", p);
        })
    })
    .await
}

#[tauri::command]
pub fn git_cancel(state: State<'_, AppState>) -> bool {
    state.git.cancel()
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
}

/// The UI reports what the user allows and which project is open.
#[tauri::command]
pub fn mcp_configure(hub: State<'_, Arc<Hub>>, config: McpConfig) {
    let project = config.root.map(|root| mcp::Project {
        root: PathBuf::from(root),
        name: config.name.unwrap_or_default(),
        main_file: config.main_file,
    });
    hub.configure(mcp::Config { enabled: config.enabled, allow_edits: config.allow_edits, project });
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
}

#[tauri::command]
pub fn platform_info(app: AppHandle) -> PlatformInfo {
    PlatformInfo {
        mobile: cfg!(any(target_os = "android", target_os = "ios")),
        projects_dir: documents_dir(&app).map(|p| p.display().to_string()).unwrap_or_default(),
        manages_git_logins: git::credentials_file().is_some(),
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

/// Clones a repository into the projects folder; progress arrives as `git://progress`.
#[tauri::command]
pub async fn git_clone(app: AppHandle, state: State<'_, AppState>, url: String) -> Result<String> {
    let dir = documents_dir(&app)?;
    let cancel = state.git.clone();
    blocking(move || {
        git::clone(&dir, &url, &cancel, |p| {
            let _ = app.emit("git://progress", p);
        })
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

/// A file picked on the device, sent as raw bytes; `x-name` header = file name.
fn upload(request: &tauri::ipc::Request<'_>) -> Result<(String, Vec<u8>)> {
    let header = |k: &str| -> Result<String> {
        let v = request.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or("");
        // Headers carry URI-encoded values (file names may be non-ASCII).
        Ok(percent_decode(v))
    };
    let name = header("x-name")?;
    let name = Path::new(&name).file_name().map(|n| n.to_string_lossy().into_owned()).filter(|n| !n.is_empty() && n != "." && n != "..");
    let name = name.ok_or_else(|| AppError::new(ErrorSource::App, "The file has no name"))?;
    match request.body() {
        tauri::ipc::InvokeBody::Raw(b) => Ok((name, b.clone())),
        _ => Err(AppError::new(ErrorSource::App, "No file data received")),
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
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

/// Adds an uploaded file to folder `x-dir` of project `x-root`; returns its project path.
#[tauri::command]
pub async fn upload_file(request: tauri::ipc::Request<'_>) -> Result<Vec<String>> {
    let (name, bytes) = upload(&request)?;
    let h = |k: &str| percent_decode(request.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or(""));
    let (root, dir) = (h("x-root"), h("x-dir"));
    blocking(move || {
        let tmp = TempUpload::new(&name, &bytes)?;
        project::import_files(Path::new(&root), &dir, std::slice::from_ref(&tmp.1))
    })
    .await
}

/// Imports an uploaded ZIP (e.g. an Overleaf download) as a new project.
#[tauri::command]
pub async fn upload_zip(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<String> {
    let (name, bytes) = upload(&request)?;
    let dir = documents_dir(&app)?;
    blocking(move || {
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
