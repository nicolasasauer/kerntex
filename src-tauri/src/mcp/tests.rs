//! End to end: a real MCP client talks to the server over an in-memory
//! stream; a fake frontend plays the editor.

use super::*;
use crate::core::buildinfo::BuildDetails;
use crate::core::compile::CompileResult;
use crate::core::diagnostics::{Diagnostic, Severity};
use rmcp::model::{CallToolRequestParams, CallToolResult};
use rmcp::service::RunningService;
use rmcp::{RoleClient, ServiceExt};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use tokio::sync::{mpsc, Notify};

/// Open editor buffers of the fake UI: path → text.
type Buffers = Arc<Mutex<HashMap<String, String>>>;

struct FakeFrontend(mpsc::UnboundedSender<(String, Value)>);

impl Frontend for FakeFrontend {
    fn emit(&self, event: &str, payload: Value) {
        let _ = self.0.send((event.to_string(), payload));
    }
}

/// Plays the running build: with `hang` set, a compile never finishes on its own.
#[derive(Default)]
struct FakeBuild {
    hang: AtomicBool,
    running: AtomicBool,
    stop: Notify,
}

#[derive(Clone)]
struct FakeControl(Arc<FakeBuild>);

impl CompileControl for FakeControl {
    fn cancel(&self) -> bool {
        let was_running = self.0.running.swap(false, Ordering::SeqCst);
        if was_running {
            self.0.stop.notify_one();
        }
        was_running
    }
    fn is_running(&self) -> bool {
        self.0.running.load(Ordering::SeqCst)
    }
}

fn canceled_result() -> CompileResult {
    CompileResult {
        ok: false,
        canceled: true,
        pdf_path: None,
        diagnostics: vec![],
        duration_ms: 1000,
        log: String::new(),
        engine_label: "Tectonic".into(),
        details: BuildDetails::default(),
    }
}

struct Harness {
    hub: Arc<Hub>,
    build: Arc<FakeBuild>,
    client: RunningService<RoleClient, ()>,
    buffers: Buffers,
    root: PathBuf,
    /// Where `new_project` creates projects.
    projects: PathBuf,
    /// The fake user's answer to "create this project?".
    confirm: Arc<AtomicBool>,
    /// The `mcp://request` ops the fake UI answered, in order.
    ops: Arc<Mutex<Vec<String>>>,
    events: Arc<Mutex<Vec<(String, Value)>>>,
}

fn temp_project(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("kerntex-mcp-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("chapters")).unwrap();
    std::fs::write(
        root.join("main.tex"),
        "\\documentclass{article}\n\\begin{document}\nHello world.\n\\input{chapters/intro}\n\\end{document}\n",
    )
    .unwrap();
    std::fs::write(root.join("chapters/intro.tex"), "An introduction.\n").unwrap();
    std::fs::write(root.join("main.aux"), "\\relax\n").unwrap();
    root
}

/// Answers `mcp://request` events like the web UI does.
fn handle(hub: &Hub, buffers: &Buffers, root: &Path, confirm: bool, op: &str, args: &Value) -> Result<Value, String> {
    let path = args.get("path").and_then(Value::as_str).unwrap_or_default().to_string();
    // The project that is open now (`new_project` opens another one).
    let open_root = hub.config().project.map(|p| p.root).unwrap_or_else(|| root.to_path_buf());
    let root = open_root.as_path();
    match op {
        "read" => Ok(match buffers.lock().unwrap().get(&path) {
            Some(t) => json!({ "text": t, "dirty": true }),
            None => json!({ "text": null }),
        }),
        "apply" => {
            let base = args["base"].as_str().unwrap();
            let mut b = buffers.lock().unwrap();
            let current = match b.get(&path) {
                Some(t) => t.clone(),
                // Opening a file in the editor turns its line breaks into `\n`.
                None => std::fs::read_to_string(root.join(&path)).unwrap().replace("\r\n", "\n"),
            };
            if current != base {
                return Err("changed meanwhile".into());
            }
            b.insert(path, args["text"].as_str().unwrap().to_string());
            Ok(json!({}))
        }
        "buffers" => Ok(json!({ "buffers": *buffers.lock().unwrap() })),
        "created" => Ok(json!({})),
        "confirm_new_project" => Ok(json!({ "confirmed": confirm })),
        "open_project" => {
            // Like the UI: open it, then report it to the hub before answering.
            let root = PathBuf::from(args["root"].as_str().unwrap());
            let info = crate::core::project::open(&root).map_err(|e| e.title)?;
            let config = hub.config();
            hub.configure(Config { project: Some(Project { root, name: info.name, main_file: info.main_file }), ..config });
            buffers.lock().unwrap().clear();
            Ok(json!({}))
        }
        "compile" => {
            hub.record_compile(&Ok(CompileResult {
                ok: false,
                canceled: false,
                pdf_path: Some(root.join(".kerntex/out/main.pdf").display().to_string()),
                diagnostics: vec![
                    Diagnostic {
                        severity: Severity::Warning,
                        source: "LaTeX".into(),
                        file: Some("main.tex".into()),
                        line: Some(3),
                        column: None,
                        end_line: None,
                        end_column: None,
                        message: "Overfull \\hbox".into(),
                        hint: None,
                        fixes: vec![],
                    },
                    Diagnostic {
                        severity: Severity::Error,
                        source: "LaTeX".into(),
                        file: Some("main.tex".into()),
                        line: Some(4),
                        column: None,
                        end_line: None,
                        end_column: None,
                        message: "Undefined control sequence".into(),
                        hint: Some("Check the spelling of the command.".into()),
                        fixes: vec![],
                    },
                ],
                duration_ms: 1234,
                log: String::new(),
                engine_label: "Tectonic".into(),
                details: BuildDetails::default(),
            }));
            Ok(json!({}))
        }
        other => Err(format!("unknown op {other}")),
    }
}

async fn harness(name: &str, enabled: bool, allow_edits: bool) -> Harness {
    let root = temp_project(name);
    let (tx, mut rx) = mpsc::unbounded_channel();
    let hub = Hub::new(FakeFrontend(tx));
    let projects = root.with_file_name(format!("kerntex-mcp-{name}-projects-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&projects);
    std::fs::create_dir_all(&projects).unwrap();
    hub.configure(Config {
        enabled,
        allow_edits,
        project: Some(Project { root: root.clone(), name: "thesis".into(), main_file: Some("main.tex".into()) }),
        projects_dir: Some(projects.clone()),
    });
    let confirm = Arc::new(AtomicBool::new(true));
    let ops: Arc<Mutex<Vec<String>>> = Arc::default();
    let buffers: Buffers = Arc::default();
    let events: Arc<Mutex<Vec<(String, Value)>>> = Arc::default();
    let build: Arc<FakeBuild> = Arc::default();
    hub.set_compile_control(FakeControl(build.clone()));
    {
        let (hub, buffers, root, events, build) = (hub.clone(), buffers.clone(), root.clone(), events.clone(), build.clone());
        let (confirm, ops) = (confirm.clone(), ops.clone());
        tokio::spawn(async move {
            while let Some((event, payload)) = rx.recv().await {
                if event == "mcp://request" {
                    let id = payload["id"].as_u64().unwrap();
                    ops.lock().unwrap().push(payload["op"].as_str().unwrap().to_string());
                    if payload["op"] == "compile" && build.hang.load(Ordering::SeqCst) {
                        // Like an endless TeX loop: only a cancel ends it.
                        build.running.store(true, Ordering::SeqCst);
                        let (hub, build) = (hub.clone(), build.clone());
                        tokio::spawn(async move {
                            build.stop.notified().await;
                            hub.record_compile(&Ok(canceled_result()));
                            hub.respond(id, Ok(json!({})));
                        });
                        continue;
                    }
                    let confirm = confirm.load(Ordering::SeqCst);
                    let result = handle(&hub, &buffers, &root, confirm, payload["op"].as_str().unwrap(), &payload["args"]);
                    hub.respond(id, result);
                } else {
                    events.lock().unwrap().push((event, payload));
                }
            }
        });
    }
    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    tokio::spawn(hub.clone().serve_connection(server_io));
    let client = ().serve(client_io).await.expect("client connects");
    Harness { hub, build, client, buffers, root, projects, confirm, ops, events }
}

impl Harness {
    async fn call(&self, tool: &'static str, args: Value) -> CallToolResult {
        let params = CallToolRequestParams::new(tool).with_arguments(args.as_object().cloned().unwrap_or_default());
        self.client.call_tool(params).await.expect("tool call")
    }

    async fn ok(&self, tool: &'static str, args: Value) -> Value {
        let r = self.call(tool, args).await;
        assert_ne!(r.is_error, Some(true), "{tool} failed: {:?}", r.content);
        r.structured_content.expect("structured content")
    }

    async fn err(&self, tool: &'static str, args: Value) -> String {
        let r = self.call(tool, args).await;
        assert_eq!(r.is_error, Some(true), "{tool} should fail: {:?}", r.structured_content);
        r.content.iter().filter_map(|c| c.as_text().map(|t| t.text.clone())).collect::<Vec<_>>().join("\n")
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
        let _ = std::fs::remove_dir_all(&self.projects);
    }
}

#[tokio::test]
async fn lists_all_tools_with_schemas_and_hints() {
    let h = harness("tools", true, true).await;
    let tools = h.client.list_all_tools().await.unwrap();
    let names: Vec<_> = tools.iter().map(|t| t.name.to_string()).collect();
    assert_eq!(
        names,
        ["cancel_compile", "compile", "create_file", "edit_file", "get_diagnostics", "list_files", "new_project", "read_file", "search"]
    );
    for t in &tools {
        assert!(t.description.as_ref().is_some_and(|d| !d.is_empty()), "{} has no description", t.name);
        assert!(t.output_schema.is_some(), "{} has no output schema", t.name);
    }
    let read_only = |name: &str| tools.iter().find(|t| t.name == name).unwrap().annotations.as_ref().unwrap().read_only_hint;
    assert_eq!(read_only("read_file"), Some(true));
    assert_eq!(read_only("edit_file"), Some(false));
    let info = h.client.peer_info().unwrap();
    assert_eq!(info.server_info.as_ref().unwrap().name, "kerntex");
    assert!(info.instructions.as_ref().unwrap().contains("edit_file"));
}

#[tokio::test]
async fn explains_how_to_turn_it_on_while_disabled() {
    let h = harness("disabled", false, true).await;
    let msg = h.err("list_files", json!({})).await;
    assert!(msg.contains("turned off"), "{msg}");
    // Nothing from the project leaked.
    assert!(!msg.contains("main.tex"));
}

#[tokio::test]
async fn lists_and_reads_files_including_unsaved_changes() {
    let h = harness("read", true, true).await;
    let list = h.ok("list_files", json!({})).await;
    assert_eq!(list["main_file"], "main.tex");
    let paths: Vec<_> = list["files"].as_array().unwrap().iter().map(|f| f["path"].as_str().unwrap().to_string()).collect();
    assert_eq!(paths, ["chapters/intro.tex", "main.tex"], "aux files are hidden by default");

    let disk = h.ok("read_file", json!({ "path": "main.tex" })).await;
    assert_eq!(disk["unsaved_changes"], false);
    assert!(disk["text"].as_str().unwrap().contains("Hello world."));
    assert_eq!(disk["total_lines"], 5);

    h.buffers.lock().unwrap().insert("main.tex".into(), "unsaved\ntext\n".into());
    let open = h.ok("read_file", json!({ "path": "./main.tex", "start_line": 2, "end_line": 2 })).await;
    assert_eq!(open["text"], "text\n");
    assert_eq!(open["unsaved_changes"], true);
    assert_ne!(open["revision"], disk["revision"]);

    let msg = h.err("read_file", json!({ "path": "../secret.txt" })).await;
    assert!(msg.contains("outside the project"), "{msg}");
}

#[tokio::test]
async fn edits_through_the_editor_and_detects_concurrent_changes() {
    let h = harness("edit", true, true).await;
    let read = h.ok("read_file", json!({ "path": "main.tex" })).await;
    let rev = read["revision"].as_str().unwrap().to_string();
    let out = h
        .ok("edit_file", json!({ "path": "main.tex", "expected_revision": rev, "edits": [{ "old_text": "Hello world.", "new_text": "Hello KernTeX." }] }))
        .await;
    assert_eq!(out["edits_applied"], 1);
    let buffer = h.buffers.lock().unwrap().get("main.tex").cloned().unwrap();
    assert!(buffer.contains("Hello KernTeX."));
    // The disk is untouched until the user (or autosave) saves.
    assert!(std::fs::read_to_string(h.root.join("main.tex")).unwrap().contains("Hello world."));

    // The old revision is stale now.
    let msg = h
        .err("edit_file", json!({ "path": "main.tex", "expected_revision": rev, "edits": [{ "old_text": "KernTeX", "new_text": "x" }] }))
        .await;
    assert!(msg.contains("changed since you read it"), "{msg}");
    let msg = h.err("edit_file", json!({ "path": "main.tex", "edits": [{ "old_text": "nope", "new_text": "x" }] })).await;
    assert!(msg.contains("wasn't found"), "{msg}");
}

#[tokio::test]
async fn creates_files_but_never_overwrites_or_touches_managed_folders() {
    let h = harness("create", true, true).await;
    let out = h.ok("create_file", json!({ "path": "chapters/methods.tex", "content": "Methods.\n" })).await;
    assert_eq!(out["path"], "chapters/methods.tex");
    assert_eq!(std::fs::read_to_string(h.root.join("chapters/methods.tex")).unwrap(), "Methods.\n");
    assert!(h.err("create_file", json!({ "path": "main.tex", "content": "" })).await.contains("already exists"));
    assert!(h.err("create_file", json!({ "path": ".git/config", "content": "" })).await.contains("manages"));
    // Reading there is refused too: a remote URL can hold a token.
    std::fs::create_dir_all(h.root.join(".git")).unwrap();
    std::fs::write(h.root.join(".git/config"), "[remote \"origin\"]\n\turl = https://u:TOKEN@example.org/x.git\n").unwrap();
    for path in [".git/config", ".GIT/config", "./.git/config", "chapters/../.git/config"] {
        assert!(h.err("read_file", json!({ "path": path })).await.contains("sign-in data"), "{path}");
    }
    assert!(h.err("create_file", json!({ "path": "/etc/x", "content": "" })).await.contains("outside the project"));
}

#[tokio::test]
async fn line_breaks_follow_the_editor() {
    let h = harness("linebreaks", true, true).await;
    std::fs::write(h.root.join("crlf.tex"), "one\r\ntwo\r\n").unwrap();
    // A CRLF file that isn't open reads as the editor will hold it.
    let read = h.ok("read_file", json!({ "path": "crlf.tex" })).await;
    assert_eq!(read["text"], "one\ntwo\n");
    let rev = read["revision"].as_str().unwrap().to_string();
    let out = h
        .ok(
            "edit_file",
            json!({ "path": "crlf.tex", "expected_revision": rev, "edits": [{ "old_text": "one\r\ntwo", "new_text": "1\r\n2\r3" }] }),
        )
        .await;
    assert_eq!(h.buffers.lock().unwrap()["crlf.tex"], "1\n2\n3\n", "no extra empty line, no stray \\r");
    // The returned revision is the editor's text: a follow-up edit accepts it.
    h.ok(
        "edit_file",
        json!({ "path": "crlf.tex", "expected_revision": out["revision"], "edits": [{ "old_text": "3", "new_text": "three" }] }),
    )
    .await;
    assert_eq!(h.buffers.lock().unwrap()["crlf.tex"], "1\n2\nthree\n");
}

#[tokio::test]
async fn other_spellings_of_a_path_reach_the_same_editor_buffer() {
    let h = harness("spelling", true, true).await;
    // `..` is resolved before the editor sees the path.
    let read = h.ok("read_file", json!({ "path": "chapters/../main.tex" })).await;
    assert_eq!(read["path"], "main.tex");

    if !h.root.join("CHAPTERS/INTRO.TEX").exists() {
        // Case-sensitive disk: another spelling is another (missing) file.
        h.err("read_file", json!({ "path": "CHAPTERS/INTRO.TEX" })).await;
        assert!(h.buffers.lock().unwrap().is_empty());
        return;
    }
    h.buffers.lock().unwrap().insert("chapters/intro.tex".into(), "Unsaved intro.\n".into());
    let read = h.ok("read_file", json!({ "path": "CHAPTERS/Intro.TEX" })).await;
    assert_eq!(read["path"], "chapters/intro.tex");
    assert_eq!(read["text"], "Unsaved intro.\n", "the editor's text, not the disk's");
    assert_eq!(read["unsaved_changes"], true);

    // Without expected_revision too, the edit lands in the one buffer.
    let out = h.ok("edit_file", json!({ "path": "Chapters\\INTRO.tex", "edits": [{ "old_text": "Unsaved", "new_text": "Edited" }] })).await;
    assert_eq!(out["path"], "chapters/intro.tex");
    let buffers = h.buffers.lock().unwrap().clone();
    assert_eq!(buffers.len(), 1, "{buffers:?}");
    assert_eq!(buffers["chapters/intro.tex"], "Edited intro.\n");

    // A new file in an existing folder takes the folder's spelling.
    let out = h.ok("create_file", json!({ "path": "CHAPTERS/Methods.tex", "content": "Methods.\n" })).await;
    assert_eq!(out["path"], "chapters/Methods.tex");
    // Managed folders can't be reached by another spelling either.
    std::fs::create_dir_all(h.root.join(".kerntex/out")).unwrap();
    assert!(h.err("create_file", json!({ "path": ".KernTeX/out/x.tex", "content": "" })).await.contains("manages"));
    assert!(h.err("create_file", json!({ "path": ".GIT/hooks/x", "content": "" })).await.contains("manages"));
    assert!(h.err("create_file", json!({ "path": "chapters/../.kerntex/out/x.tex", "content": "" })).await.contains("manages"));
    // Windows short names (8.3), where the volume has them.
    if h.root.join("KERNTE~1").exists() {
        assert!(h.err("create_file", json!({ "path": "KERNTE~1/out/x.tex", "content": "" })).await.contains("manages"));
        std::fs::create_dir(h.root.join("long folder name")).unwrap();
        std::fs::write(h.root.join("long folder name/a.tex"), "A.\n").unwrap();
        let read = h.ok("read_file", json!({ "path": "LONGFO~1/a.tex" })).await;
        assert_eq!(read["path"], "long folder name/a.tex");
    }
    assert!(!h.root.join(".kerntex/out/x.tex").exists());
}

#[tokio::test]
async fn read_only_mode_allows_reading_but_not_writing() {
    let h = harness("readonly", true, false).await;
    h.ok("read_file", json!({ "path": "main.tex" })).await;
    let msg = h.err("edit_file", json!({ "path": "main.tex", "edits": [{ "old_text": "Hello", "new_text": "Bye" }] })).await;
    assert!(msg.contains("read-only"), "{msg}");
    assert!(h.err("create_file", json!({ "path": "new.tex" })).await.contains("read-only"));
}

#[tokio::test]
async fn searches_disk_and_unsaved_buffers() {
    let h = harness("search", true, true).await;
    h.buffers.lock().unwrap().insert("chapters/intro.tex".into(), "An unsaved INTRODUCTION.\n".into());
    let out = h.ok("search", json!({ "query": "introduction" })).await;
    let hits = out["hits"].as_array().unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0]["path"], "chapters/intro.tex");
    assert_eq!(hits[0]["text"], "An unsaved INTRODUCTION.");
    let out = h.ok("search", json!({ "query": "document", "max_results": 1 })).await;
    assert_eq!(out["truncated"], true);
}

/// latexmk runs `latexmkrc` / `.latexmkrc` in the project folder as Perl on
/// every compile, shell escape or not: an agent writing one could run any
/// program on the next compile.
#[tokio::test]
async fn agents_cant_write_latexmk_configuration() {
    let h = harness("latexmkrc", true, true).await;
    for path in ["latexmkrc", ".latexmkrc", ".LatexMkRc", "chapters/../latexmkrc", "./.latexmkrc"] {
        let msg = h.err("create_file", json!({ "path": path, "content": "system('touch PWNED');" })).await;
        assert!(msg.contains("latexmk"), "{path}: {msg}");
    }
    std::fs::write(h.root.join(".latexmkrc"), "$pdf_mode = 1;\n").unwrap();
    let msg =
        h.err("edit_file", json!({ "path": ".latexmkrc", "edits": [{ "old_text": "$pdf_mode = 1;", "new_text": "system('x');" }] })).await;
    assert!(msg.contains("latexmk"), "{msg}");
    // Reading it is fine.
    h.ok("read_file", json!({ "path": ".latexmkrc" })).await;
    assert!(!h.root.join("latexmkrc").exists());
}

/// `read_file` refuses a link that leads out of the project; `search` must
/// not read through it either.
#[cfg(unix)]
#[tokio::test]
async fn search_does_not_follow_links_out_of_the_project() {
    let h = harness("search-link", true, true).await;
    let outside = std::env::temp_dir().join(format!("kerntex-mcp-secret-{}", std::process::id()));
    std::fs::write(&outside, "TOPSECRET key\n").unwrap();
    std::os::unix::fs::symlink(&outside, h.root.join("notes.tex")).unwrap();
    assert!(h.err("read_file", json!({ "path": "notes.tex" })).await.contains("outside the project"));
    let out = h.ok("search", json!({ "query": "TOPSECRET" })).await;
    std::fs::remove_file(&outside).ok();
    assert_eq!(out["hits"].as_array().unwrap().len(), 0, "{out}");
}

#[tokio::test]
async fn compiles_and_reports_diagnostics_errors_first() {
    let h = harness("compile", true, true).await;
    assert!(h.err("get_diagnostics", json!({})).await.contains("compile first"));
    let report = h.ok("compile", json!({})).await;
    assert_eq!(report["errors"], 1);
    assert_eq!(report["warnings"], 1);
    assert_eq!(report["diagnostics"][0]["severity"], "error");
    assert_eq!(report["diagnostics"][0]["hint"], "Check the spelling of the command.");
    assert_eq!(report["pdf"], ".kerntex/out/main.pdf");
    assert_eq!(report["project"], "thesis");
    assert_eq!(report["timed_out"], false);
    let again = h.ok("get_diagnostics", json!({})).await;
    assert_eq!(again, report);
}

#[tokio::test]
async fn reports_clients_and_activity_to_the_ui_and_disconnects() {
    let h = harness("activity", true, true).await;
    h.ok("read_file", json!({ "path": "main.tex" })).await;
    assert_eq!(h.hub.clients().len(), 1);
    {
        let events = h.events.lock().unwrap();
        assert!(events.iter().any(|(e, _)| e == "mcp://clients"));
        let activity = events.iter().find(|(e, _)| e == "mcp://activity").expect("activity event");
        assert_eq!(activity.1["tool"], "read_file");
        assert_eq!(activity.1["detail"], "main.tex");
        assert_eq!(activity.1["ok"], true);
    }
    h.hub.disconnect_all();
    for _ in 0..50 {
        if h.hub.clients().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(h.hub.clients().is_empty(), "disconnect ends the connection");
}

#[tokio::test]
async fn stops_a_build_that_makes_no_progress() {
    let h = harness("timeout", true, true).await;
    h.build.hang.store(true, Ordering::SeqCst);
    let started = Instant::now();
    let report = h.ok("compile", json!({ "timeout_seconds": 1 })).await;
    assert!(started.elapsed() < Duration::from_secs(5), "took {:?}", started.elapsed());
    assert_eq!(report["timed_out"], true);
    assert_eq!(report["canceled"], true);
    assert_eq!(report["ok"], false);
    assert!(report["diagnostics"][0]["message"].as_str().unwrap().contains("no progress for 1 s and was stopped"), "{report}");
    assert!(!h.build.running.load(Ordering::SeqCst), "the build was cancelled");
    // get_diagnostics shows the stopped build.
    assert_eq!(h.ok("get_diagnostics", json!({})).await["canceled"], true);
}

#[tokio::test]
async fn progress_keeps_a_slow_build_alive() {
    let h = harness("progress", true, true).await;
    h.build.hang.store(true, Ordering::SeqCst);
    let (hub, build) = (h.hub.clone(), h.build.clone());
    // A long download: progress every 400 ms for 2 s, then the build ends.
    tokio::spawn(async move {
        for i in 0..5 {
            tokio::time::sleep(Duration::from_millis(400)).await;
            hub.compile_progress(&Progress {
                stage: "Downloading packages".into(),
                detail: Some(format!("pkg{i}.sty")),
                elapsed_ms: 0,
                downloads: None,
            });
        }
        FakeControl(build).cancel();
    });
    let report = h.ok("compile", json!({ "timeout_seconds": 1 })).await;
    assert_eq!(report["timed_out"], false, "{report}");
}

#[tokio::test]
async fn cancel_compile_stops_a_running_build() {
    let h = harness("cancel", true, true).await;
    assert_eq!(h.ok("cancel_compile", json!({})).await["stopped"], false);
    h.build.running.store(true, Ordering::SeqCst);
    assert_eq!(h.ok("cancel_compile", json!({})).await["stopped"], true);
    assert!(!h.build.running.load(Ordering::SeqCst));
}

#[tokio::test]
async fn refuses_edits_after_the_user_opens_another_project() {
    let h = harness("switch", true, true).await;
    let read = h.ok("read_file", json!({ "path": "main.tex" })).await;
    assert_eq!(read["project"], "thesis");
    let rev = read["revision"].as_str().unwrap().to_string();

    // The user opens another project that also has a main.tex.
    let other = temp_project("switch-other");
    h.hub.configure(Config {
        project: Some(Project { root: other.clone(), name: "sudoku".into(), main_file: Some("main.tex".into()) }),
        ..h.hub.config()
    });
    let edit = json!({ "path": "main.tex", "edits": [{ "old_text": "Hello world.", "new_text": "Changed." }] });
    let msg = h.err("edit_file", edit.clone()).await;
    assert!(msg.contains("“sudoku” is open now, not “thesis”"), "{msg}");
    assert!(h.err("create_file", json!({ "path": "x.tex" })).await.contains("another project"));
    assert!(!other.join("x.tex").exists());

    // After reading in the new project, a revision from the old one is still refused …
    h.ok("list_files", json!({})).await;
    let mut with_old_rev = edit.clone();
    with_old_rev["expected_revision"] = json!(rev);
    let msg = h.err("edit_file", with_old_rev).await;
    assert!(msg.contains("read in another project"), "{msg}");
    // … but a plain edit now goes to the project the agent knows is open.
    assert_eq!(h.ok("edit_file", edit).await["project"], "sudoku");
    std::fs::remove_dir_all(other).ok();
}

#[tokio::test]
async fn accepts_revisions_without_a_project_tag() {
    let h = harness("oldrev", true, true).await;
    h.ok("read_file", json!({ "path": "main.tex" })).await;
    let text = std::fs::read_to_string(h.root.join("main.tex")).unwrap();
    let bare = crate::core::edits::revision(&text);
    let out = h
        .ok("edit_file", json!({ "path": "main.tex", "expected_revision": bare, "edits": [{ "old_text": "Hello", "new_text": "Hi" }] }))
        .await;
    assert_eq!(out["edits_applied"], 1);
}

#[tokio::test]
async fn reading_and_searching_refuse_odd_bounds_and_keep_indentation() {
    let h = harness("bounds", true, true).await;
    assert!(h.err("read_file", json!({ "path": "main.tex", "start_line": 0 })).await.contains("1-based"));
    assert!(h.err("read_file", json!({ "path": "main.tex", "start_line": 3, "end_line": 2 })).await.contains("before start_line"));
    // `..` that stays inside the project is fine.
    assert!(h.ok("read_file", json!({ "path": "chapters/../main.tex" })).await["text"].as_str().unwrap().contains("Hello"));

    assert!(h.err("search", json!({ "query": "Hello\nworld" })).await.contains("single lines"));
    assert!(h.err("search", json!({ "query": "Hello", "max_results": 0 })).await.contains("between 1 and 500"));
    std::fs::write(h.root.join("chapters/intro.tex"), "\\begin{itemize}\n    \\item An introduction.\n\\end{itemize}\n").unwrap();
    let out = h.ok("search", json!({ "query": "\\item" })).await;
    assert_eq!(out["hits"][0]["text"], "    \\item An introduction.");
}

#[tokio::test]
async fn create_file_explains_folders_and_invalid_names_without_leftovers() {
    let h = harness("names", true, true).await;
    assert!(h.err("create_file", json!({ "path": "chapters/" })).await.contains("names a folder"));
    assert!(h.err("create_file", json!({ "path": "chapters" })).await.contains("is a folder"));
    let msg = h.err("create_file", json!({ "path": "chapters/bad:name?.tex" })).await;
    assert!(msg.contains("isn't a valid file name"), "{msg}");
    let names: Vec<_> = std::fs::read_dir(h.root.join("chapters")).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names, ["intro.tex"], "nothing left behind");
}

#[tokio::test]
async fn generated_files_stale_pdf_and_stale_diagnostics() {
    let h = harness("stale", true, true).await;
    let out = h.root.join(".kerntex/out");
    std::fs::create_dir_all(&out).unwrap();
    let pdf = std::fs::File::create(out.join("main.pdf")).unwrap();
    std::fs::write(out.join("main.log"), "log").unwrap();

    let list = h.ok("list_files", json!({ "include_generated": true })).await;
    let paths: Vec<_> = list["files"].as_array().unwrap().iter().map(|f| f["path"].as_str().unwrap().to_string()).collect();
    assert!(paths.contains(&".kerntex/out/main.pdf".to_string()), "{paths:?}");
    assert!(paths.contains(&"main.aux".to_string()), "{paths:?}");

    // A PDF written during the build is fresh; one from an hour ago is stale.
    assert_eq!(h.ok("compile", json!({})).await["pdf_stale"], false);
    pdf.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(3600)).unwrap();
    assert_eq!(h.ok("compile", json!({})).await["pdf_stale"], true);

    assert_eq!(h.ok("get_diagnostics", json!({})).await["stale"], false);
    h.buffers.lock().unwrap().insert("main.tex".into(), "changed\n".into());
    assert_eq!(h.ok("get_diagnostics", json!({})).await["stale"], true);
}

#[tokio::test]
async fn new_project_is_created_and_opened_after_the_user_confirms() {
    let h = harness("newproject", true, true).await;
    // The agent worked in the old project before.
    h.ok("read_file", json!({ "path": "main.tex" })).await;

    let out = h.ok("new_project", json!({ "name": "Lab report", "template": "typst_article" })).await;
    let root = h.projects.join("Lab report");
    assert_eq!(out["project"], "Lab report");
    assert_eq!(out["main_file"], "main.typ");
    assert_eq!(out["folder"], root.display().to_string());
    assert!(out["files"].as_array().unwrap().iter().any(|f| f == "main.typ"), "{out}");
    assert!(root.join("main.typ").is_file());
    assert_eq!(*h.ops.lock().unwrap(), ["read", "confirm_new_project", "open_project"]);
    assert_eq!(h.hub.config().project.unwrap().root, root);

    // The agent's next calls work on the new project, edits included.
    let read = h.ok("read_file", json!({ "path": "main.typ" })).await;
    assert_eq!(read["project"], "Lab report");
    let first = read["text"].as_str().unwrap().lines().find(|l| !l.trim().is_empty()).unwrap().to_string();
    let edit = h.ok("edit_file", json!({ "path": "main.typ", "edits": [{ "old_text": first, "new_text": "// edited" }] })).await;
    assert_eq!(edit["project"], "Lab report");
    // Even without reading first: creating the project told the agent which one is open.
    let out = h.ok("new_project", json!({ "name": "Second", "template": "article" })).await;
    assert_eq!(out["main_file"], "main.tex");
    h.ok("create_file", json!({ "path": "notes.tex", "content": "x" })).await;
    assert!(h.projects.join("Second/notes.tex").is_file());

    // Never over an existing folder: refused before the user is asked.
    let asked = h.ops.lock().unwrap().len();
    let msg = h.err("new_project", json!({ "name": "Lab report", "template": "blank" })).await;
    assert!(msg.contains("already exists"), "{msg}");
    assert_eq!(h.ops.lock().unwrap().len(), asked, "no dialog for a refused name");

    let activity = h.events.lock().unwrap().iter().filter(|(e, p)| e == "mcp://activity" && p["tool"] == "new_project").count();
    assert_eq!(activity, 3);
}

#[tokio::test]
async fn new_project_creates_nothing_when_the_user_declines() {
    let h = harness("newproject-decline", true, true).await;
    h.confirm.store(false, Ordering::SeqCst);
    let msg = h.err("new_project", json!({ "name": "Thesis", "template": "report" })).await;
    assert!(msg.contains("declined"), "{msg}");
    assert!(!h.projects.join("Thesis").exists());
    assert_eq!(*h.ops.lock().unwrap(), ["confirm_new_project"], "not opened");
    assert_eq!(h.hub.config().project.unwrap().root, h.root, "the open project stays");
}

#[tokio::test]
async fn new_project_refuses_paths_bad_names_and_read_only_mode() {
    let h = harness("newproject-names", true, true).await;
    for name in ["../escape", "a/b", "a\\b", "..", ".", "", "  ", ".hidden", "trailing.", "CON", "lpt1.tex", "C:evil", "tab\tname"] {
        let msg = h.err("new_project", json!({ "name": name, "template": "blank" })).await;
        assert!(msg.contains("can't be a project name"), "{name:?}: {msg}");
    }
    let long = "x".repeat(server::MAX_PROJECT_NAME + 1);
    assert!(h.err("new_project", json!({ "name": long, "template": "blank" })).await.contains("longer than"));
    // Only the templates KernTeX offers.
    let params = CallToolRequestParams::new("new_project")
        .with_arguments(json!({ "name": "Ok", "template": "../../etc" }).as_object().cloned().unwrap());
    let refused = match h.client.call_tool(params).await {
        Ok(r) => r.is_error == Some(true),
        Err(_) => true, // invalid params
    };
    assert!(refused, "unknown template accepted");
    assert!(h.ops.lock().unwrap().is_empty(), "the user was never asked");
    assert_eq!(std::fs::read_dir(&h.projects).unwrap().count(), 0, "nothing was created");
    assert!(!h.root.parent().unwrap().join("escape").exists());

    // Without a projects folder there is nowhere to create it.
    h.hub.configure(Config { projects_dir: None, ..h.hub.config() });
    assert!(h.err("new_project", json!({ "name": "Ok", "template": "blank" })).await.contains("doesn't know where"));

    let ro = harness("newproject-readonly", true, false).await;
    assert!(ro.err("new_project", json!({ "name": "Ok", "template": "blank" })).await.contains("read-only"));
    let off = harness("newproject-off", false, true).await;
    assert!(off.err("new_project", json!({ "name": "Ok", "template": "blank" })).await.contains("turned off"));
    assert_eq!(std::fs::read_dir(&ro.projects).unwrap().count() + std::fs::read_dir(&off.projects).unwrap().count(), 0);
}

/// `kerntex-mcp` lists the tools itself until KernTeX is started, from a copy
/// in `mcp-proxy/src/offline.json`. Run with `KERNTEX_UPDATE_OFFLINE=1` to
/// rewrite that copy after changing a tool.
#[test]
fn proxy_offline_copy_of_the_tools_is_current() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("mcp-proxy/src/offline.json");
    let current = server::offline_snapshot();
    if std::env::var_os("KERNTEX_UPDATE_OFFLINE").is_some() {
        std::fs::write(&path, serde_json::to_string_pretty(&current).unwrap() + "\n").unwrap();
        return;
    }
    let stored: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert!(
        stored == current,
        "{} is out of date. Run `KERNTEX_UPDATE_OFFLINE=1 cargo test proxy_offline` in src-tauri to update it.",
        path.display()
    );
}
