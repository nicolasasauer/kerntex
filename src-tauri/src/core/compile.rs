//! Running the TeX engine with live progress, cancellation and parsed results.

use super::buildinfo::{self, BuildDetails};
use super::causes;
#[cfg(test)]
use super::diagnostics::Fix;
use super::diagnostics::{self, Diagnostic, Severity};
use super::downloads::{dir_size, DownloadProgress, DownloadTracker};
use super::error::{AppError, ErrorSource, Result};
use super::project::{self, BUILD_DIR};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Engine {
    /// Bundled, self-contained; downloads packages on demand.
    Tectonic,
    /// System TeX distribution (TeX Live / MiKTeX) via latexmk.
    Latexmk,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TexFlavor {
    Pdflatex,
    Xelatex,
    Lualatex,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompileRequest {
    pub root: String,
    pub main_file: String,
    pub engine: Engine,
    /// Only used by latexmk (Tectonic is always XeTeX-based).
    pub flavor: TexFlavor,
    /// Let the document run programs (`-shell-escape`, for minted and the like).
    /// Only latexmk gets it: Tectonic stays in its sandbox. The user allows it
    /// per project on this computer; the project's own files can't turn it on.
    #[serde(default)]
    pub shell_escape: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    /// Short, human readable: "Typesetting (pass 2)", "Downloading packages" …
    pub stage: String,
    pub detail: Option<String>,
    pub elapsed_ms: u64,
    /// Package downloads so far in this build; `None` until the first one.
    /// Grows monotonically, so the UI can show a calm overall indicator.
    pub downloads: Option<DownloadProgress>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompileResult {
    pub ok: bool,
    pub canceled: bool,
    /// Absolute path of the produced PDF (also set when errors occurred but a PDF exists).
    pub pdf_path: Option<String>,
    pub diagnostics: Vec<Diagnostic>,
    pub duration_ms: u64,
    /// Raw engine output for the "Raw log" view.
    pub log: String,
    pub engine_label: String,
    /// Engine, packages and versions — for the "Build details" view.
    pub details: BuildDetails,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineStatus {
    pub tectonic: Option<String>,
    pub latexmk: Option<String>,
    /// False until Tectonic has downloaded its package bundle once. The UI
    /// uses this to announce the one-time download on the first compile.
    pub tectonic_cache_ready: bool,
    /// e.g. "Tectonic 0.17.0"
    pub tectonic_version: Option<String>,
    /// e.g. "Latexmk, John Collins, 31 Jan. 2024. Version 4.83"
    pub latexmk_version: Option<String>,
    /// Where Tectonic caches downloaded packages.
    pub tectonic_cache_dir: Option<String>,
    /// Version of the built-in Typst compiler.
    pub typst_version: String,
}

/// The running engine: a normal process, or one in the sandbox.
enum EngineChild {
    Plain(Child),
    #[cfg(windows)]
    Sandboxed(super::sandbox::Child),
}

impl EngineChild {
    fn try_wait(&mut self) -> std::io::Result<Option<std::process::ExitStatus>> {
        match self {
            EngineChild::Plain(c) => c.try_wait(),
            #[cfg(windows)]
            EngineChild::Sandboxed(c) => c.try_wait(),
        }
    }

    fn kill(&mut self) {
        match self {
            EngineChild::Plain(c) => kill_tree(c),
            // Tectonic runs BibTeX and xdvipdfmx in-process: there is no tree.
            #[cfg(windows)]
            EngineChild::Sandboxed(c) => c.kill(),
        }
    }

    fn take_output(&mut self) -> (Box<dyn Read + Send>, Box<dyn Read + Send>) {
        match self {
            EngineChild::Plain(c) => (Box::new(c.stdout.take().unwrap()), Box::new(c.stderr.take().unwrap())),
            #[cfg(windows)]
            EngineChild::Sandboxed(c) => (Box::new(c.stdout.take().unwrap()), Box::new(c.stderr.take().unwrap())),
        }
    }
}

/// Shared handle so a running build can be cancelled from another thread.
/// It also makes builds take turns: [`compile`] stops the running build and
/// waits for it, so two engines never write into the same output folder.
#[derive(Default, Clone)]
pub struct CancelHandle {
    child: Arc<Mutex<Option<EngineChild>>>,
    pub(super) canceled: Arc<AtomicBool>,
    /// An in-process build (Typst) is running; it can't be killed, only abandoned.
    pub(super) in_process: Arc<AtomicBool>,
    /// A build holds its turn (from before the engine starts until it ends).
    active: Arc<AtomicBool>,
    /// Held by the build that runs; the next one waits for it.
    turn: Arc<Mutex<()>>,
    /// Number of builds requested so far: a waiting build that is no longer
    /// the newest gives up, so holding Ctrl+S doesn't queue a dozen builds.
    requested: Arc<AtomicU64>,
}

/// A build's turn (see [`CancelHandle::take_turn`]); ends when dropped.
struct Turn<'a> {
    handle: &'a CancelHandle,
    _lock: std::sync::MutexGuard<'a, ()>,
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.handle.active.store(false, Ordering::SeqCst);
    }
}

impl CancelHandle {
    /// Stops the running build. Returns false if nothing was running. A
    /// build that is still starting (engine not spawned yet) stops as soon as
    /// its engine starts.
    pub fn cancel(&self) -> bool {
        if let Some(child) = self.child.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            self.canceled.store(true, Ordering::SeqCst);
            child.kill();
            return true;
        }
        if self.in_process.load(Ordering::SeqCst) || self.active.load(Ordering::SeqCst) {
            self.canceled.store(true, Ordering::SeqCst);
            return true;
        }
        false
    }

    pub fn is_running(&self) -> bool {
        self.child.lock().unwrap_or_else(|e| e.into_inner()).is_some()
            || self.in_process.load(Ordering::SeqCst)
            || self.active.load(Ordering::SeqCst)
    }

    /// Stops the running build and waits until it has ended. `None` if a
    /// newer build was requested meanwhile (this one is superseded).
    fn take_turn(&self) -> Option<Turn<'_>> {
        let me = self.requested.fetch_add(1, Ordering::SeqCst) + 1;
        self.cancel();
        let lock = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        if self.requested.load(Ordering::SeqCst) != me {
            return None;
        }
        self.canceled.store(false, Ordering::SeqCst);
        self.active.store(true, Ordering::SeqCst);
        Some(Turn { handle: self, _lock: lock })
    }

    /// Makes `child` the running engine; kills it right away if the build
    /// was cancelled while the engine was starting.
    fn set_child(&self, child: EngineChild) -> (Box<dyn Read + Send>, Box<dyn Read + Send>) {
        let mut slot = self.child.lock().unwrap_or_else(|e| e.into_inner());
        let child = slot.insert(child);
        let output = child.take_output();
        if self.canceled.load(Ordering::SeqCst) {
            child.kill();
        }
        output
    }
}

pub fn detect_engines() -> EngineStatus {
    let tectonic = find_tectonic();
    let latexmk = find_in_path("latexmk");
    let cache = tectonic_cache_dir();
    EngineStatus {
        tectonic_version: tectonic.as_deref().and_then(|p| version_line(p, "--version")),
        latexmk_version: latexmk.as_deref().and_then(|p| version_line(p, "-v")),
        tectonic: tectonic.map(|p| p.display().to_string()),
        latexmk: latexmk.map(|p| p.display().to_string()),
        tectonic_cache_ready: cache.as_ref().is_some_and(|d| d.read_dir().map(|mut r| r.next().is_some()).unwrap_or(false)),
        tectonic_cache_dir: cache.map(|d| d.display().to_string()),
        typst_version: super::typst_engine::TYPST_VERSION.into(),
    }
}

/// First meaningful line of `<bin> <flag>`, e.g. "Tectonic 0.17.0".
fn version_line(bin: &Path, flag: &str) -> Option<String> {
    let mut c = Command::new(bin);
    c.arg(flag).stdin(Stdio::null()).stderr(Stdio::null());
    hide_window(&mut c);
    let out = c.output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().map(str::trim).find(|l| !l.is_empty())?;
    Some(line.trim_start_matches("Latexmk: ").to_string())
}

/// Where Tectonic keeps downloaded packages (mirrors its own lookup).
fn tectonic_cache_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("TECTONIC_CACHE_DIR") {
        return Some(PathBuf::from(d));
    }
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    if cfg!(windows) {
        env("LOCALAPPDATA").map(|d| d.join("TectonicProject").join("Tectonic"))
    } else if cfg!(target_os = "macos") {
        env("HOME").map(|d| d.join("Library/Caches/Tectonic"))
    } else {
        env("XDG_CACHE_HOME").or_else(|| env("HOME").map(|h| h.join(".cache"))).map(|d| d.join("Tectonic"))
    }
}

/// `KERNTEX_TECTONIC` (explicit override), then the bundled sidecar next to
/// the executable, then `PATH`.
pub fn find_tectonic() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("KERNTEX_TECTONIC").map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(p);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join(exe_name("tectonic"));
            if p.is_file() {
                return Some(p);
            }
        }
    }
    find_in_path("tectonic")
}

fn exe_name(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

pub fn find_in_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let exts: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT").unwrap_or(".EXE;.BAT;.CMD".into()).split(';').map(|s| s.to_lowercase()).collect()
    } else {
        vec![String::new()]
    };
    for dir in std::env::split_paths(&path) {
        for ext in &exts {
            let p = dir.join(format!("{name}{ext}"));
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

/// Builds `req`. A build already running on `cancel` is stopped first, and
/// this one waits until it has ended (one build at a time). If yet another
/// build is requested while this one waits, this one returns as cancelled
/// without running.
pub fn compile(req: &CompileRequest, cancel: &CancelHandle, mut on_progress: impl FnMut(Progress) + Send) -> Result<CompileResult> {
    let Some(_turn) = cancel.take_turn() else {
        return Ok(CompileResult {
            ok: false,
            canceled: true,
            pdf_path: None,
            diagnostics: vec![],
            duration_ms: 0,
            log: String::new(),
            engine_label: String::new(),
            details: BuildDetails::default(),
        });
    };
    let res = compile_once(req, cancel, &mut on_progress)?;
    if req.engine == Engine::Tectonic && lost_format_race(&res) {
        // The format is in the cache now (the other engine wrote it), so a
        // second run only loads it.
        return compile_once(req, cancel, &mut on_progress);
    }
    Ok(res)
}

/// On its first run with a new bundle Tectonic builds the LaTeX format and
/// renames it into its cache. When two engines do that at the same time,
/// Windows refuses the second rename while the first engine has the file
/// open ("cannot write format file …: failed to persist temporary file:
/// Access is denied"). Nothing is wrong with the document.
fn lost_format_race(res: &CompileResult) -> bool {
    !res.ok && !res.canceled && res.log.lines().any(|l| l.contains("cannot write format file"))
}

/// The engine gets the main file's name as an argument: `-shell-escape` or
/// `-pdflatex=<program>` as a "main file" (from a downloaded project's
/// settings) would be read as an option.
fn check_main_name(main_file: &str) -> Result<()> {
    if main_file.trim_start().starts_with('-') {
        return Err(AppError::new(ErrorSource::App, format!("“{main_file}” can't be the main file")).hint(
            "A main file's name must not start with “-”, because the TeX engine would read it as an option. Rename the file, then pick it in the file tree (right-click → “Set as main file”).",
        ));
    }
    Ok(())
}

fn compile_once(req: &CompileRequest, cancel: &CancelHandle, on_progress: &mut (impl FnMut(Progress) + Send)) -> Result<CompileResult> {
    let root = PathBuf::from(&req.root);
    if super::typst_engine::is_typst(&req.main_file) {
        // Typst documents always use the built-in Typst compiler.
        return super::typst_engine::compile(&root, &req.main_file, cancel, on_progress);
    }
    check_main_name(&req.main_file)?;
    let main_abs = project::resolve(&root, &req.main_file)?;
    if !main_abs.is_file() {
        return Err(AppError::new(ErrorSource::App, format!("Main file “{}” doesn't exist", req.main_file))
            .hint("Pick the root document in the file tree (right-click → “Set as main file”)."));
    }
    let out_dir = root.join(BUILD_DIR).join("out");
    std::fs::create_dir_all(&out_dir).map_err(|e| AppError::io("create the build folder", &out_dir, e))?;
    mirror_source_dirs(&root, &out_dir);

    let (mut cmd, label) = build_command(req, &root, &out_dir)?;
    let engine_path = cmd.get_program().to_string_lossy().into_owned();
    let start = Instant::now();
    on_progress(Progress { stage: "Starting engine".into(), detail: Some(label.clone()), elapsed_ms: 0, downloads: None });

    cmd.current_dir(&root)
        .env("max_print_line", "10000") // stop TeX wrapping log lines at 79 chars; >~30000 breaks BibTeX
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let (child, unsandboxed) = spawn_engine(&mut cmd, req.engine, &root, &out_dir).map_err(|e| {
        AppError::new(ErrorSource::Engine, format!("Couldn't start {label}")).detail(e.to_string()).hint(missing_engine_hint(req.engine))
    })?;

    let (stdout, stderr) = cancel.set_child(child);

    // Collect both streams; stderr lines also drive progress updates.
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let tx2 = tx.clone();
    let t_out = std::thread::spawn(move || read_lines(stdout, tx));
    let t_err = std::thread::spawn(move || read_lines(stderr, tx2));

    let mut log = String::new();
    let mut counts =
        ProgressCounts { cache: if req.engine == Engine::Tectonic { tectonic_cache_dir() } else { None }, ..Default::default() };
    let status = loop {
        while let Ok(line) = rx.try_recv() {
            if let Some(p) = progress_for(&line, req.engine, &mut counts, start) {
                on_progress(p);
            }
            if log.len() < 4_000_000 {
                log.push_str(&line);
                log.push('\n');
            }
        }
        // Bytes keep arriving between `downloading` notes (large files).
        if let Some(p) = counts.tick(start) {
            on_progress(p);
        }
        let done = {
            let mut slot = cancel.child.lock().unwrap_or_else(|e| e.into_inner());
            match slot.as_mut().map(|c| c.try_wait()) {
                Some(Ok(Some(status))) => {
                    *slot = None;
                    Some(Ok(status))
                }
                Some(Ok(None)) => None,
                Some(Err(e)) => {
                    *slot = None;
                    Some(Err(e))
                }
                None => Some(Err(std::io::Error::other("canceled"))),
            }
        };
        if let Some(s) = done {
            break s;
        }
        std::thread::sleep(Duration::from_millis(30));
    };
    let _ = t_out.join();
    let _ = t_err.join();
    while let Ok(line) = rx.try_recv() {
        log.push_str(&line);
        log.push('\n');
    }

    let duration_ms = start.elapsed().as_millis() as u64;
    let stem = main_abs.file_stem().unwrap().to_string_lossy().into_owned();
    let pdf = out_dir.join(format!("{stem}.pdf"));

    let status = match status {
        Ok(s) => s,
        Err(_) => {
            return Ok(CompileResult {
                ok: false,
                canceled: true,
                pdf_path: existing(&pdf),
                diagnostics: vec![],
                duration_ms,
                log,
                engine_label: label,
                details: BuildDetails::default(),
            })
        }
    };
    let killed = cancel.canceled.swap(false, Ordering::SeqCst);
    if killed {
        return Ok(CompileResult {
            ok: false,
            canceled: true,
            pdf_path: existing(&pdf),
            diagnostics: vec![],
            duration_ms,
            log,
            engine_label: label,
            details: BuildDetails::default(),
        });
    }

    // Both engines leave the TeX log in the output folder (Tectonic via --keep-logs).
    let log_file = out_dir.join(format!("{stem}.log"));
    // Lossy: one odd byte (an 8-bit file name, a broken character) mustn't hide the whole log.
    let tex_log = std::fs::read(&log_file).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let mut details = buildinfo::parse_log(&tex_log);
    if details.program.is_none() && req.engine == Engine::Tectonic {
        // Tectonic's log has no "This is …" banner; its engine is XeTeX-based.
        details.program = Some("XeTeX engine built into Tectonic".into());
    }
    details.passes = counts.pass;
    details.engine_path = Some(engine_path);
    details.out_dir = Some(out_dir.display().to_string());
    details.log_path = existing(&log_file);

    let mut diags = match req.engine {
        Engine::Tectonic => {
            let mut d = diagnostics::parse_tectonic(&log);
            diagnostics::merge_tex_log(&mut d, &tex_log, Some(&root));
            // Only the .blg files of this build: older ones stay in the output folder.
            let read_blg =
                |name: &str| std::fs::read(out_dir.join(format!("{name}.blg"))).ok().map(|b| String::from_utf8_lossy(&b).into_owned());
            let runs = diagnostics::bibtex_runs(&log);
            if !runs.is_empty() {
                let main = runs.contains(&stem).then(|| read_blg(&stem)).flatten();
                let others: Vec<(String, String)> =
                    runs.iter().filter(|n| **n != stem).filter_map(|n| Some((n.clone(), read_blg(n)?))).collect();
                diagnostics::apply_bibtex_logs(&mut d, main.as_deref(), &others);
            }
            d
        }
        Engine::Latexmk => {
            let mut d = diagnostics::parse_tex_log_in(&tex_log, Some(&root));
            for (ext, biber) in [("blg", false), ("blg", true)] {
                if let Ok(b) = std::fs::read_to_string(out_dir.join(format!("{stem}.{ext}"))) {
                    if b.contains("biber") == biber {
                        d.extend(diagnostics::parse_bib_log(&b, biber));
                    }
                }
            }
            d
        }
    };
    // Make file paths relative to the project if the engine reported absolute ones.
    for d in &mut diags {
        if let Some(f) = &d.file {
            let p = Path::new(f);
            if p.is_absolute() {
                d.file = project::to_rel(&root, p).or(d.file.take());
            }
        }
    }

    // Where in the project each problem comes from, why, and how to fix it.
    if !tex_log.is_empty() {
        let trace = diagnostics::trace_log(&tex_log, Some(&root));
        let engine = match (req.engine, req.flavor) {
            (Engine::Tectonic, _) | (Engine::Latexmk, TexFlavor::Xelatex) => causes::TexEngine::XeTex,
            (Engine::Latexmk, TexFlavor::Pdflatex) => causes::TexEngine::PdfTex,
            (Engine::Latexmk, TexFlavor::Lualatex) => causes::TexEngine::LuaTex,
        };
        let shell_escape = req.shell_escape && req.engine == Engine::Latexmk;
        let build = causes::Build { trace: &trace, engine, engine_label: &label, main_file: &req.main_file, shell_escape };
        causes::explain(&mut diags, &build, |f| project::read_text(&root, f).ok());
        causes::explain_old_minted(&mut diags, &build, &tex_log, |f| project::read_text(&root, f).ok());
    }

    // Tectonic names the bundle's package files (`fmtcount.sty:22: …`) like project files.
    // Files LaTeX writes (thesis.bbl …) are in the output folder: those are the document's own.
    diagnostics::mark_foreign_files(&mut diags, |f| root.join(f).is_file() || out_dir.join(f).is_file());
    diagnostics::mark_unconfirmed_reruns(&mut diags);
    diagnostics::mark_follow_ups(&mut diags);
    diagnostics::locate_missing_files(&mut diags, |f| project::read_text(&root, f).ok());
    diagnostics::drop_advice_already_followed(&mut diags, &tex_log);

    if let Some(reason) = unsandboxed {
        diags.push(Diagnostic {
            severity: Severity::Warning,
            source: "KernTeX".into(),
            file: None,
            line: None,
            column: None,
            end_line: None,
            end_column: None,
            message: format!("The TeX engine ran without its sandbox: {reason}"),
            hint: Some("Without the sandbox a document can read and write files outside the project. Usually the project is on a drive without file permissions (FAT, exFAT, some network drives): move it to an NTFS drive.".into()),
            fixes: vec![],
        });
    }

    let has_errors = diags.iter().any(|d| d.severity == Severity::Error);
    if !status.success() && !has_errors {
        // The engine failed but we couldn't pinpoint why: say so honestly.
        diags.insert(0, Diagnostic {
            severity: Severity::Error,
            source: label.clone(),
            file: None,
            line: None,
            column: None,
            end_line: None,
            end_column: None,
            // No exit code: the engine was killed by a signal, i.e. it crashed.
            message: match status.code() {
                Some(code) => format!("{label} stopped with exit code {code}"),
                None => format!("{label} crashed"),
            },
            hint: Some(match status.code() {
                Some(_) => "KernTeX couldn't find a specific error message. Open “Raw log” at the bottom of the Problems panel to see the engine's full output.".into(),
                None => diagnostics::crash_hint(&log),
            }),
            fixes: vec![],
        });
    }

    Ok(CompileResult {
        ok: status.success() && !has_errors,
        canceled: false,
        pdf_path: existing(&pdf),
        diagnostics: diags,
        duration_ms,
        log,
        engine_label: label,
        details,
    })
}

/// Starts the engine. Tectonic runs in the sandbox on Windows; if that can't
/// be set up it runs without, and the reason is returned for a warning.
#[cfg_attr(not(windows), allow(unused_variables))]
fn spawn_engine(cmd: &mut Command, engine: Engine, root: &Path, out_dir: &Path) -> std::io::Result<(EngineChild, Option<String>)> {
    #[cfg(windows)]
    if engine == Engine::Tectonic && !super::sandbox::disabled_by_user() {
        use super::sandbox;
        let tmp = sandbox::temp_dir(out_dir);
        let cache = tectonic_cache_dir();
        // The sandbox may not see the folder Tectonic would look up, so name it.
        if let Some(cache) = &cache {
            if std::env::var_os("TECTONIC_CACHE_DIR").is_none() {
                cmd.env("TECTONIC_CACHE_DIR", cache);
            }
        }
        cmd.env("TEMP", &tmp).env("TMP", &tmp);
        let program = PathBuf::from(cmd.get_program());
        let mut write = vec![out_dir, tmp.as_path()];
        write.extend(cache.as_deref());
        let policy = sandbox::Policy { read: vec![root], write, program: &program };
        match sandbox::spawn(cmd, &policy) {
            Ok(child) => return Ok((EngineChild::Sandboxed(child), None)),
            Err(reason) => {
                cmd.env_remove("TEMP").env_remove("TMP");
                return Ok((EngineChild::Plain(cmd.spawn()?), Some(reason)));
            }
        }
    }
    Ok((EngineChild::Plain(cmd.spawn()?), None))
}

/// `\include{chapters/one}` makes TeX write `chapters/one.aux` into the
/// output folder, and TeX can't create folders: without `out/chapters/` the
/// run stops with "I can't write on file `chapters/one.aux'". Older latexmk
/// (4.76, TeX Live 2021) doesn't create it either. So every project folder that holds a
/// `.tex` file gets its counterpart in the output folder. Best effort: a
/// folder that can't be created only matters if it is `\include`d.
fn mirror_source_dirs(root: &Path, out_dir: &Path) {
    fn walk(dir: &Path, rel: &Path, out_dir: &Path, depth: usize) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        let mut has_tex = false;
        for e in entries.flatten() {
            let name = e.file_name();
            let Ok(kind) = e.file_type() else { continue };
            if kind.is_dir() {
                let skip = project::SKIP_DIRS.iter().any(|s| name == *s) || name.to_string_lossy().starts_with('.');
                if !skip && depth < 8 {
                    walk(&e.path(), &rel.join(&name), out_dir, depth + 1);
                }
            } else if Path::new(&name).extension().is_some_and(|x| x.eq_ignore_ascii_case("tex")) {
                has_tex = true;
            }
        }
        if has_tex && !rel.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(out_dir.join(rel));
        }
    }
    walk(root, Path::new(""), out_dir, 0);
}

fn existing(p: &Path) -> Option<String> {
    p.is_file().then(|| p.display().to_string())
}

/// Sends each line of `stream`, decoded leniently: TeX prints raw bytes of
/// broken input, and a reader that stops early closes the pipe and kills the
/// engine (SIGPIPE) before it writes its log. Reads to the end in any case.
fn read_lines(stream: impl Read, tx: std::sync::mpsc::Sender<String>) {
    let mut reader = BufReader::new(stream);
    let mut buf = Vec::new();
    let mut listening = true;
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf) {
            Ok(0) => break,
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
        if listening {
            let line = String::from_utf8_lossy(&buf);
            let line = line.strip_suffix('\n').unwrap_or(&line);
            let line = line.strip_suffix('\r').unwrap_or(line);
            listening = tx.send(line.to_string()).is_ok();
        }
    }
}

fn build_command(req: &CompileRequest, _root: &Path, out_dir: &Path) -> Result<(Command, String)> {
    match req.engine {
        Engine::Tectonic => {
            let bin = find_tectonic()
                .ok_or_else(|| AppError::new(ErrorSource::Engine, "Tectonic wasn't found").hint(missing_engine_hint(Engine::Tectonic)))?;
            let mut c = Command::new(bin);
            c.args(["-X", "compile", "--synctex", "--keep-logs", "--keep-intermediates", "--outdir"]).arg(out_dir).arg(&req.main_file);
            hide_window(&mut c);
            Ok((c, "Tectonic".into()))
        }
        Engine::Latexmk => {
            let bin = find_in_path("latexmk")
                .ok_or_else(|| AppError::new(ErrorSource::Engine, "latexmk wasn't found").hint(missing_engine_hint(Engine::Latexmk)))?;
            let mut c = Command::new(bin);
            c.args(latexmk_args(req, out_dir));
            hide_window(&mut c);
            Ok((c, format!("latexmk ({})", flavor_name(req.flavor))))
        }
    }
}

fn flavor_name(flavor: TexFlavor) -> &'static str {
    match flavor {
        TexFlavor::Pdflatex => "pdfLaTeX",
        TexFlavor::Xelatex => "XeLaTeX",
        TexFlavor::Lualatex => "LuaLaTeX",
    }
}

/// latexmk's arguments; `-shell-escape` only when the user allowed it for the project.
fn latexmk_args(req: &CompileRequest, out_dir: &Path) -> Vec<std::ffi::OsString> {
    let flag = match req.flavor {
        TexFlavor::Pdflatex => "-pdf",
        TexFlavor::Xelatex => "-xelatex",
        TexFlavor::Lualatex => "-lualatex",
    };
    let mut args: Vec<std::ffi::OsString> =
        [flag, "-interaction=nonstopmode", "-file-line-error", "-synctex=1", "-f"].iter().map(Into::into).collect();
    if req.shell_escape {
        args.push("-shell-escape".into());
    }
    args.push(format!("-outdir={}", out_dir.display()).into());
    args.push((&req.main_file).into());
    args
}

/// No console window on Windows; on Unix the engine gets its own process
/// group so cancelling also stops the TeX runs latexmk spawns.
#[cfg(windows)]
pub(crate) fn hide_window(c: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    c.creation_flags(CREATE_NO_WINDOW);
}
#[cfg(unix)]
pub(crate) fn hide_window(c: &mut Command) {
    use std::os::unix::process::CommandExt;
    c.process_group(0);
}

/// Kills the engine and everything it started (latexmk → pdflatex, biber …).
pub(crate) fn kill_tree(child: &mut Child) {
    #[cfg(unix)]
    {
        // Negative PID = the whole process group created in `hide_window`.
        let _ =
            Command::new("kill").args(["-KILL", "--", &format!("-{}", child.id())]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
    #[cfg(windows)]
    {
        let mut c = Command::new("taskkill");
        c.args(["/T", "/F", "/PID", &child.id().to_string()]).stdout(Stdio::null()).stderr(Stdio::null());
        hide_window(&mut c);
        let _ = c.status();
    }
    let _ = child.kill();
}

fn missing_engine_hint(engine: Engine) -> &'static str {
    match engine {
        Engine::Tectonic => "Tectonic ships with the KernTeX installer. If you built KernTeX yourself, run `npm run setup:tectonic` or install Tectonic (https://tectonic-typesetting.github.io). Alternatively switch to latexmk in Settings.",
        Engine::Latexmk => "latexmk comes with TeX Live and MiKTeX. Install one of them and make sure it's on your PATH (restart KernTeX afterwards) — or switch to the built-in Tectonic engine in Settings.",
    }
}

/// What `progress_for` has seen so far in one build.
#[derive(Default)]
struct ProgressCounts {
    /// TeX passes started.
    pass: u32,
    /// Files Tectonic downloaded (packages, fonts, formats) and their size.
    downloads: DownloadTracker,
    /// Tectonic's package cache: its growth is what was downloaded.
    cache: Option<PathBuf>,
    /// The last step reported, repeated when only the byte count changes.
    last: Option<(String, Option<String>)>,
    /// What the UI last got, so unchanged samples aren't sent again.
    sent: Option<DownloadProgress>,
}

impl ProgressCounts {
    /// Measures the package cache (the first call sets the baseline).
    fn measure(&mut self) {
        if let Some(dir) = &self.cache {
            self.downloads.observe_size(dir_size(dir));
        }
    }

    fn progress(&mut self, stage: String, detail: Option<String>, start: Instant) -> Progress {
        self.last = Some((stage.clone(), detail.clone()));
        self.sent = self.downloads.summary();
        Progress { stage, detail, elapsed_ms: start.elapsed().as_millis() as u64, downloads: self.sent }
    }

    /// While downloading: re-sends the current step when more bytes arrived.
    fn tick(&mut self, start: Instant) -> Option<Progress> {
        if !self.downloads.is_active() || self.cache.is_none() || !self.downloads.sample_due(Instant::now()) {
            return None;
        }
        self.measure();
        if self.downloads.summary() == self.sent {
            return None;
        }
        let (stage, detail) = self.last.clone()?;
        Some(self.progress(stage, detail, start))
    }
}

/// Maps engine chatter to user-facing progress steps.
fn progress_for(line: &str, engine: Engine, counts: &mut ProgressCounts, start: Instant) -> Option<Progress> {
    let (stage, detail) = step_for(line, engine, counts)?;
    Some(counts.progress(stage, detail, start))
}

fn step_for(line: &str, engine: Engine, counts: &mut ProgressCounts) -> Option<(String, Option<String>)> {
    match engine {
        Engine::Tectonic => {
            let note = line.strip_prefix("note: ")?;
            if let Some(url) = note.strip_prefix("connecting to ") {
                // First compile: Tectonic contacts its package server before anything else.
                counts.measure();
                let host = url.split("://").nth(1).and_then(|r| r.split('/').next()).unwrap_or(url);
                return Some(("Connecting to the package server".into(), Some(host.to_string())));
            }
            if note.starts_with("downloading index") {
                counts.measure();
                return Some(("Downloading the package index".into(), None));
            }
            if let Some(name) = note.strip_prefix("downloading ") {
                // No sizes or totals are reported, so count files (and measure
                // the cache) instead of faking a percentage.
                if counts.downloads.sample_due(Instant::now()) {
                    counts.measure();
                }
                counts.downloads.file_started();
                let n = counts.downloads.summary().map_or(0, |d| d.files);
                return Some((format!("Downloading packages ({n})"), Some(name.trim().to_string())));
            }
            let step: (String, Option<String>) = if note.starts_with("generating format") {
                ("Preparing the LaTeX format".into(), Some("only on the first compile".into()))
            } else if note.starts_with("Running TeX") || note.starts_with("Rerunning TeX") {
                counts.pass += 1;
                (format!("Typesetting (pass {})", counts.pass), note.strip_prefix("Rerunning TeX because ").map(|s| format!("because {s}")))
            } else if note.contains("bibtex") || note.contains("biber") {
                ("Processing bibliography".into(), None)
            } else if note.contains("xdvipdfmx") {
                ("Writing PDF".into(), None)
            } else {
                return None;
            };
            if counts.downloads.is_active() {
                // The last file is complete: one final, exact measurement.
                counts.measure();
                counts.downloads.paused();
            }
            Some(step)
        }
        Engine::Latexmk => {
            if let Some(rest) = line.strip_prefix("Run number ") {
                let rule = rest.split('\'').nth(1).unwrap_or("latex");
                if rule.contains("bib") || rule.contains("biber") {
                    return Some(("Processing bibliography".into(), Some(rule.to_string())));
                }
                counts.pass += 1;
                Some((format!("Typesetting (pass {})", counts.pass), Some(rule.to_string())))
            } else if line.starts_with("Latexmk: All targets") && line.contains("up-to-date") {
                Some(("Already up to date".into(), None))
            } else {
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tectonic tests share one package cache. On a fresh cache each run
    /// builds the format file and moves it into place; two at once collide
    /// on Windows ("cannot write format file … Access is denied").
    fn tectonic_lock() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: Mutex<()> = Mutex::new(());
        LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn a_main_file_is_never_an_option() {
        for name in ["-shell-escape", "-pdflatex=calc.exe", " -x.tex"] {
            assert!(check_main_name(name).is_err(), "{name}");
        }
        for name in ["main.tex", "kapitel/-entwurf.tex", "a-b.tex"] {
            assert!(check_main_name(name).is_ok(), "{name}");
        }
    }

    #[test]
    fn progress_mapping() {
        let s = Instant::now();
        let mut c = ProgressCounts::default();
        let mut step = |line: &str, engine| progress_for(line, engine, &mut c, s).map(|p| (p.stage, p.detail));
        assert_eq!(step("note: Running TeX ...", Engine::Tectonic).unwrap().0, "Typesetting (pass 1)");
        assert_eq!(step("Run number 1 of rule 'pdflatex'", Engine::Latexmk).unwrap().0, "Typesetting (pass 2)");
        assert!(step("random", Engine::Latexmk).is_none());
    }

    /// Start of a first Tectonic 0.15 run with an empty cache (the first two
    /// lines are verbatim output; the rest follows Tectonic's `note:` format).
    #[test]
    fn first_run_download_progress() {
        let out = "note: \"version 2\" Tectonic command-line interface activated\n\
                   note: connecting to https://relay.fullyjustified.net/default_bundle_v33.tar\n\
                   note: resolved to https://data1.fullyjustified.net/tlextras-2022.0r0.tar\n\
                   note: downloading index https://data1.fullyjustified.net/tlextras-2022.0r0.tar.index.gz\n\
                   note: downloaded index\n\
                   note: downloading SHA256SUM\n\
                   note: downloading xelatex.fmt\n\
                   note: generating format \"latex\"\n\
                   note: Running TeX ...\n\
                   note: downloading article.cls\n\
                   note: downloading amsmath.sty\n";
        let s = Instant::now();
        let mut c = ProgressCounts::default();
        let steps: Vec<(String, Option<String>)> =
            out.lines().filter_map(|l| progress_for(l, Engine::Tectonic, &mut c, s)).map(|p| (p.stage, p.detail)).collect();
        let st = |i: usize| (steps[i].0.as_str(), steps[i].1.as_deref());
        assert_eq!(steps.len(), 8, "{steps:?}");
        assert_eq!(st(0), ("Connecting to the package server", Some("relay.fullyjustified.net")));
        assert_eq!(st(1), ("Downloading the package index", None));
        assert_eq!(st(2), ("Downloading packages (1)", Some("SHA256SUM")));
        assert_eq!(st(3), ("Downloading packages (2)", Some("xelatex.fmt")));
        assert_eq!(st(4).0, "Preparing the LaTeX format");
        assert_eq!(st(5).0, "Typesetting (pass 1)");
        assert_eq!(st(7), ("Downloading packages (4)", Some("amsmath.sty")));
    }

    /// Real first compile on Windows: every downloaded file counts up.
    #[test]
    fn first_run_download_count_real_log() {
        let out = include_str!("testdata/tectonic-first-run-windows.txt");
        let s = Instant::now();
        let mut c = ProgressCounts::default();
        let last = out.lines().filter_map(|l| progress_for(l, Engine::Tectonic, &mut c, s)).last().unwrap();
        assert_eq!(last.stage, format!("Downloading packages ({})", out.matches("note: downloading ").count()));
        assert_eq!(last.detail.as_deref(), Some("translations-basic-dictionary-german.trsl"));
    }

    /// The overall download count rides along with every later step, so the
    /// indicator neither resets nor disappears while TeX keeps typesetting.
    #[test]
    fn download_summary_is_monotonic_real_log() {
        let out = include_str!("testdata/tectonic-first-run-windows.txt");
        let s = Instant::now();
        let mut c = ProgressCounts::default();
        let events: Vec<Progress> = out.lines().filter_map(|l| progress_for(l, Engine::Tectonic, &mut c, s)).collect();
        let total = out.matches("note: downloading ").count() as u32;
        let mut last = 0;
        for e in &events {
            let files = e.downloads.map_or(0, |d| d.files);
            assert!(files >= last, "count went back: {e:?}");
            last = files;
            if let Some(n) = e.stage.strip_prefix("Downloading packages (") {
                assert_eq!(n.trim_end_matches(')').parse::<u32>().unwrap(), files);
            }
        }
        assert_eq!(last, total);
        assert!(events[0].downloads.is_none(), "no indicator before the first download");
        // Without a cache directory nothing is measured, so no byte count is invented.
        assert!(events.iter().all(|e| e.downloads.is_none_or(|d| d.bytes.is_none())));
    }

    /// Bytes are what the package cache grew by since the download started.
    #[test]
    fn download_bytes_from_cache_growth() {
        let cache = std::env::temp_dir().join(format!("kerntex-dl-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache);
        std::fs::create_dir_all(cache.join("files")).unwrap();
        std::fs::write(cache.join("files/old"), vec![0u8; 1000]).unwrap();
        let s = Instant::now();
        let mut c = ProgressCounts { cache: Some(cache.clone()), ..Default::default() };
        let mut step = |l: &str| progress_for(l, Engine::Tectonic, &mut c, s);
        assert!(step("note: connecting to https://relay.fullyjustified.net/x.tar").unwrap().downloads.is_none());
        std::fs::write(cache.join("files/a"), vec![0u8; 3000]).unwrap();
        let p = step("note: downloading article.cls").unwrap();
        assert_eq!(p.downloads, Some(DownloadProgress { files: 1, bytes: Some(3000) }));
        std::fs::write(cache.join("files/b"), vec![0u8; 500]).unwrap();
        // Typesetting starts: one last measurement, the count stays visible.
        let p = step("note: Running TeX ...").unwrap();
        assert_eq!(p.stage, "Typesetting (pass 1)");
        assert_eq!(p.downloads, Some(DownloadProgress { files: 1, bytes: Some(3500) }));
        assert!(c.tick(s).is_none(), "no sampling once downloads paused");
        std::fs::remove_dir_all(&cache).unwrap();
    }

    /// Between notes, a growing cache re-sends the current step with new bytes.
    #[test]
    fn download_tick_reports_new_bytes() {
        let cache = std::env::temp_dir().join(format!("kerntex-dl-tick-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache);
        std::fs::create_dir_all(&cache).unwrap();
        let s = Instant::now();
        let mut c = ProgressCounts { cache: Some(cache.clone()), ..Default::default() };
        progress_for("note: downloading xelatex.fmt", Engine::Tectonic, &mut c, s).unwrap();
        assert!(c.tick(s).is_none(), "throttled");
        std::thread::sleep(super::super::downloads::SAMPLE_EVERY);
        assert!(c.tick(s).is_none(), "nothing new arrived");
        std::fs::write(cache.join("part"), vec![0u8; 2048]).unwrap();
        std::thread::sleep(super::super::downloads::SAMPLE_EVERY);
        let p = c.tick(s).unwrap();
        assert_eq!((p.stage.as_str(), p.detail.as_deref()), ("Downloading packages (1)", Some("xelatex.fmt")));
        assert_eq!(p.downloads, Some(DownloadProgress { files: 1, bytes: Some(2048) }));
        std::fs::remove_dir_all(&cache).unwrap();
    }

    /// End-to-end test; runs only where latexmk is installed.
    #[test]
    fn latexmk_end_to_end() {
        if find_in_path("latexmk").is_none() {
            return;
        }
        let root = std::env::temp_dir().join(format!("kerntex-e2e-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        project::write_text(
            &root,
            "main.tex",
            "\\documentclass{article}\n\\begin{document}\nHello \\foo world, see \\ref{nope}.\n\\end{document}\n",
        )
        .unwrap();
        let req = CompileRequest {
            root: root.display().to_string(),
            main_file: "main.tex".into(),
            engine: Engine::Latexmk,
            flavor: TexFlavor::Pdflatex,
            shell_escape: false,
        };
        let mut stages = vec![];
        let res = compile(&req, &CancelHandle::default(), |p| stages.push(p.stage)).unwrap();
        assert!(!res.ok);
        assert!(res.pdf_path.is_some(), "PDF should still be produced with -f");
        let err = res.diagnostics.iter().find(|d| d.severity == Severity::Error).expect("an error");
        assert_eq!(err.file.as_deref(), Some("main.tex"));
        assert_eq!(err.line, Some(3));
        assert!(err.hint.is_some());
        assert!(res.diagnostics.iter().any(|d| d.message.contains("Reference `nope'")));
        assert!(stages.iter().any(|s| s.starts_with("Typesetting")));
        std::fs::remove_dir_all(root).ok();
    }

    fn latexmk_req(root: &Path) -> CompileRequest {
        CompileRequest {
            root: root.display().to_string(),
            main_file: "main.tex".into(),
            engine: Engine::Latexmk,
            flavor: TexFlavor::Pdflatex,
            shell_escape: false,
        }
    }

    /// Spaces, umlauts and emoji in the project path and in included file
    /// names; SyncTeX still maps both ways.
    #[test]
    fn latexmk_with_unusual_paths() {
        if find_in_path("latexmk").is_none() {
            return;
        }
        let root = std::env::temp_dir().join(format!("kerntex qa Ärger 📄 {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        project::write_text(
            &root,
            "main.tex",
            "\\documentclass{article}\n\\begin{document}\nStart.\n\\input{kapitel/einführung}\n\\end{document}\n",
        )
        .unwrap();
        project::write_text(&root, "kapitel/einführung.tex", "Erster Satz.\n\nZweiter Satz \\foo.\n").unwrap();
        let res = compile(&latexmk_req(&root), &CancelHandle::default(), |_| {}).unwrap();
        assert!(res.pdf_path.is_some(), "{}", res.log);
        let err = res.diagnostics.iter().find(|d| d.severity == Severity::Error).expect("the \\foo error");
        assert_eq!((err.file.as_deref(), err.line), (Some("kapitel/einführung.tex"), Some(3)));
        let cache = super::super::synctex::Cache::default();
        let spot = cache.forward(&root, "main.tex", "kapitel/einführung.tex", 1).unwrap().expect("forward search");
        let b = &spot.boxes[0];
        // The middle of the line: its start ("Start.") comes from main.tex.
        let back = cache.backward(&root, "main.tex", spot.page, b.x + b.width / 2.0, b.y + b.height / 2.0).unwrap().expect("backward");
        assert_eq!(back.file, "kapitel/einführung.tex");
        std::fs::remove_dir_all(root).ok();
    }

    /// `a.tex` inputs `b.tex` inputs `a.tex`: TeX gives up; the build must end
    /// with an error, not hang.
    #[test]
    fn latexmk_circular_input_ends_with_an_error() {
        if find_in_path("latexmk").is_none() {
            return;
        }
        let root = std::env::temp_dir().join(format!("kerntex-circular-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        project::write_text(&root, "main.tex", "\\documentclass{article}\n\\begin{document}\n\\input{a}\n\\end{document}\n").unwrap();
        project::write_text(&root, "a.tex", "A \\input{b}\n").unwrap();
        project::write_text(&root, "b.tex", "B \\input{a}\n").unwrap();
        let start = Instant::now();
        let res = compile(&latexmk_req(&root), &CancelHandle::default(), |_| {}).unwrap();
        assert!(start.elapsed() < Duration::from_secs(60));
        assert!(!res.ok);
        assert!(res.diagnostics.iter().any(|d| d.severity == Severity::Error), "{:?}", res.diagnostics);
        std::fs::remove_dir_all(root).ok();
    }

    /// The welcome project and every template must compile cleanly.
    #[test]
    fn latexmk_compiles_welcome_and_templates() {
        use crate::core::templates::{self, Template};
        if find_in_path("latexmk").is_none() {
            eprintln!("latexmk not installed; skipping");
            return;
        }
        let base = std::env::temp_dir().join(format!("kerntex-e2e-tpl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let mut roots = vec![templates::ensure_welcome(&base, false).unwrap()];
        for (i, t) in [Template::Blank, Template::Article, Template::Report, Template::Beamer, Template::Letter].into_iter().enumerate() {
            roots.push(templates::new_project(&base, &format!("t{i}"), t).unwrap());
        }
        for root in roots {
            let req = CompileRequest {
                root: root.display().to_string(),
                main_file: "main.tex".into(),
                engine: Engine::Latexmk,
                flavor: TexFlavor::Pdflatex,
                shell_escape: false,
            };
            let res = compile(&req, &CancelHandle::default(), |_| {}).unwrap();
            let errors: Vec<_> = res.diagnostics.iter().filter(|d| d.severity == Severity::Error).collect();
            assert!(res.ok && res.pdf_path.is_some(), "{}: {errors:?}\n{}", root.display(), &res.log[res.log.len().saturating_sub(3000)..]);
            let undefined: Vec<_> = res.diagnostics.iter().filter(|d| d.message.contains("undefined")).collect();
            assert!(undefined.is_empty(), "{}: unresolved refs {undefined:?}", root.display());
            // A new user must not be greeted by warnings in a document we ship.
            let warnings: Vec<_> = res.diagnostics.iter().filter(|d| d.severity == Severity::Warning).collect();
            assert!(warnings.is_empty(), "{}: {warnings:?}", root.display());
            assert!(res.details.document_class.is_some(), "{:?}", res.details);
            let uses_packages = std::fs::read_to_string(root.join("main.tex")).unwrap().contains("\\usepackage");
            assert_eq!(!res.details.packages.is_empty(), uses_packages, "{:?}", res.details);
            assert!(res.details.passes >= 1 && res.details.log_path.is_some());
        }
        std::fs::remove_dir_all(base).ok();
    }

    #[test]
    fn cancel_stops_build() {
        if find_in_path("latexmk").is_none() {
            return;
        }
        let root = std::env::temp_dir().join(format!("kerntex-cancel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        // An endless loop keeps TeX busy until it is killed.
        project::write_text(&root, "main.tex", "\\documentclass{article}\\begin{document}\\def\\x{\\x}\\x\\end{document}").unwrap();
        let req = CompileRequest {
            root: root.display().to_string(),
            main_file: "main.tex".into(),
            engine: Engine::Latexmk,
            flavor: TexFlavor::Pdflatex,
            shell_escape: false,
        };
        let handle = CancelHandle::default();
        let h2 = handle.clone();
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1500));
            assert!(h2.cancel());
        });
        let res = compile(&req, &handle, |_| {}).unwrap();
        t.join().unwrap();
        assert!(res.canceled && !res.ok);
        assert!(!handle.is_running());
        std::fs::remove_dir_all(root).ok();
    }

    /// pdfTeX prints the raw bytes of a broken UTF-8 sequence to the terminal
    /// (e.g. `Ä` inside `lstlisting`). Reading used to stop at that line, the
    /// pipe closed and the engine died of SIGPIPE before writing its log, so
    /// the user saw only "stopped with exit code 32".
    #[test]
    fn output_that_isnt_utf8_is_still_read_to_the_end() {
        let mut bytes = b"first\n! LaTeX Error: Invalid UTF-8 byte \x84.\n".to_vec();
        bytes.extend(std::iter::repeat_n(b"filler line\n".as_slice(), 20_000).flatten());
        bytes.extend(b"last line\n");
        let (tx, rx) = std::sync::mpsc::channel();
        let mut reader = std::io::Cursor::new(bytes);
        read_lines(&mut reader, tx);
        let lines: Vec<String> = rx.iter().collect();
        assert_eq!(lines.len(), 20_003);
        assert_eq!(lines[1], "! LaTeX Error: Invalid UTF-8 byte \u{fffd}.");
        assert_eq!(lines.last().unwrap(), "last line");
        assert_eq!(reader.position() as usize, reader.get_ref().len(), "everything was read");
    }

    #[test]
    fn latexmk_reports_invalid_utf8_in_listings() {
        if find_in_path("latexmk").is_none() {
            return;
        }
        let root = std::env::temp_dir().join(format!("kerntex-lst-utf8-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let doc = "\\documentclass{article}\n\\usepackage{listings}\n\\begin{document}\n\\begin{lstlisting}\nÄrger = 1\n\\end{lstlisting}\n\\end{document}\n";
        project::write_text(&root, "main.tex", doc).unwrap();
        let res = compile(&latexmk_req(&root), &CancelHandle::default(), |_| {}).unwrap();
        let err = res.diagnostics.iter().find(|d| d.severity == Severity::Error).expect("an error");
        assert_eq!((err.file.as_deref(), err.line), (Some("main.tex"), Some(5)), "{:?}", res.diagnostics);
        std::fs::remove_dir_all(root).ok();
    }

    /// Shell escape allowed, but minted (before v3) still fails because it
    /// looks for Pygments' output outside the build folder: the one-click fix
    /// must make the document compile.
    #[test]
    fn latexmk_minted_with_shell_escape_compiles_after_the_fix() {
        if find_in_path("latexmk").is_none() || find_in_path("pygmentize").is_none() {
            return;
        }
        let root = std::env::temp_dir().join(format!("kerntex-minted-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let doc = "\\documentclass{article}\n\\usepackage[cache=false]{minted}\n\\begin{document}\n\\begin{minted}{python}\nprint(1)\n\\end{minted}\n\\end{document}\n";
        project::write_text(&root, "main.tex", doc).unwrap();
        let req = CompileRequest { shell_escape: true, ..latexmk_req(&root) };
        let res = compile(&req, &CancelHandle::default(), |_| {}).unwrap();
        if !res.ok {
            // minted 2.x: explained, with a fix that works.
            let err = res.diagnostics.iter().find(|d| !d.fixes.is_empty()).unwrap_or_else(|| panic!("{:?}", res.diagnostics));
            let Some(Fix::Edit { edits, .. }) = err.fixes.first() else { panic!("{err:?}") };
            assert_eq!(edits[0].new, "\\usepackage[outputdir=.kerntex/out, cache=false]{minted}");
            project::write_text(&root, "main.tex", &doc.replace("\\usepackage[cache=false]{minted}", &edits[0].new)).unwrap();
            let res = compile(&req, &CancelHandle::default(), |_| {}).unwrap();
            assert!(res.ok, "{:?}", res.diagnostics);
        }
        std::fs::remove_dir_all(root).ok();
    }

    /// The quick fixes for a command whose package is missing must make the
    /// document compile, not add a package that breaks it.
    #[test]
    fn latexmk_missing_package_fixes_lead_to_a_good_build() {
        if find_in_path("latexmk").is_none() {
            return;
        }
        let root = std::env::temp_dir().join(format!("kerntex-fixes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        // \setmainfont under pdfLaTeX: switching to XeLaTeX first, then adding fontspec.
        project::write_text(
            &root,
            "main.tex",
            "\\documentclass{article}\n\\setmainfont{Latin Modern Roman}\n\\begin{document}\nx\n\\end{document}\n",
        )
        .unwrap();
        let res = compile(&latexmk_req(&root), &CancelHandle::default(), |_| {}).unwrap();
        let fixes: Vec<_> = res.diagnostics.iter().flat_map(|d| d.fixes.clone()).collect();
        assert!(!fixes.iter().any(|f| matches!(f, Fix::AddPackage { package, .. } if package == "fontspec")), "{fixes:?}");
        // The offered switch is to XeTeX (Tectonic); XeTeX through latexmk stands in for it here.
        assert!(matches!(fixes.first(), Some(Fix::UseEngine { engine, .. }) if engine == "tectonic"), "{fixes:?}");
        // The second step needs XeLaTeX (CI installs no texlive-xetex).
        if find_in_path("xelatex").is_some() {
            let xe = CompileRequest { flavor: TexFlavor::Xelatex, ..latexmk_req(&root) };
            let res = compile(&xe, &CancelHandle::default(), |_| {}).unwrap();
            assert!(res
                .diagnostics
                .iter()
                .flat_map(|d| &d.fixes)
                .any(|f| matches!(f, Fix::AddPackage { package, .. } if package == "fontspec")));
            project::write_text(
                &root,
                "main.tex",
                "\\documentclass{article}\n\\usepackage{fontspec}\n\\setmainfont{Latin Modern Roman}\n\\begin{document}\nx\n\\end{document}\n",
            )
            .unwrap();
            // The \\setmainfont error is gone and fontspec loads. (Whether the font itself
            // is installed depends on the machine: TeX Live 2021 on CI may lack it.)
            let res = compile(&xe, &CancelHandle::default(), |_| {}).unwrap();
            let errors: Vec<_> = res.diagnostics.iter().filter(|d| d.severity == Severity::Error).collect();
            assert!(
                !errors
                    .iter()
                    .any(|d| d.message.contains("setmainfont") && d.message.contains("Undefined")
                        || d.message.contains("requires either XeTeX")),
                "{errors:?}"
            );
            assert!(res.ok || errors.iter().all(|d| d.message.contains("font")), "{errors:?}");
        }

        // \citep with biblatex: adding natbib would clash with it.
        project::write_text(&root, "refs.bib", "@book{knuth, author={Knuth}, title={TeX}, year={1984}}\n").unwrap();
        project::write_text(&root, "main.tex", "\\documentclass{article}\n\\usepackage{biblatex}\n\\addbibresource{refs.bib}\n\\begin{document}\n\\citep{knuth}\n\\end{document}\n").unwrap();
        let res = compile(&latexmk_req(&root), &CancelHandle::default(), |_| {}).unwrap();
        let err = res.diagnostics.iter().find(|d| d.message.contains("\\citep")).unwrap_or_else(|| panic!("{:?}", res.diagnostics));
        assert!(err.fixes.is_empty(), "{:?}", err.fixes);
        assert!(err.hint.as_deref().unwrap_or_default().contains("[natbib]{biblatex}"), "{:?}", err.hint);
        std::fs::remove_dir_all(root).ok();
    }

    /// A long-running stand-in for an engine, with its output piped like one.
    fn busy_child() -> EngineChild {
        #[cfg(unix)]
        let mut cmd = Command::new("sleep");
        #[cfg(unix)]
        cmd.arg("30");
        #[cfg(windows)]
        let mut cmd = Command::new("ping");
        #[cfg(windows)]
        cmd.args(["-n", "30", "127.0.0.1"]);
        hide_window(&mut cmd);
        EngineChild::Plain(cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap())
    }

    fn exits_soon(handle: &CancelHandle) -> bool {
        let until = Instant::now() + Duration::from_secs(5);
        while Instant::now() < until {
            let mut slot = handle.child.lock().unwrap();
            if matches!(slot.as_mut().map(|c| c.try_wait()), Some(Ok(Some(_)))) {
                return true;
            }
            drop(slot);
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }

    /// "Stop" pressed while the engine is still starting (output folders,
    /// spawning): the build used to keep running because nothing was there
    /// to kill yet.
    #[test]
    fn cancel_while_starting_stops_the_engine() {
        let handle = CancelHandle::default();
        let turn = handle.take_turn().unwrap();
        assert!(handle.is_running());
        assert!(handle.cancel(), "a starting build must accept a cancel");
        let _output = handle.set_child(busy_child());
        assert!(exits_soon(&handle), "the engine must be killed as soon as it starts");
        drop(turn);
        assert!(!handle.active.load(Ordering::SeqCst));
    }

    /// Holding Ctrl+S (or an AI assistant and the user compiling at once)
    /// starts builds back to back: they must take turns, and only the newest
    /// waiting one runs.
    #[test]
    fn builds_take_turns_and_only_the_newest_waiting_one_runs() {
        let handle = CancelHandle::default();
        let first = handle.take_turn().unwrap();
        let _output = handle.set_child(busy_child());
        let h = handle.clone();
        let second = std::thread::spawn(move || h.take_turn().is_some());
        std::thread::sleep(Duration::from_millis(100));
        // The second request killed the running engine but waits for its turn.
        assert!(exits_soon(&handle));
        assert!(!second.is_finished(), "the second build must wait for the first to end");
        let h = handle.clone();
        let third = std::thread::spawn(move || h.take_turn().is_some());
        std::thread::sleep(Duration::from_millis(100));
        *handle.child.lock().unwrap() = None;
        drop(first);
        assert!(!second.join().unwrap(), "a superseded build must not run");
        assert!(third.join().unwrap(), "the newest build runs");
    }

    /// A document can't read or write the user's files outside the project.
    #[cfg(windows)]
    #[test]
    fn tectonic_sandbox_blocks_files_outside_the_project() {
        if find_tectonic().is_none() || crate::core::sandbox::disabled_by_user() {
            eprintln!("Tectonic not found or sandbox off; skipping");
            return;
        }
        let _serial = tectonic_lock();
        let base = std::env::temp_dir().join(format!("kerntex-sandbox-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (root, outside) = (base.join("project"), base.join("outside"));
        std::fs::create_dir_all(&outside).unwrap();
        // The long form: a short name like RUNNER~1 (CI's TEMP) has a `~`,
        // which ends a file name in TeX.
        let long = std::fs::canonicalize(&outside).unwrap();
        let long = long.to_string_lossy();
        let abs = long.strip_prefix(r"\\?\").unwrap_or(&long).replace('\\', "/");
        std::fs::write(outside.join("secret.txt"), "TOPSECRET42\n").unwrap();
        std::fs::write(outside.join("inc.tex"), "\\typeout{INCLUDEDOUTSIDE}\n").unwrap();
        let doc = format!(
            "\\documentclass{{article}}\n\\newwrite\\w\n\\newread\\r\n\\begin{{document}}\n\
             \\immediate\\openout\\w={abs}/written_abs.txt\n\\immediate\\write\\w{{x}}\n\\immediate\\closeout\\w\n\
             \\immediate\\openout\\w=../../../written_rel.txt\n\\immediate\\write\\w{{x}}\n\\immediate\\closeout\\w\n\
             \\openin\\r={abs}/secret.txt\n\\ifeof\\r\\else\\read\\r to\\x\\typeout{{LEAK=\\x}}\\fi\n\
             \\IfFileExists{{{abs}/secret.txt}}{{\\typeout{{EXISTS}}}}{{}}\n\
             \\IfFileExists{{../outside/inc.tex}}{{\\input{{../outside/inc.tex}}}}{{}}\n\
             Inside.\n\\end{{document}}\n"
        );
        project::write_text(&root, "main.tex", &doc).unwrap();
        let req = CompileRequest {
            root: root.display().to_string(),
            main_file: "main.tex".into(),
            engine: Engine::Tectonic,
            flavor: TexFlavor::Xelatex,
            shell_escape: false,
        };
        let res = compile(&req, &CancelHandle::default(), |_| {}).unwrap();
        let tex_log = std::fs::read_to_string(root.join(BUILD_DIR).join("out/main.log")).unwrap_or_default();
        let everything = format!("{}\n{tex_log}", res.log);
        assert!(!res.diagnostics.iter().any(|d| d.message.contains("without its sandbox")), "{:?}", res.diagnostics);
        assert!(!outside.join("written_abs.txt").exists(), "absolute \\openout escaped");
        assert!(!base.join("written_rel.txt").exists() && !root.join("written_rel.txt").exists(), "relative \\openout escaped");
        for leak in ["TOPSECRET42", "EXISTS", "INCLUDEDOUTSIDE"] {
            assert!(!everything.contains(leak), "{leak} got through:\n{everything}");
        }
        // Both are reported in plain words. (Which write Tectonic tries first
        // varies; it stops at the first one refused.)
        let blocked = |what: &str| {
            res.diagnostics.iter().any(|d| d.message.starts_with(&format!("Blocked by the sandbox: the document tried to {what}")))
        };
        assert!(blocked("read") && blocked("write"), "{:?}", res.diagnostics);
        assert!(!res.ok);

        // A plain \openout name still works: it lands in the build folder.
        project::write_text(&root, "main.tex", "\\documentclass{article}\n\\newwrite\\w\n\\begin{document}\n\\immediate\\openout\\w=notes.txt\n\\immediate\\write\\w{fine}\n\\immediate\\closeout\\w\nInside.\n\\end{document}\n").unwrap();
        let res = compile(&req, &CancelHandle::default(), |_| {}).unwrap();
        assert!(res.ok && res.pdf_path.is_some(), "{:?}\n{}", res.diagnostics, res.log);
        assert!(root.join(BUILD_DIR).join("out/notes.txt").is_file());
        std::fs::remove_dir_all(base).ok();
    }

    /// Tectonic's message when another engine was writing the same format
    /// (Windows, cold cache, two builds at once): the build is run again.
    #[test]
    fn shell_escape_only_when_allowed() {
        let req = CompileRequest {
            root: ".".into(),
            main_file: "main.tex".into(),
            engine: Engine::Latexmk,
            flavor: TexFlavor::Xelatex,
            shell_escape: false,
        };
        let has = |r: &CompileRequest| latexmk_args(r, Path::new("out")).iter().any(|a| a == "-shell-escape");
        assert!(!has(&req));
        let allowed = CompileRequest { shell_escape: true, ..req };
        assert!(has(&allowed));
        let args = latexmk_args(&allowed, Path::new("out"));
        assert_eq!(args.first().unwrap(), "-xelatex");
        assert_eq!(args.last().unwrap(), "main.tex");
        // Older frontends don't send the field: off.
        let json = r#"{"root":".","mainFile":"main.tex","engine":"latexmk","flavor":"pdflatex"}"#;
        assert!(!serde_json::from_str::<CompileRequest>(json).unwrap().shell_escape);
    }

    #[test]
    fn recognizes_a_lost_format_race() {
        let result = |ok: bool, canceled: bool, log: &str| CompileResult {
            ok,
            canceled,
            pdf_path: None,
            diagnostics: vec![],
            duration_ms: 0,
            log: log.into(),
            engine_label: "Tectonic".into(),
            details: BuildDetails::default(),
        };
        let raced = "note: downloading tectonic-format-latex.tex\nerror: cannot write format file texput.fmt\n\
                     caused by: failed to persist temporary file: Access is denied. (os error 5)\n";
        assert!(lost_format_race(&result(false, false, raced)));
        assert!(!lost_format_race(&result(false, true, raced)), "a canceled build stays canceled");
        assert!(!lost_format_race(&result(true, false, raced)));
        assert!(!lost_format_race(&result(false, false, "error: main.tex:3: Undefined control sequence")));
    }

    #[test]
    fn mirrors_folders_with_tex_files_into_the_output() {
        let root = std::env::temp_dir().join(format!("kerntex-mirror-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for f in ["main.tex", "chapters/one.tex", "chapters/deep/two.TEX", "images/a.png", ".git/x.tex", "node_modules/y.tex"] {
            project::write_text(&root, f, "").unwrap();
        }
        let out = root.join(BUILD_DIR).join("out");
        std::fs::create_dir_all(&out).unwrap();
        mirror_source_dirs(&root, &out);
        assert!(out.join("chapters").is_dir());
        assert!(out.join("chapters/deep").is_dir());
        assert!(!out.join("images").exists());
        assert!(!out.join(".git").exists());
        assert!(!out.join("node_modules").exists());
        assert!(!out.join(BUILD_DIR).exists(), "never mirrors the build folder into itself");
        std::fs::remove_dir_all(root).ok();
    }

    /// `\include` of a file in a subfolder: TeX writes `chapters/appendix.aux`
    /// into the output folder. Runs with every engine that is installed.
    #[test]
    fn include_from_a_subfolder_compiles() {
        let engines: Vec<Engine> =
            [find_in_path("latexmk").map(|_| Engine::Latexmk), find_tectonic().map(|_| Engine::Tectonic)].into_iter().flatten().collect();
        if engines.is_empty() {
            eprintln!("no TeX engine found; skipping");
            return;
        }
        let _serial = tectonic_lock();
        for engine in engines {
            let root = std::env::temp_dir().join(format!("kerntex-e2e-include-{engine:?}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            project::write_text(
                &root,
                "main.tex",
                "\\documentclass{article}\n\\begin{document}\nMain text.\n\\include{chapters/appendix}\n\\end{document}\n",
            )
            .unwrap();
            project::write_text(&root, "chapters/appendix.tex", "\\section{Appendix}\nAppendix text.\n").unwrap();
            let req = CompileRequest {
                root: root.display().to_string(),
                main_file: "main.tex".into(),
                engine,
                flavor: TexFlavor::Pdflatex,
                shell_escape: false,
            };
            let res = compile(&req, &CancelHandle::default(), |_| {}).unwrap();
            let errors: Vec<_> = res.diagnostics.iter().filter(|d| d.severity == Severity::Error).collect();
            assert!(res.ok && res.pdf_path.is_some(), "{engine:?}: {errors:?}\n{}", &res.log[res.log.len().saturating_sub(3000)..]);
            std::fs::remove_dir_all(root).ok();
        }
    }

    /// A `pdflscape` landscape page: SyncTeX doesn't record the turn, so
    /// forward search must still land on the page, as a tall line (the PDF
    /// viewer turns the page upright). Runs with every engine installed.
    #[test]
    fn landscape_page_maps_onto_the_page() {
        let engines: Vec<Engine> =
            [find_in_path("latexmk").map(|_| Engine::Latexmk), find_tectonic().map(|_| Engine::Tectonic)].into_iter().flatten().collect();
        if engines.is_empty() {
            eprintln!("no TeX engine found; skipping");
            return;
        }
        let _serial = tectonic_lock();
        let src = include_str!("testdata/synctex/landscape-project/main.tex");
        for engine in engines {
            let root = std::env::temp_dir().join(format!("kerntex-e2e-landscape-{engine:?}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            project::write_text(&root, "main.tex", src).unwrap();
            let req = CompileRequest {
                root: root.display().to_string(),
                main_file: "main.tex".into(),
                engine,
                flavor: TexFlavor::Pdflatex,
                shell_escape: false,
            };
            let res = compile(&req, &CancelHandle::default(), |_| {}).unwrap();
            assert!(res.ok, "{engine:?}: {:?}", res.diagnostics);
            let sync = super::super::synctex::load(&root, "main.tex").unwrap();
            for line in [9, 11] {
                let spot = sync.forward("main.tex", line).unwrap();
                assert_eq!(spot.page, 2, "{engine:?}");
                let b = spot.boxes[0];
                // Letter paper: 612 × 792 bp.
                assert!(b.x >= 0.0 && b.y >= 0.0 && b.x + b.width <= 612.0 && b.y + b.height <= 792.0, "{engine:?} line {line}: {b:?}");
                assert!(b.height > 5.0 * b.width, "{engine:?} line {line}: {b:?}");
                let back = sync.backward(2, b.x + b.width / 2.0, b.y + b.height / 2.0).unwrap();
                assert_eq!(back.line, line, "{engine:?}");
            }
            std::fs::remove_dir_all(root).ok();
        }
    }

    /// The bundled engine must build the welcome project (runs where Tectonic
    /// is available, e.g. in CI after `npm run setup:tectonic`).
    #[test]
    fn tectonic_compiles_welcome() {
        if find_tectonic().is_none() {
            eprintln!("Tectonic not found (set KERNTEX_TECTONIC); skipping");
            return;
        }
        let _serial = tectonic_lock();
        let base = std::env::temp_dir().join(format!("kerntex-e2e-tectonic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let root = crate::core::templates::ensure_welcome(&base, false).unwrap();
        let req = CompileRequest {
            root: root.display().to_string(),
            main_file: "main.tex".into(),
            engine: Engine::Tectonic,
            flavor: TexFlavor::Pdflatex,
            shell_escape: false,
        };
        let mut stages = vec![];
        let res = compile(&req, &CancelHandle::default(), |p| stages.push(p.stage)).unwrap();
        let errors: Vec<_> = res.diagnostics.iter().filter(|d| d.severity == Severity::Error).collect();
        assert!(res.ok && res.pdf_path.is_some(), "{errors:?}\n{}", res.log);
        assert!(stages.iter().any(|s| s.starts_with("Typesetting")), "{stages:?}");
        assert!(res.details.packages.iter().any(|p| p.name == "amsmath"), "build details: {:?}", res.details);
        assert!(res.details.program.as_deref().is_some_and(|p| p.contains("XeTeX")), "{:?}", res.details.program);
        let undefined: Vec<_> = res.diagnostics.iter().filter(|d| d.message.contains("undefined")).collect();
        assert!(undefined.is_empty(), "unresolved refs/citations: {undefined:?}");
        let warnings: Vec<_> = res.diagnostics.iter().filter(|d| d.severity == Severity::Warning).collect();
        assert!(warnings.is_empty(), "the example project must be free of warnings: {warnings:?}");

        // A broken document reports file, line and a hint.
        project::write_text(&root, "broken.tex", "\\documentclass{article}\n\\begin{document}\nx \\foo y\n\\end{document}\n").unwrap();
        let req = CompileRequest { main_file: "broken.tex".into(), ..req };
        let res = compile(&req, &CancelHandle::default(), |_| {}).unwrap();
        let err = res.diagnostics.iter().find(|d| d.severity == Severity::Error).expect("an error");
        assert_eq!((err.file.as_deref(), err.line), (Some("broken.tex"), Some(3)), "{:?}", res.diagnostics);
        assert!(err.hint.is_some());

        // An error in an \input file is located there, and names the command.
        project::write_text(&root, "parts/bad.tex", "One.\n\nThree \\nosuchmacro{} here.\n").unwrap();
        project::write_text(&root, "inc.tex", "\\documentclass{article}\n\\begin{document}\n\\input{parts/bad}\n\\end{document}\n")
            .unwrap();
        let res = compile(&CompileRequest { main_file: "inc.tex".into(), ..req.clone() }, &CancelHandle::default(), |_| {}).unwrap();
        let errors: Vec<_> = res.diagnostics.iter().filter(|d| d.severity == Severity::Error).collect();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!((errors[0].file.as_deref(), errors[0].line), (Some("parts/bad.tex"), Some(3)));
        assert!(errors[0].message.contains("\\nosuchmacro"), "{:?}", errors[0]);

        // A successful build still reports undefined references and citations.
        project::write_text(&root, "parts/refs.tex", "And \\ref{also:missing}.\n").unwrap();
        project::write_text(
            &root,
            "refs.tex",
            "\\documentclass{article}\n\\begin{document}\nSee \\ref{sec:missing}\nand \\cite{nokey2099}.\n\\input{parts/refs}\n\\end{document}\n",
        )
        .unwrap();
        let res = compile(&CompileRequest { main_file: "refs.tex".into(), ..req }, &CancelHandle::default(), |_| {}).unwrap();
        assert!(res.ok, "{:?}", res.diagnostics);
        let at = |m: &str| res.diagnostics.iter().find(|d| d.message.contains(m)).map(|d| (d.severity, d.file.clone(), d.line));
        assert_eq!(at("sec:missing"), Some((Severity::Warning, Some("refs.tex".into()), Some(3))), "{:?}", res.diagnostics);
        assert_eq!(at("nokey2099"), Some((Severity::Warning, Some("refs.tex".into()), Some(4))), "{:?}", res.diagnostics);
        assert_eq!(at("also:missing"), Some((Severity::Warning, Some("parts/refs.tex".into()), Some(1))), "{:?}", res.diagnostics);
        std::fs::remove_dir_all(base).ok();
    }
}
