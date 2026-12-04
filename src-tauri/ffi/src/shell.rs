//! The commands of a user interface that isn't Tauri: the same names,
//! arguments and results as `src-tauri/src/commands.rs`, as JSON. Like there,
//! no logic lives here beyond argument plumbing and event emission.
//!
//! Left out: the MCP server and the menu bar (desktop only), Zotero's local
//! citation picker, and the base64 uploads (a native shell has real file
//! paths: `import_files`, `import_zip`). Added: `pdf_path`, because a native
//! PDF view opens the file itself.

use kerntex_lib::core::askpass::{self, Answer, Prompts};
use kerntex_lib::core::compile::{self, CancelHandle, CompileRequest};
use kerntex_lib::core::error::{AppError, ErrorSource, Result};
use kerntex_lib::core::git::{self, GitCancel};
use kerntex_lib::core::project::{self, BUILD_DIR};
use kerntex_lib::core::settings::{self, ProjectSettings};
use kerntex_lib::core::spell::{self, Lang};
use kerntex_lib::core::synctex;
use kerntex_lib::core::templates::{self, Template};
use kerntex_lib::core::watch::{self, ProjectWatcher};
use kerntex_lib::core::zotero_library::Wanted;
use kerntex_lib::core::{archive, github, refs, typst_sync, zotero_web};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Folders the app works in.
#[derive(Debug, Clone, Deserialize)]
pub struct Dirs {
    /// Projects the user creates, clones or imports.
    pub projects: PathBuf,
    /// Private data (configuration, sign-ins, trash).
    pub data: PathBuf,
    /// Recreatable data (temp files, exports for sharing).
    pub cache: PathBuf,
}

/// Delivers an event (`compile://progress`, `git://askpass` …) to the UI.
pub type Emit = Arc<dyn Fn(&str, Value) + Send + Sync>;

/// The core plus the state one running app keeps.
pub struct Shell {
    dirs: Dirs,
    emit: Emit,
    compile: CancelHandle,
    git: GitCancel,
    /// Sign-in prompts of a running pull/push, waiting for the user.
    prompts: Prompts,
    /// “Sign in with GitHub”, while it waits for the user's confirmation.
    github: Arc<github::SignIn>,
    /// Watches the open project for changes made outside KernTeX.
    watcher: Mutex<Option<ProjectWatcher>>,
    synctex: Arc<synctex::Cache>,
}

/// The arguments of one call: a JSON object, read by name.
struct Args(Value);

impl Args {
    /// A missing argument reads as `null`, so optional ones may be left out.
    fn get<T: DeserializeOwned>(&self, name: &str) -> Result<T> {
        let value = self.0.get(name).cloned().unwrap_or(Value::Null);
        serde_json::from_value(value).map_err(|e| {
            AppError::new(ErrorSource::App, format!("Invalid argument “{name}”"))
                .detail(e.to_string())
                .hint("Please report this on GitHub.")
        })
    }

    fn text(&self, name: &str) -> Result<String> {
        self.get(name)
    }

    fn path(&self, name: &str) -> Result<PathBuf> {
        self.text(name).map(PathBuf::from)
    }
}

fn out<T: Serialize>(value: T) -> Result<Value> {
    serde_json::to_value(value).map_err(|e| AppError::new(ErrorSource::App, "Couldn't encode the result").detail(e.to_string()))
}

fn shown(path: PathBuf) -> String {
    path.display().to_string()
}

fn pdf_path(root: &Path, main_file: &str) -> Result<PathBuf> {
    project::resolve(root, main_file)?;
    let stem = Path::new(main_file).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(root.join(BUILD_DIR).join("out").join(format!("{stem}.pdf")))
}

fn credentials() -> Result<PathBuf> {
    git::credentials_file().ok_or_else(|| {
        AppError::new(ErrorSource::Git, "Sign-ins are managed by your system's Git")
            .hint("On the desktop, Git's credential manager handles sign-ins.")
    })
}

/// Where a GitHub sign-in that waits for its confirmation is kept.
fn github_state() -> Result<PathBuf> {
    Ok(credentials()?.with_file_name("github-sign-in.json"))
}

impl Shell {
    /// Creates the folders and, on Android, the environment Tectonic and Git
    /// need inside the app sandbox (`kerntex_lib::mobile`).
    pub fn new(dirs: Dirs, emit: Emit) -> Self {
        #[cfg(target_os = "android")]
        kerntex_lib::mobile::init(&kerntex_lib::mobile::Dirs {
            projects: dirs.projects.clone(),
            data: dirs.data.clone(),
            cache: dirs.cache.clone(),
        });
        for dir in [&dirs.projects, &dirs.data, &dirs.cache] {
            let _ = std::fs::create_dir_all(dir);
        }
        Self {
            dirs,
            emit,
            compile: CancelHandle::default(),
            git: GitCancel::default(),
            prompts: Prompts::default(),
            github: Arc::default(),
            watcher: Mutex::new(None),
            synctex: Arc::default(),
        }
    }

    fn emitter<T: Serialize>(&self, event: &'static str) -> impl Fn(T) + Send + Sync + 'static {
        let emit = self.emit.clone();
        move |payload| emit(event, serde_json::to_value(payload).unwrap_or(Value::Null))
    }

    /// Sign-in prompts go to the UI as `git://askpass` events; the answer
    /// comes back through `git_askpass_respond`.
    fn ask(&self) -> git::Ask {
        let (prompts, emit) = (self.prompts.clone(), self.emit.clone());
        Arc::new(move |prompt| {
            let (shown, closed) = (emit.clone(), emit.clone());
            prompts.ask(
                prompt,
                move |p| shown("git://askpass", serde_json::to_value(p).unwrap_or(Value::Null)),
                move |id| closed("git://askpass-closed", json!(id)),
                askpass::PROMPT_TIMEOUT,
            )
        })
    }

    fn zotero_file(&self) -> PathBuf {
        self.dirs.data.join("zotero-web.json")
    }

    /// Runs one command to its end; long ones (compile, pull, clone) block,
    /// so call from a worker thread.
    pub fn call(&self, command: &str, args: Value) -> Result<Value> {
        let a = Args(args);
        match command {
            // ---------- Projects and files ----------
            "platform_info" => Ok(json!({
                "mobile": cfg!(any(target_os = "android", target_os = "ios")),
                "projectsDir": self.dirs.projects.display().to_string(),
                "managesGitLogins": git::credentials_file().is_some(),
                "githubSignIn": git::credentials_file().is_some() && github::available(),
                "version": env!("CARGO_PKG_VERSION"),
            })),
            "detect_engines" => out(compile::detect_engines()),
            "list_projects" => out(project::list_projects(&self.dirs.projects)?),
            "delete_project" => out(project::delete_project(&self.dirs.projects, &a.path("root")?)?),
            "new_project" => {
                let parent = a.get::<Option<PathBuf>>("parent")?.unwrap_or_else(|| self.dirs.projects.clone());
                out(shown(templates::new_project(&parent, &a.text("name")?, a.get::<Template>("template")?)?))
            }
            "welcome_project" => out(shown(templates::ensure_welcome(&self.dirs.projects, a.get("fresh")?)?)),
            "typst_welcome_project" => out(shown(templates::ensure_typst_welcome(&self.dirs.projects, a.get("fresh")?)?)),
            "open_project" => out(project::open(&a.path("root")?)?),
            "read_tree" => out(project::read_tree(&a.path("root")?)?),
            "project_exists" => out(a.path("root")?.is_dir()),
            "read_file" => out(project::read_text(&a.path("root")?, &a.text("path")?)?),
            "write_file" => {
                let expected: Option<String> = a.get("expected")?;
                out(project::write_text_checked(&a.path("root")?, &a.text("path")?, &a.text("content")?, expected.as_deref())?)
            }
            "create_file" => out(project::create_file(&a.path("root")?, &a.text("path")?)?),
            "create_dir" => out(project::create_dir(&a.path("root")?, &a.text("path")?)?),
            "rename_path" => out(project::rename(&a.path("root")?, &a.text("from")?, &a.text("to")?)?),
            "trash_path" => out(project::trash(&a.path("root")?, &a.text("path")?)?),
            "import_files" => out(project::import_files(&a.path("root")?, &a.text("dir")?, &a.get::<Vec<PathBuf>>("sources")?)?),
            "save_project_settings" => out(settings::save(&a.path("root")?, &a.get::<ProjectSettings>("settings")?)?),
            "tex_root" => out(settings::tex_root(&a.path("root")?, &a.text("path")?)),
            "scan_refs" => {
                let root = a.path("root")?;
                let tree = project::read_tree(&root)?;
                out(refs::scan(&root, &tree))
            }
            "watch_project" => {
                let root = a.path("root")?;
                let mut slot = self.watcher.lock().unwrap_or_else(|e| e.into_inner());
                if slot.as_ref().is_some_and(|w| w.root() == root) {
                    return Ok(Value::Null);
                }
                *slot = None;
                // Another project: forget the kept Typst document of the previous one.
                typst_sync::release(Some(&root));
                let (emit, event_root) = (self.emit.clone(), root.display().to_string());
                *slot = Some(watch::watch(&root, move |changes| emit("fs://changed", json!({ "root": event_root, "changes": changes })))?);
                Ok(Value::Null)
            }
            "unwatch_project" => {
                *self.watcher.lock().unwrap_or_else(|e| e.into_inner()) = None;
                typst_sync::release(None);
                Ok(Value::Null)
            }

            // ---------- ZIP, PDF, sharing ----------
            "import_zip" => {
                let parent = a.get::<Option<PathBuf>>("destParent")?.unwrap_or_else(|| self.dirs.projects.clone());
                out(shown(archive::import_zip(&a.path("zip")?, &parent)?))
            }
            "export_zip" => out(archive::export_zip(&a.path("root")?, &a.path("dest")?, a.get("clean")?)?),
            // The compiled PDF's path, or null before the first successful build.
            "pdf_path" => {
                let p = pdf_path(&a.path("root")?, &a.text("mainFile")?)?;
                out(p.is_file().then(|| shown(p)))
            }
            "export_pdf" => {
                let (src, dest) = (pdf_path(&a.path("root")?, &a.text("mainFile")?)?, a.path("dest")?);
                std::fs::copy(&src, &dest).map_err(|e| AppError::io("export the PDF to", &dest, e))?;
                Ok(Value::Null)
            }
            "export_for_share" => out(self.export_for_share(&a.path("root")?, a.get("mainFile")?, &a.text("kind")?)?),

            // ---------- Compiling ----------
            "compile" => {
                let request: CompileRequest = a.get("request")?;
                // Only one build at a time: stop a running one and wait for it to wind down.
                if self.compile.cancel() {
                    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
                    while self.compile.is_running() && std::time::Instant::now() < deadline {
                        std::thread::sleep(std::time::Duration::from_millis(20));
                    }
                }
                out(compile::compile(&request, &self.compile, self.emitter("compile://progress"))?)
            }
            "cancel_compile" => out(self.compile.cancel()),
            "synctex_forward" => out(self.synctex.forward(&a.path("root")?, &a.text("mainFile")?, &a.text("file")?, a.get("line")?)?),
            "synctex_backward" => {
                out(self.synctex.backward(&a.path("root")?, &a.text("mainFile")?, a.get("page")?, a.get("x")?, a.get("y")?)?)
            }

            // ---------- Spell checking ----------
            "spell_check" => {
                let (main, fallback): (Option<String>, Option<String>) = (a.get("mainFile")?, a.get("fallback")?);
                out(spell::check_file(&a.path("root")?, &a.text("path")?, &a.text("text")?, main.as_deref(), fallback.as_deref())?)
            }
            "spell_suggest" => out(spell::speller().suggest(a.get::<Lang>("language")?, &a.text("word")?)?),
            "spell_add_word" => out(spell::add_project_word(&a.path("root")?, &a.text("word")?)?),

            // ---------- Git ----------
            "git_status" => out(git::status(&a.path("root")?)?),
            "git_diff" => {
                let old: Option<String> = a.get("oldPath")?;
                out(git::diff(&a.path("root")?, &a.text("path")?, old.as_deref())?)
            }
            "git_suggest_message" => out(git::suggest_message(&a.path("root")?)?),
            "git_init" => out(git::init(&a.path("root")?)?),
            "git_commit" => out(git::commit(&a.path("root")?, &a.text("message")?)?),
            "git_pull" => out(git::pull(&a.path("root")?, &self.git, self.emitter("git://progress"), &self.ask())?),
            "git_push" => out(git::push(&a.path("root")?, &self.git, self.emitter("git://progress"), &self.ask())?),
            "git_fetch" => {
                // `quiet`: the background check, which never asks for a sign-in and can't be canceled.
                let quiet: bool = a.get("quiet")?;
                let cancel = if quiet { GitCancel::default() } else { self.git.clone() };
                let ask = self.ask();
                out(git::fetch(&a.path("root")?, &cancel, self.emitter("git://progress"), (!quiet).then_some(&ask))?)
            }
            "git_clone" => {
                out(shown(git::clone(&self.dirs.projects, &a.text("url")?, &self.git, self.emitter("git://progress"), &self.ask())?))
            }
            "git_cancel" => {
                self.prompts.cancel_all();
                out(self.git.cancel())
            }
            "git_askpass_respond" => out(self.prompts.respond(a.get("id")?, a.get::<Option<Answer>>("answer")?)),
            "git_set_remote" => out(git::set_remote(&a.path("root")?, &a.text("url")?)?),
            "git_set_identity" => out(git::set_identity(&a.path("root")?, &a.text("name")?, &a.text("email")?)?),
            "git_abort_merge" => out(git::abort_merge(&a.path("root")?)?),
            "git_resolve_conflict" => {
                let content: Option<String> = a.get("content")?;
                out(git::resolve_conflict(&a.path("root")?, &a.text("path")?, content.as_deref())?)
            }
            "git_logins" => out(git::credentials_file().map(|f| git::logins(&f)).unwrap_or_default()),
            "git_save_login" => out(git::save_login(&credentials()?, &a.text("host")?, &a.text("username")?, &a.text("token")?)?),
            "git_remove_login" => out(git::remove_login(&credentials()?, &a.text("host")?)?),
            "github_sign_in_start" => out(self.github.start(&github_state()?)?),
            "github_sign_in_pending" => out(github_state().ok().and_then(|f| self.github.pending(&f))),
            "github_sign_in_poll" => {
                let credentials = credentials()?;
                match self.github.poll(&github_state()?)? {
                    github::Progress::Waiting { offline } => Ok(json!({ "login": null, "offline": offline })),
                    github::Progress::Granted(g) => {
                        let login = git::save_login(&credentials, github::HOST, &g.username, &g.token)?;
                        Ok(json!({ "login": login, "offline": false }))
                    }
                }
            }
            "github_sign_in_cancel" => {
                if let Ok(file) = github_state() {
                    self.github.cancel(&file);
                }
                Ok(Value::Null)
            }

            // ---------- Zotero (online library) ----------
            "zotero_search" => out(zotero_web::search_anywhere(zotero_web::load(&self.zotero_file()).as_ref(), &a.text("query")?)?),
            "zotero_resolve" => {
                out(zotero_web::resolve_anywhere(zotero_web::load(&self.zotero_file()).as_ref(), &a.get::<Vec<String>>("keys")?)?)
            }
            "zotero_export" => out(zotero_web::export_anywhere(
                zotero_web::load(&self.zotero_file()).as_ref(),
                &a.get::<Vec<Wanted>>("wanted")?,
                a.get("biblatex")?,
            )?),
            "zotero_web_account" => out(zotero_web::load(&self.zotero_file()).map(|account| account.info())),
            "zotero_web_connect" => out(zotero_web::connect(&self.zotero_file(), &a.text("apiKey")?)?),
            "zotero_web_disconnect" => out(zotero_web::disconnect(&self.zotero_file())?),

            other => Err(AppError::new(ErrorSource::App, format!("Unknown command “{other}”")).hint("Please report this on GitHub.")),
        }
    }

    /// Exports to a file in the app's cache, for sharing or saving through
    /// the system. kind: "pdf" | "zip" | "clean-zip". Returns the file's path.
    fn export_for_share(&self, root: &Path, main_file: Option<String>, kind: &str) -> Result<String> {
        let base = self.dirs.cache.join("share");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).map_err(|e| AppError::io("create", &base, e))?;
        let name = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "project".into());
        match kind {
            "pdf" => {
                let main = main_file.ok_or_else(|| AppError::new(ErrorSource::App, "No main file").hint("Choose the main file first."))?;
                let src = pdf_path(root, &main)?;
                let stem = Path::new(&main).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or(name);
                let dest = base.join(format!("{stem}.pdf"));
                std::fs::copy(&src, &dest)
                    .map_err(|e| AppError::io("export the PDF from", &src, e).hint("Compile the document first, then export the PDF."))?;
                Ok(shown(dest))
            }
            "zip" | "clean-zip" => {
                let dest = base.join(format!("{name}.zip"));
                archive::export_zip(root, &dest, kind == "clean-zip")?;
                Ok(shown(dest))
            }
            other => Err(AppError::new(ErrorSource::App, format!("Unknown export “{other}”"))),
        }
    }
}
