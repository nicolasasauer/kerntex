//! The Git sign-in prompt end to end: the real `git`, the real KernTeX
//! executable as `GIT_ASKPASS` helper (`main.rs` → `askpass::helper_main`),
//! and the prompt server inside the app (core/askpass.rs).

use kerntex_lib::core::askpass::{self, Answer, Outcome, Prompt, PromptKind};
use kerntex_lib::core::git::{self, GitCancel};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, Once};

fn has_git() -> bool {
    Command::new("git").arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

fn tmp(name: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("kerntex-askpass-{name}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Keeps the user's (and the CI machine's) Git configuration out: no
/// credential helper may answer, so Git has to ask the askpass program.
fn isolate_git() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let dir = tmp("config");
        let global = dir.join("gitconfig");
        std::fs::write(&global, "[user]\n\tname = Test\n\temail = test@example.com\n[init]\n\tdefaultBranch = main\n").unwrap();
        std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
        std::env::set_var("GIT_CONFIG_GLOBAL", &global);
        // The fake server below is plain HTTP on this machine.
        for v in ["NO_PROXY", "no_proxy"] {
            std::env::set_var(v, "127.0.0.1,localhost");
        }
        git::set_askpass_helper(PathBuf::from(env!("CARGO_BIN_EXE_kerntex")));
    });
}

fn run_git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git").current_dir(dir).args(args).stdout(Stdio::null()).stderr(Stdio::null()).status().unwrap().success();
    assert!(ok, "git {args:?} failed");
}

/// `git credential fill` with no helper configured asks `GIT_ASKPASS` for the
/// username and the password; KernTeX's helper gets both from the server.
#[test]
fn git_gets_the_answers_through_the_helper() {
    if !has_git() {
        eprintln!("git not installed; skipping");
        return;
    }
    isolate_git();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let server = {
        let seen = seen.clone();
        askpass::Server::start(move |prompt| {
            seen.lock().unwrap().push(prompt.to_string());
            match askpass::parse_prompt(prompt).0 {
                PromptKind::Username => Some("jane".into()),
                PromptKind::Password => Some("s3cret token".into()),
                PromptKind::Other => None,
            }
        })
        .unwrap()
    };
    let dir = tmp("fill");
    let mut child = Command::new("git")
        .current_dir(&dir)
        .args(["credential", "fill"])
        .envs(server.env(Path::new(env!("CARGO_BIN_EXE_kerntex"))))
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"protocol=https\nhost=git.example.org\n\n").unwrap();
    let out = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(stdout.contains("username=jane\n"), "{stdout}");
    assert!(stdout.contains("password=s3cret token\n"), "{stdout}");
    assert_eq!(
        *seen.lock().unwrap(),
        vec!["Username for 'https://git.example.org': ".to_string(), "Password for 'https://jane@git.example.org': ".to_string()]
    );

    // Canceled: the helper prints nothing and fails, so Git gives up.
    let server = askpass::Server::start(|_| None).unwrap();
    let mut child = Command::new("git")
        .current_dir(&dir)
        .args(["credential", "fill"])
        .envs(server.env(Path::new(env!("CARGO_BIN_EXE_kerntex"))))
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"protocol=https\nhost=git.example.org\n\n").unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(!out.status.success());
    assert!(!String::from_utf8_lossy(&out.stdout).contains("password="));
    std::fs::remove_dir_all(dir).ok();
}

/// A fake Git server that always answers "401 – sign in", and remembers the
/// `Authorization` headers it got.
fn fake_remote() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/thesis.git", listener.local_addr().unwrap());
    let auth = Arc::new(Mutex::new(Vec::new()));
    let seen = auth.clone();
    std::thread::spawn(move || {
        for conn in listener.incoming().flatten() {
            let mut reader = BufReader::new(&conn);
            let mut line = String::new();
            while reader.read_line(&mut line).is_ok_and(|n| n > 0) {
                if line == "\r\n" {
                    break;
                }
                if let Some(v) = line.strip_prefix("Authorization: ").or_else(|| line.strip_prefix("authorization: ")) {
                    seen.lock().unwrap().push(v.trim().to_string());
                }
                line.clear();
            }
            let _ = (&conn).write_all(
                b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"test\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
        }
    });
    (url, auth)
}

fn repo_with_remote(name: &str, url: &str) -> PathBuf {
    let root = tmp(name);
    std::fs::write(root.join("main.tex"), "\\documentclass{article}\n").unwrap();
    git::init(&root).unwrap();
    run_git(&root, &["config", "user.name", "Test"]);
    run_git(&root, &["config", "user.email", "test@example.com"]);
    git::commit(&root, "Initial commit").unwrap();
    git::set_remote(&root, url).unwrap();
    root
}

fn base64(s: &str) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let b = s.as_bytes();
    let mut out = String::new();
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { T[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

#[test]
fn push_sends_the_typed_sign_in_and_explains_the_rejection() {
    if !has_git() {
        eprintln!("git not installed; skipping");
        return;
    }
    isolate_git();
    let (url, auth) = fake_remote();
    let root = repo_with_remote("push", &url);
    let host = url.trim_start_matches("http://").split('/').next().unwrap().to_string();

    let prompts: Arc<Mutex<Vec<Prompt>>> = Arc::default();
    let ask: git::Ask = {
        let prompts = prompts.clone();
        Arc::new(move |p: Prompt| {
            let value = if p.kind == PromptKind::Username { "jane" } else { "wrong-token" };
            prompts.lock().unwrap().push(p);
            Outcome::Answered(Answer { value: value.into(), remember: false })
        })
    };
    let e = git::push(&root, &GitCancel::default(), |_| {}, &ask).unwrap_err();
    assert_eq!(e.title, format!("Push was rejected – sign-in failed for {host}"));
    assert_eq!(e.code, Some(git::SIGN_IN));
    assert!(!format!("{e:?}").contains("wrong-token"), "the password never shows up in an error");
    // Git sent exactly what the user typed.
    assert!(auth.lock().unwrap().contains(&format!("Basic {}", base64("jane:wrong-token"))), "{:?}", auth.lock().unwrap());
    let p = prompts.lock().unwrap();
    assert_eq!(p.iter().map(|p| p.kind).collect::<Vec<_>>(), vec![PromptKind::Username, PromptKind::Password]);
    assert_eq!(p[0].host.as_deref(), Some(host.as_str()));
    assert_eq!(p[1].username.as_deref(), Some("jane"));
    // None is configured here. A secure one may still be installed and offered
    // for setting up (Git Credential Manager comes with Git for Windows).
    if let Some(r) = &p[1].remember {
        assert!(!r.configured && !r.plain_text, "no credential helper is configured here: {r:?}");
    }
    drop(p);

    // Canceled in the dialog: a clear message, not Git's.
    let e = git::push(&root, &GitCancel::default(), |_| {}, &git::no_prompts()).unwrap_err();
    assert_eq!(e.title, format!("Push stopped – sign-in to {host} was canceled"));
    assert_eq!(e.code, Some(git::SIGN_IN));

    // Nobody answered in time.
    let e = git::push(&root, &GitCancel::default(), |_| {}, &(Arc::new(|_| Outcome::TimedOut) as git::Ask)).unwrap_err();
    assert_eq!(e.title, format!("Push stopped – sign-in to {host} timed out"));
    std::fs::remove_dir_all(root).ok();
}
