//! Sign-in prompts for Git through `GIT_ASKPASS`.
//!
//! Git asks credential helpers (Git Credential Manager, the macOS keychain,
//! libsecret …) for a username and password first. When none answers — no
//! helper installed, or a host like Overleaf that wants a token — it runs the
//! program in `GIT_ASKPASS` with the prompt ("Username for
//! 'https://github.com': ") as its only argument and reads the answer from
//! its standard output.
//!
//! KernTeX points `GIT_ASKPASS` at its own executable. Started that way
//! (`main.rs` calls [`helper_main`] before anything else), it opens no
//! window: it connects back to the running app, hands over the prompt, waits
//! for what the user types into KernTeX's sign-in dialog, prints it and exits.
//!
//! ```text
//! KernTeX ──spawns──▶ git push ──runs──▶ kerntex "Password for '…': "
//!    ▲                    ▲                       │
//!    │ dialog             │ answer on stdout      │ {token, prompt}
//!    └──── Server (127.0.0.1, random port, one-time token) ◀──┘
//! ```
//!
//! - **Channel:** a TCP socket on the loopback interface with a random port,
//!   open only while a pull or push runs. It needs nothing but the standard
//!   library, behaves the same on Windows and Unix, and supports timeouts on
//!   both (Windows named pipes don't).
//! - **Token:** 256 random bits, created per operation. Without it the server
//!   answers nothing; it is compared in constant time.
//! - **Secrets:** the address and token travel in the environment of Git and
//!   its children (`KERNTEX_ASKPASS`, `KERNTEX_ASKPASS_TOKEN`), never on a
//!   command line. The user's answer is never logged, written to disk or put
//!   on a command line; saving it is left to Git's credential helpers.
//! - **Nothing hangs:** the user has [`PROMPT_TIMEOUT`] to answer; the helper
//!   gives up a little later on its own, and a missing app makes it fail at
//!   once. Every failure ends in "no answer", which makes Git stop with a
//!   sign-in error.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

/// Address of the app's prompt server (`127.0.0.1:port`).
pub const ENV_ADDR: &str = "KERNTEX_ASKPASS";
/// One-time token the helper must present.
pub const ENV_TOKEN: &str = "KERNTEX_ASKPASS_TOKEN";

/// How long the user has to answer a prompt.
pub const PROMPT_TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// The helper waits a little longer than the app, so the app decides.
const HELPER_TIMEOUT: Duration = Duration::from_secs(5 * 60 + 30);
/// Connecting and sending a request are instant on a working machine.
const IO_TIMEOUT: Duration = Duration::from_secs(10);
/// Upper bound for one request or answer line.
const MAX_LINE: u64 = 64 * 1024;

// ---------- Prompt texts ----------

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PromptKind {
    Username,
    Password,
    /// Anything else Git (or a program it runs) asks.
    Other,
}

/// Where Git wants to sign in, taken from the prompt.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Target {
    /// `https` (or `http`).
    pub protocol: String,
    /// Host, with a port if the URL has one.
    pub host: String,
    /// Repository path; only present with `credential.useHttpPath`.
    pub path: Option<String>,
    pub username: Option<String>,
}

impl Target {
    /// `https://github.com` — without username and path, for display.
    pub fn url(&self) -> String {
        format!("{}://{}", self.protocol, self.host)
    }

    /// The URL Git uses to look up credential settings.
    pub fn config_url(&self) -> String {
        match &self.path {
            Some(p) => format!("{}://{}/{p}", self.protocol, self.host),
            None => format!("{}/", self.url()),
        }
    }
}

/// Parses Git's credential prompts:
/// `Username for 'https://github.com': ` and
/// `Password for 'https://user@github.com': `.
pub fn parse_prompt(text: &str) -> (PromptKind, Option<Target>) {
    let t = text.trim();
    let (kind, rest) = if let Some(r) = t.strip_prefix("Username for ") {
        (PromptKind::Username, r)
    } else if let Some(r) = t.strip_prefix("Password for ") {
        (PromptKind::Password, r)
    } else {
        return (PromptKind::Other, None);
    };
    let url = rest.trim_end_matches(':').trim().trim_matches('\'');
    (kind, parse_url(url))
}

/// `protocol://[user@]host[/path]` → [`Target`].
fn parse_url(url: &str) -> Option<Target> {
    let (protocol, rest) = url.split_once("://")?;
    let (authority, path) = match rest.split_once('/') {
        Some((a, p)) => (a, (!p.is_empty()).then(|| p.to_string())),
        None => (rest, None),
    };
    let (username, host) = match authority.rsplit_once('@') {
        Some((u, h)) => (Some(percent_decode(u)), h),
        None => (None, authority),
    };
    if protocol.is_empty() || host.is_empty() || host.contains(char::is_whitespace) {
        return None;
    }
    Some(Target { protocol: protocol.to_ascii_lowercase(), host: host.to_ascii_lowercase(), path, username })
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = |c: u8| (c as char).to_digit(16);
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Where a user of a well-known host gets a token, and what to type.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TokenHelp {
    /// Page where a token is created.
    pub url: String,
    /// Link text, e.g. "Create a token on GitHub".
    pub label: String,
    /// What goes into the fields.
    pub hint: String,
    /// The username this host expects, if it's always the same.
    pub username: Option<String>,
}

pub fn token_help(host: &str) -> Option<TokenHelp> {
    let h = |url: &str, label: &str, hint: &str, username: Option<&str>| {
        Some(TokenHelp { url: url.into(), label: label.into(), hint: hint.into(), username: username.map(Into::into) })
    };
    match host {
        "github.com" => h(
            "https://github.com/settings/tokens",
            "Create a token on GitHub",
            "GitHub doesn't accept your account password here: use your GitHub username and a personal access token (with “repo” access) as the password.",
            None,
        ),
        "gitlab.com" => h(
            "https://gitlab.com/-/user_settings/personal_access_tokens",
            "Create a token on GitLab",
            "Use your GitLab username and a personal access token (with “write_repository” access) as the password.",
            None,
        ),
        "git.overleaf.com" => h(
            "https://www.overleaf.com/user/settings",
            "Create a Git token on Overleaf",
            "Overleaf expects the username “git” and a Git authentication token from your Overleaf account settings as the password.",
            Some("git"),
        ),
        _ => None,
    }
}

// ---------- What the UI shows and answers ----------

/// A question for the user, shown as KernTeX's sign-in dialog.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Prompt {
    /// Set by [`Prompts::ask`].
    pub id: u64,
    pub kind: PromptKind,
    /// Git's own text, e.g. "Username for 'https://github.com': ".
    pub text: String,
    /// `github.com`
    pub host: Option<String>,
    /// `https://github.com`
    pub url: Option<String>,
    /// The username the password is for.
    pub username: Option<String>,
    pub help: Option<TokenHelp>,
    /// Where the answer can be remembered; `None` = nowhere safe.
    pub remember: Option<RememberOption>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RememberOption {
    /// e.g. "Git Credential Manager".
    pub label: String,
    /// Git already uses this helper (it saves the sign-in after a success
    /// unless the user says no). `false`: KernTeX would set it up.
    pub configured: bool,
    /// The helper keeps the password in a plain-text file (`store`).
    pub plain_text: bool,
}

/// The user's answer. Never printed: `Debug` hides the value.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    pub value: String,
    /// Save the sign-in through the credential helper.
    #[serde(default)]
    pub remember: bool,
}

impl std::fmt::Debug for Answer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Answer").field("value", &"<hidden>").field("remember", &self.remember).finish()
    }
}

#[derive(Debug)]
pub enum Outcome {
    Answered(Answer),
    Canceled,
    TimedOut,
}

/// Prompts waiting for the user, keyed by id. Shared between the code that
/// asks (a pull/push) and the UI command that answers.
#[derive(Clone, Default)]
pub struct Prompts {
    pending: Arc<Mutex<HashMap<u64, mpsc::Sender<Option<Answer>>>>>,
    next: Arc<AtomicU64>,
}

impl Prompts {
    /// Shows `prompt` (through `show`) and waits for the answer. `closed` is
    /// called when the prompt ends without an answer from the UI (timeout),
    /// so the dialog can close.
    pub fn ask(&self, mut prompt: Prompt, show: impl FnOnce(&Prompt), closed: impl FnOnce(u64), timeout: Duration) -> Outcome {
        let id = self.next.fetch_add(1, Ordering::SeqCst) + 1;
        prompt.id = id;
        let (tx, rx) = mpsc::channel();
        self.pending.lock().unwrap_or_else(|e| e.into_inner()).insert(id, tx);
        show(&prompt);
        let res = rx.recv_timeout(timeout);
        self.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
        match res {
            Ok(Some(a)) => Outcome::Answered(a),
            Ok(None) | Err(mpsc::RecvTimeoutError::Disconnected) => Outcome::Canceled,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                closed(id);
                Outcome::TimedOut
            }
        }
    }

    /// The UI's answer (`None` = canceled). False if the prompt is gone.
    pub fn respond(&self, id: u64, answer: Option<Answer>) -> bool {
        match self.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&id) {
            Some(tx) => tx.send(answer).is_ok(),
            None => false,
        }
    }

    /// Cancels every open prompt (the operation was canceled).
    pub fn cancel_all(&self) {
        for (_, tx) in self.pending.lock().unwrap_or_else(|e| e.into_inner()).drain() {
            let _ = tx.send(None);
        }
    }
}

// ---------- Server (inside the app) ----------

#[derive(Serialize, Deserialize)]
struct Request {
    token: String,
    prompt: String,
}

#[derive(Serialize, Deserialize)]
struct Reply {
    answer: Option<String>,
}

type Handler = dyn Fn(&str) -> Option<String> + Send + Sync;

/// Answers the helper's requests while one Git operation runs. Dropping it
/// closes the port.
pub struct Server {
    addr: SocketAddr,
    token: String,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Server {
    /// Listens on a random loopback port; `handler` turns a prompt into the
    /// answer (`None` = no answer). It may block while the user types.
    pub fn start(handler: impl Fn(&str) -> Option<String> + Send + Sync + 'static) -> io::Result<Server> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let addr = listener.local_addr()?;
        let token = random_token()?;
        let stop = Arc::new(AtomicBool::new(false));
        let handler: Arc<Handler> = Arc::new(handler);
        let thread = {
            let (stop, token) = (stop.clone(), token.clone());
            std::thread::Builder::new().name("git-askpass".into()).spawn(move || {
                for conn in listener.incoming() {
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                    let Ok(conn) = conn else { continue };
                    let (handler, token) = (handler.clone(), token.clone());
                    // One thread per request: a prompt waits for the user.
                    let _ = std::thread::Builder::new().name("git-askpass-conn".into()).spawn(move || {
                        let _ = serve(conn, &token, &*handler);
                    });
                }
            })?
        };
        Ok(Server { addr, token, stop, thread: Some(thread) })
    }

    /// Environment for `git`: run `helper` (KernTeX's own executable) as the
    /// askpass program and tell it where to ask.
    pub fn env(&self, helper: &Path) -> Vec<(&'static str, OsString)> {
        vec![
            ("GIT_ASKPASS", helper.as_os_str().to_owned()),
            (ENV_ADDR, self.addr.to_string().into()),
            (ENV_TOKEN, self.token.clone().into()),
        ]
    }

    #[cfg(test)]
    fn addr(&self) -> String {
        self.addr.to_string()
    }

    #[cfg(test)]
    fn token(&self) -> &str {
        &self.token
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wake the blocking accept so the thread sees `stop`.
        let _ = TcpStream::connect_timeout(&self.addr, Duration::from_secs(1));
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn serve(conn: TcpStream, token: &str, handler: &Handler) -> io::Result<()> {
    conn.set_read_timeout(Some(IO_TIMEOUT))?;
    conn.set_write_timeout(Some(IO_TIMEOUT))?;
    let mut line = String::new();
    BufReader::new((&conn).take(MAX_LINE)).read_line(&mut line)?;
    let Ok(req) = serde_json::from_str::<Request>(&line) else { return Ok(()) };
    if !constant_time_eq(req.token.as_bytes(), token.as_bytes()) {
        // Wrong token: say nothing at all.
        return Ok(());
    }
    let reply = Reply { answer: handler(&req.prompt) };
    let mut out = serde_json::to_vec(&reply).map_err(io::Error::other)?;
    out.push(b'\n');
    (&conn).write_all(&out)?;
    (&conn).flush()
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// 256 bits from the operating system's random source, hex-encoded.
fn random_token() -> io::Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

// ---------- Helper (the `GIT_ASKPASS` program) ----------

/// Runs the askpass helper if this process was started as one (by Git, with
/// [`ENV_ADDR`] set and the prompt as the only argument). Returns the exit
/// code; `None` means "start the app normally".
pub fn helper_main() -> Option<i32> {
    let addr = std::env::var(ENV_ADDR).ok()?;
    let mut args = std::env::args_os().skip(1);
    let prompt = args.next()?;
    if args.next().is_some() {
        return None;
    }
    let token = std::env::var(ENV_TOKEN).unwrap_or_default();
    Some(match ask(&addr, &token, &prompt.to_string_lossy(), HELPER_TIMEOUT) {
        Ok(Some(answer)) => {
            let mut out = io::stdout().lock();
            match out.write_all(answer.as_bytes()).and_then(|_| out.write_all(b"\n")).and_then(|_| out.flush()) {
                Ok(()) => 0,
                Err(_) => 1,
            }
        }
        // Canceled: Git stops with "could not read Username/Password".
        Ok(None) => 1,
        Err(e) => {
            // Shows up in Git's error output; never contains the answer.
            eprintln!("KernTeX couldn't show the sign-in prompt: {e}");
            1
        }
    })
}

/// Asks the app at `addr`; `Ok(None)` = the user canceled.
pub fn ask(addr: &str, token: &str, prompt: &str, timeout: Duration) -> io::Result<Option<String>> {
    let addr: SocketAddr = addr.parse().map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid address"))?;
    if !addr.ip().is_loopback() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "the address isn't on this computer"));
    }
    let conn = TcpStream::connect_timeout(&addr, IO_TIMEOUT)?;
    conn.set_write_timeout(Some(IO_TIMEOUT))?;
    conn.set_read_timeout(Some(timeout))?;
    let mut req = serde_json::to_vec(&Request { token: token.into(), prompt: prompt.into() }).map_err(io::Error::other)?;
    req.push(b'\n');
    (&conn).write_all(&req)?;
    let mut line = String::new();
    BufReader::new((&conn).take(MAX_LINE)).read_line(&mut line)?;
    if line.is_empty() {
        return Err(io::Error::new(io::ErrorKind::ConnectionAborted, "KernTeX closed the connection"));
    }
    let reply: Reply = serde_json::from_str(&line).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    // Git reads one line: a line break inside the answer would cut it.
    Ok(reply.answer.map(|a| a.lines().next().unwrap_or("").to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn parses_git_prompts() {
        let (k, t) = parse_prompt("Username for 'https://github.com': ");
        assert_eq!(k, PromptKind::Username);
        let t = t.unwrap();
        assert_eq!((t.protocol.as_str(), t.host.as_str(), t.username.as_deref(), t.path.as_deref()), ("https", "github.com", None, None));
        assert_eq!(t.url(), "https://github.com");
        assert_eq!(t.config_url(), "https://github.com/");

        let (k, t) = parse_prompt("Password for 'https://jane%40uni.edu@git.overleaf.com': ");
        assert_eq!(k, PromptKind::Password);
        let t = t.unwrap();
        assert_eq!(t.host, "git.overleaf.com");
        assert_eq!(t.username.as_deref(), Some("jane@uni.edu"));

        // credential.useHttpPath and a port.
        let (_, t) = parse_prompt("Password for 'https://git@Example.org:8443/group/thesis.git': ");
        let t = t.unwrap();
        assert_eq!(
            (t.host.as_str(), t.path.as_deref(), t.username.as_deref()),
            ("example.org:8443", Some("group/thesis.git"), Some("git"))
        );
        assert_eq!(t.config_url(), "https://example.org:8443/group/thesis.git");

        assert_eq!(parse_prompt("Enter passphrase for key '/home/x/.ssh/id_ed25519': ").0, PromptKind::Other);
        assert_eq!(parse_prompt("Username for 'nonsense': ").1, None);
    }

    #[test]
    fn decodes_percent_escapes() {
        assert_eq!(percent_decode("a%40b"), "a@b");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%4"), "%4");
        assert_eq!(percent_decode("%zz"), "%zz");
        assert_eq!(percent_decode("%ü1ü"), "%ü1ü");
    }

    #[test]
    fn knows_where_tokens_are_made() {
        assert_eq!(token_help("git.overleaf.com").unwrap().username.as_deref(), Some("git"));
        assert!(token_help("github.com").unwrap().url.starts_with("https://github.com/"));
        assert!(token_help("gitlab.com").is_some());
        assert!(token_help("example.org").is_none());
    }

    #[test]
    fn answer_is_hidden_in_debug_output() {
        let a = Answer { value: "ghp_secret".into(), remember: true };
        assert!(!format!("{a:?}").contains("ghp_secret"));
    }

    #[test]
    fn round_trip_through_the_server() {
        let server = Server::start(|prompt| Some(format!("answer to {prompt}\nsecond line"))).unwrap();
        let got = ask(&server.addr(), server.token(), "Username for 'https://github.com': ", Duration::from_secs(5)).unwrap();
        assert_eq!(got.as_deref(), Some("answer to Username for 'https://github.com': "));
    }

    #[test]
    fn cancel_is_no_answer() {
        let server = Server::start(|_| None).unwrap();
        assert_eq!(ask(&server.addr(), server.token(), "Password for 'https://x@github.com': ", Duration::from_secs(5)).unwrap(), None);
    }

    #[test]
    fn wrong_token_gets_nothing() {
        let asked = Arc::new(AtomicBool::new(false));
        let server = {
            let asked = asked.clone();
            Server::start(move |_| {
                asked.store(true, Ordering::SeqCst);
                Some("secret".into())
            })
            .unwrap()
        };
        let wrong = "0".repeat(64);
        assert!(ask(&server.addr(), &wrong, "Password for 'https://github.com': ", Duration::from_secs(5)).is_err());
        assert!(!asked.load(Ordering::SeqCst));
        // Only loopback addresses are accepted by the helper.
        assert!(ask("192.0.2.1:9", server.token(), "x", Duration::from_secs(1)).is_err());
    }

    #[test]
    fn helper_gives_up_after_its_timeout() {
        let server = Server::start(|_| {
            std::thread::sleep(Duration::from_secs(3));
            Some("late".into())
        })
        .unwrap();
        let start = Instant::now();
        assert!(ask(&server.addr(), server.token(), "x", Duration::from_millis(300)).is_err());
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn app_gone_fails_at_once() {
        let addr = {
            let server = Server::start(|_| None).unwrap();
            server.addr()
        };
        let start = Instant::now();
        assert!(ask(&addr, "t", "x", Duration::from_secs(30)).is_err());
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    fn prompt() -> Prompt {
        Prompt {
            id: 0,
            kind: PromptKind::Password,
            text: "Password: ".into(),
            host: None,
            url: None,
            username: None,
            help: None,
            remember: None,
        }
    }

    #[test]
    fn prompts_are_answered_canceled_or_time_out() {
        let prompts = Prompts::default();
        // Answered from another thread, like the UI command.
        let p = prompts.clone();
        let shown = Arc::new(Mutex::new(None));
        let s = shown.clone();
        let t = std::thread::spawn(move || {
            p.ask(prompt(), |pr| *s.lock().unwrap_or_else(|e| e.into_inner()) = Some(pr.id), |_| {}, Duration::from_secs(10))
        });
        let id = loop {
            if let Some(id) = *shown.lock().unwrap_or_else(|e| e.into_inner()) {
                break id;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        assert!(prompts.respond(id, Some(Answer { value: "tok".into(), remember: true })));
        match t.join().unwrap() {
            Outcome::Answered(a) => assert_eq!((a.value.as_str(), a.remember), ("tok", true)),
            o => panic!("{o:?}"),
        }
        assert!(!prompts.respond(id, None), "answered prompts are gone");

        // Canceled (the operation was stopped).
        let p = prompts.clone();
        let t = std::thread::spawn(move || p.ask(prompt(), |_| {}, |_| {}, Duration::from_secs(10)));
        while prompts.pending.lock().unwrap_or_else(|e| e.into_inner()).is_empty() {
            std::thread::sleep(Duration::from_millis(5));
        }
        prompts.cancel_all();
        assert!(matches!(t.join().unwrap(), Outcome::Canceled));

        // Nobody answers.
        let closed = Arc::new(AtomicBool::new(false));
        let c = closed.clone();
        let o = prompts.ask(prompt(), |_| {}, move |_| c.store(true, Ordering::SeqCst), Duration::from_millis(50));
        assert!(matches!(o, Outcome::TimedOut));
        assert!(closed.load(Ordering::SeqCst));
    }
}
