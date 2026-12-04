//! The commands end to end against the real core, through `Shell::call` and
//! through the C interface. Typst is built in, so compiling needs no TeX.

use kerntex_ffi::shell::{Dirs, Shell};
use kerntex_ffi::{kerntex_call, kerntex_free, kerntex_start};
use serde_json::{json, Value};
use std::ffi::{c_char, CStr, CString};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Fresh folders under the system's temp folder, removed on drop.
struct Sandbox(PathBuf);

impl Sandbox {
    fn new(name: &str) -> Self {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("kerntex-ffi-{name}-{}-{stamp}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn dirs(&self) -> Dirs {
        Dirs { projects: self.0.join("projects"), data: self.0.join("data"), cache: self.0.join("cache") }
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

type Events = Arc<Mutex<Vec<(String, Value)>>>;

fn shell(sandbox: &Sandbox) -> (Shell, Events) {
    let events = Events::default();
    let sink = events.clone();
    (Shell::new(sandbox.dirs(), Arc::new(move |event, payload| sink.lock().unwrap().push((event.to_owned(), payload)))), events)
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_else(|| panic!("expected a string, got {value}"))
}

#[test]
fn a_project_from_creation_to_pdf() {
    let sandbox = Sandbox::new("project");
    let (shell, events) = shell(&sandbox);

    let info = shell.call("platform_info", json!({})).unwrap();
    assert_eq!(text(&info["projectsDir"]), sandbox.dirs().projects.display().to_string());
    assert_eq!(text(&info["version"]), env!("CARGO_PKG_VERSION"));
    assert_eq!(shell.call("list_projects", json!({})).unwrap(), json!([]));

    // No `parent`: the app's projects folder.
    let root = shell.call("new_project", json!({ "name": "Paper", "template": "typstArticle" })).unwrap();
    let root = text(&root).to_owned();
    assert!(PathBuf::from(&root).starts_with(sandbox.dirs().projects));
    let listed = shell.call("list_projects", json!({})).unwrap();
    assert_eq!((text(&listed[0]["name"]), text(&listed[0]["kind"])), ("Paper", "typst"));

    let project = shell.call("open_project", json!({ "root": root })).unwrap();
    let main = text(&project["mainFile"]).to_owned();
    assert!(main.ends_with(".typ"), "main file: {main}");

    // Saving checks that the file is still the one that was loaded.
    let source = shell.call("read_file", json!({ "root": root, "path": main })).unwrap();
    let edited = format!("{}\n\nAdded from the test.\n", text(&source));
    shell.call("write_file", json!({ "root": root, "path": main, "content": edited })).unwrap();
    let stale = shell.call("write_file", json!({ "root": root, "path": main, "content": "x", "expected": "not-the-tag" })).unwrap_err();
    assert_eq!(stale.code, Some("changedOnDisk"));

    assert_eq!(shell.call("pdf_path", json!({ "root": root, "mainFile": main })).unwrap(), Value::Null);
    let request = json!({ "root": root, "mainFile": main, "engine": "tectonic", "flavor": "xelatex" });
    let result = shell.call("compile", json!({ "request": request })).unwrap();
    assert_eq!(result["ok"], json!(true), "diagnostics: {}", result["diagnostics"]);
    assert!(events.lock().unwrap().iter().any(|(event, _)| event == "compile://progress"));

    let pdf = shell.call("pdf_path", json!({ "root": root, "mainFile": main })).unwrap();
    assert!(std::fs::read(text(&pdf)).unwrap().starts_with(b"%PDF"));
    let shared = shell.call("export_for_share", json!({ "root": root, "mainFile": main, "kind": "pdf" })).unwrap();
    assert!(PathBuf::from(text(&shared)).starts_with(sandbox.dirs().cache));
    let zip = shell.call("export_for_share", json!({ "root": root, "kind": "clean-zip" })).unwrap();
    assert!(text(&zip).ends_with("Paper.zip"));

    // The exported ZIP comes back as a second project.
    let imported = shell.call("import_zip", json!({ "zip": text(&zip) })).unwrap();
    assert_ne!(text(&imported), root);
    assert_eq!(shell.call("list_projects", json!({})).unwrap().as_array().unwrap().len(), 2);

    shell.call("delete_project", json!({ "root": text(&imported) })).unwrap();
    assert_eq!(shell.call("list_projects", json!({})).unwrap().as_array().unwrap().len(), 1);
}

#[test]
fn files_in_a_project() {
    let sandbox = Sandbox::new("files");
    let (shell, _) = shell(&sandbox);
    let root = shell.call("new_project", json!({ "name": "Notes", "template": "blank" })).unwrap();
    let root = text(&root);

    shell.call("create_dir", json!({ "root": root, "path": "chapters" })).unwrap();
    shell.call("create_file", json!({ "root": root, "path": "chapters/intro.tex" })).unwrap();
    shell.call("rename_path", json!({ "root": root, "from": "chapters/intro.tex", "to": "chapters/start.tex" })).unwrap();
    let tree = shell.call("read_tree", json!({ "root": root })).unwrap();
    let chapters = tree.as_array().unwrap().iter().find(|n| n["name"] == "chapters").expect("the new folder");
    assert_eq!(chapters["children"][0]["path"], json!("chapters/start.tex"));

    // Paths never leave the project.
    std::fs::write(sandbox.dirs().projects.join("secret.txt"), "secret").unwrap();
    assert!(shell.call("read_file", json!({ "root": root, "path": "../secret.txt" })).is_err());
}

#[test]
fn bad_requests_are_errors_not_crashes() {
    let sandbox = Sandbox::new("errors");
    let (shell, _) = shell(&sandbox);
    let unknown = shell.call("no_such_command", json!({})).unwrap_err();
    assert!(unknown.title.contains("no_such_command"));
    let missing = shell.call("read_file", json!({ "root": "x" })).unwrap_err();
    assert!(missing.title.contains("path"), "{}", missing.title);
    let wrong_type = shell.call("git_fetch", json!({ "root": "x", "quiet": "yes" })).unwrap_err();
    assert!(wrong_type.title.contains("quiet"));
}

/// Messages the C callback received.
static RECEIVED: Mutex<Vec<String>> = Mutex::new(Vec::new());

extern "C" fn sink(message: *mut c_char) {
    let text = unsafe { CStr::from_ptr(message) }.to_str().unwrap().to_owned();
    unsafe { kerntex_free(message) };
    RECEIVED.lock().unwrap().push(text);
}

fn answer(id: u64) -> Value {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let found = RECEIVED.lock().unwrap().iter().map(|m| serde_json::from_str::<Value>(m).unwrap()).find(|m| m["id"] == json!(id));
        if let Some(found) = found {
            return found;
        }
        assert!(Instant::now() < deadline, "no answer to call {id}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn the_c_interface_answers_through_the_callback() {
    let sandbox = Sandbox::new("c");
    let d = sandbox.dirs();
    let config = CString::new(json!({ "projects": d.projects, "data": d.data, "cache": d.cache }).to_string()).unwrap();
    let call = |id: u64, command: &str, args: Value| {
        let (command, args) = (CString::new(command).unwrap(), CString::new(args.to_string()).unwrap());
        unsafe { kerntex_call(id, command.as_ptr(), args.as_ptr()) };
        answer(id)
    };

    let broken = CString::new("{}").unwrap();
    let error = unsafe { kerntex_start(broken.as_ptr(), sink) };
    assert!(!error.is_null(), "a configuration without folders is refused");
    unsafe { kerntex_free(error) };
    assert_eq!(call(1, "platform_info", json!({}))["ok"], json!(false), "nothing works before a successful start");

    assert!(unsafe { kerntex_start(config.as_ptr(), sink) }.is_null());
    // A second start (Flutter hot restart) is fine.
    assert!(unsafe { kerntex_start(config.as_ptr(), sink) }.is_null());

    let root = call(2, "new_project", json!({ "name": "C", "template": "typstBlank" }));
    assert_eq!(root["ok"], json!(true), "{root}");
    let failed = call(3, "read_file", json!({ "root": root["value"], "path": "missing.typ" }));
    assert_eq!((&failed["ok"], &failed["error"]["source"]), (&json!(false), &json!("fileSystem")), "{failed}");
    unsafe { kerntex_free(std::ptr::null_mut()) };
}
