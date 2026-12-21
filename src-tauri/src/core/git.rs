//! Git integration through the system `git` binary.
//!
//! Calling the installed Git (instead of embedding a Git library) means the
//! user's own configuration and sign-in keep working: the Git Credential
//! Manager on Windows, SSH keys, `includeIf`, hooks. Only when no credential
//! helper can answer does Git ask KernTeX for a username and password or
//! token (see [`super::askpass`]); KernTeX passes the answer to Git and never
//! stores it itself.
//!
//! The project folder may be the repository root or a subfolder of a larger
//! repository; all paths exchanged with the UI are relative to the *project*
//! (like everywhere else in KernTeX), and commits only include the project
//! folder.

use super::askpass::{self, Outcome, Prompt, PromptKind, RememberOption, Target};
use super::changes;
use super::compile::{find_in_path, hide_window, kill_tree};
use super::error::{AppError, ErrorSource, Result};
use super::project::{self, BUILD_DIR};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Build output never goes into a commit, even if the repository's
/// `.gitignore` doesn't exclude it.
const EXCLUDE_BUILD: &str = ":(exclude).kerntex/out";

/// Upper bound for a diff sent to the UI.
const MAX_DIFF_BYTES: usize = 512 * 1024;

/// Error code: signing in to the remote failed, was canceled or timed out.
/// The UI offers “Sign in again”.
pub const SIGN_IN: &str = "gitSignIn";

/// Shows a sign-in prompt to the user and waits for the answer (see
/// [`askpass::Prompts`]). Called from another thread while Git waits.
pub type Ask = Arc<dyn Fn(Prompt) -> Outcome + Send + Sync>;

/// An [`Ask`] that never gets an answer (no UI, e.g. tests).
pub fn no_prompts() -> Ask {
    Arc::new(|_| Outcome::Canceled)
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ChangeKind {
    Modified,
    Added,
    Deleted,
    Renamed,
    Untracked,
    Conflicted,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GitChange {
    /// Project-relative path with `/`.
    pub path: String,
    /// Previous path of a rename.
    pub old_path: Option<String>,
    pub kind: ChangeKind,
    /// A conflict where one side deleted the file and the other changed it:
    /// there's no text to merge, only “keep it” or “delete it”.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deleted_by: Option<DeletedBy>,
}

/// Who deleted a file the other side changed. In a pull, “you” are the local
/// branch and the remote is the branch pulled in.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum DeletedBy {
    You,
    Remote,
    Both,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CommitInfo {
    pub hash: String,
    pub subject: String,
    /// Unix seconds.
    pub time: i64,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct GitStatus {
    /// `git --version` output; `None` = Git isn't installed (or not found).
    pub git_version: Option<String>,
    /// The project folder is inside a Git work tree.
    pub repo: bool,
    /// Current branch; `None` when detached.
    pub branch: Option<String>,
    /// e.g. `origin/main`.
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    /// Remote that push/pull use (upstream's remote, else `origin`, else the first one).
    pub remote: Option<String>,
    pub remote_url: Option<String>,
    pub has_commits: bool,
    pub last_commit: Option<CommitInfo>,
    /// A merge stopped with conflicts and is waiting for a commit.
    pub merging: bool,
    /// `user.name` / `user.email` are configured (needed to commit).
    pub identity: Option<Identity>,
    pub changes: Vec<GitChange>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Identity {
    pub name: String,
    pub email: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PullResult {
    /// HEAD moved: files on disk may have changed.
    pub updated: bool,
    /// Files with merge conflicts (project-relative); empty = clean.
    pub conflicts: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitProgress {
    /// "pull" or "push".
    pub op: String,
    /// Latest progress line from Git, e.g. "Writing objects: 45% (9/20)".
    pub line: String,
}

/// Lets the UI cancel a running pull/push (kills the `git` process tree).
#[derive(Clone, Default)]
pub struct GitCancel {
    child: Arc<Mutex<Option<Child>>>,
    canceled: Arc<AtomicBool>,
}

impl GitCancel {
    pub fn cancel(&self) -> bool {
        if let Some(child) = self.child.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            self.canceled.store(true, Ordering::SeqCst);
            kill_tree(child);
            return true;
        }
        false
    }
}

// ---------- Running git ----------

fn git_bin() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("KERNTEX_GIT") {
        return Some(PathBuf::from(p));
    }
    if let Some(p) = find_in_path("git") {
        return Some(p);
    }
    // Apps started from the Start menu sometimes miss PATH changes made by a
    // Git installation that happened after login.
    if cfg!(windows) {
        let candidates = [std::env::var_os("ProgramFiles"), std::env::var_os("ProgramW6432"), std::env::var_os("LOCALAPPDATA")];
        for base in candidates.into_iter().flatten() {
            let base = PathBuf::from(base);
            for rel in ["Git/cmd/git.exe", "Programs/Git/cmd/git.exe"] {
                let p = base.join(rel);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    None
}

fn not_installed() -> AppError {
    AppError::new(ErrorSource::Git, "Git isn't installed")
        .hint("Install Git from git-scm.com (on Windows: “Git for Windows”, which also brings the Git Credential Manager for signing in to GitHub). Restart KernTeX afterwards.")
}

/// Before the subcommand in every call that names a file from the UI: Git
/// reads paths as patterns otherwise, so `notes[1].tex` would also mean
/// `notes1.tex`. Not for the calls that use `:(exclude)`.
const LITERAL: &str = "--literal-pathspecs";

fn command(root: &Path) -> Result<Command> {
    let bin = git_bin().ok_or_else(not_installed)?;
    let mut c = Command::new(bin);
    c.current_dir(root)
        // English messages so errors can be recognised and explained.
        .env("LC_ALL", "C")
        .env("LANGUAGE", "C")
        // Never wait for input on a terminal nobody can see. Credential
        // helpers with their own window (Git Credential Manager) still work.
        .env("GIT_TERMINAL_PROMPT", "0")
        // Status checks must not take the index lock away from a real command.
        .env("GIT_OPTIONAL_LOCKS", "0")
        .args(["-c", "core.quotepath=false", "-c", "color.ui=false"])
        // A project folder laid out like a bare repository (HEAD, objects/, refs/,
        // a config with `core.fsmonitor = <command>`) would otherwise be found
        // and its config run commands as soon as the Git panel reads the status.
        .args(["-c", "safe.bareRepository=explicit"])
        // A repository that came with a downloaded project may name a program
        // as its file-system monitor; Git would run it on every status.
        .args(["-c", "core.fsmonitor=false"])
        .stdin(Stdio::null());
    // Android: sign-ins saved in the app, in Git's credential-store format.
    if let Some(f) = credentials_file() {
        c.arg("-c").arg(format!("credential.helper=store --file \"{}\"", f.display()));
    }
    hide_window(&mut c);
    Ok(c)
}

fn output(root: &Path, args: &[&str]) -> Result<Output> {
    command(root)?.args(args).output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            not_installed()
        } else {
            AppError::new(ErrorSource::Git, "Couldn't start Git").detail(e.to_string())
        }
    })
}

/// Runs git and returns stdout; a non-zero exit becomes an explained error.
fn run(root: &Path, action: &str, args: &[&str]) -> Result<String> {
    let out = output(root, args)?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(explain(action, &String::from_utf8_lossy(&out.stderr), &String::from_utf8_lossy(&out.stdout)))
    }
}

/// Like [`run`], but returns `None` instead of an error.
fn try_run(root: &Path, args: &[&str]) -> Option<String> {
    let out = output(root, args).ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Turns Git's message into: what happened, and how to fix it.
fn explain(action: &str, stderr: &str, stdout: &str) -> AppError {
    let all = format!("{}\n{stdout}", without_progress(stderr));
    let low = all.to_lowercase();
    let detail = tail(all.trim(), 1200);
    let e = |title: &str, hint: &str| AppError::new(ErrorSource::Git, title).detail(detail.clone()).hint(hint);
    if low.contains("please tell me who you are") || low.contains("empty ident") || low.contains("unable to auto-detect email") {
        return e(
            "Git needs your name and email",
            "Enter them in the Git panel. They are stored in your Git settings and written into every commit.",
        );
    }
    if low.contains("authentication failed")
        || low.contains("could not read username")
        || low.contains("could not read password")
        || low.contains("terminal prompts disabled")
        || low.contains("permission denied (publickey")
        || low.contains("invalid username or password")
        || low.contains("the requested url returned error: 403")
        || low.contains("the requested url returned error: 401")
    {
        let host = url_host(&all).unwrap_or_else(|| "the remote".into());
        let title = match action {
            "push" | "pull" => format!("{} was rejected – sign-in failed for {host}", capitalize(action)),
            _ => format!("Sign-in to {host} failed"),
        };
        if low.contains("permission denied (publickey") {
            return e(
                &title,
                "The remote didn't accept your SSH key. Add your public key to your account on the server, or use the https:// URL of the repository instead.",
            );
        }
        // Android: the sign-ins saved in the app are what Git uses.
        if credentials_file().is_some() {
            return e(
                &title,
                "Sign in under Git → “Sign-ins” (GitHub: “Sign in with GitHub”; other servers: your user name and an access token; Overleaf: user name “git” and the Git token from your account settings). If you are signed in, check that the account may access this repository. Then try again.",
            )
            .code(SIGN_IN);
        }
        if action == "clone" {
            return e(
                &title,
                "Check the address first: GitHub and GitLab ask for a sign-in when a repository doesn't exist, too. If it is private, sign in with your username and an access token as the password (GitHub, GitLab and Overleaf don't accept your account password here).",
            )
            .code(SIGN_IN);
        }
        return e(
            &title,
            "Check your username and use an access token as the password (GitHub, GitLab and Overleaf don't accept your account password here), then sign in again.",
        )
        .code(SIGN_IN);
    }
    if low.contains("repository not found") || low.contains("does not appear to be a git repository") || low.contains("returned error: 404")
    {
        if action == "clone" {
            return e(
                "The repository wasn't found",
                "Check the address (copy it from the repository's page, e.g. https://github.com/owner/repo). If the repository is private, your account needs access to it.",
            );
        }
        return e(
            "The remote repository wasn't found",
            "Check the remote URL in the Git panel, and that your account has access to the repository.",
        );
    }
    if low.contains("could not resolve host")
        || low.contains("failed to connect")
        || low.contains("connection timed out")
        || low.contains("network is unreachable")
    {
        return e("Couldn't reach the remote", "Check your internet connection (and VPN/proxy), then try again.");
    }
    if low.contains("[rejected]") || low.contains("non-fast-forward") || low.contains("fetch first") {
        return e("The remote has changes you don't have yet", "Pull first, then push again. “Commit & Push” does this automatically.");
    }
    if low.contains("would be overwritten by merge") || low.contains("commit your changes or stash them") {
        return e("Your uncommitted changes would be overwritten", "Commit your changes first (or use “Commit & Push”), then pull again.");
    }
    if low.contains("nothing to commit") || low.contains("no changes added to commit") {
        return e("Nothing to commit", "All changes are already committed.");
    }
    if low.contains("index.lock") {
        return e(
            "Another Git program is working on this repository",
            "Wait for it to finish (or close it) and try again. If no other Git program is running, delete the file .git/index.lock.",
        );
    }
    if low.contains("refusing to merge unrelated histories") {
        return e("The remote has an unrelated history", "The remote repository was created separately (e.g. with its own README). Merge it once in a terminal with `git pull --allow-unrelated-histories`, or push to a new, empty repository.");
    }
    if low.contains("no configured push destination") || low.contains("no such remote") {
        return e(
            "No remote configured",
            "Add a remote URL in the Git panel (e.g. the URL of a new, empty GitHub repository or your Overleaf Git URL).",
        );
    }
    if low.contains("not a git repository") {
        return e("This project isn't a Git repository", "Use “Set up Git for this project” in the Git panel.");
    }
    if low.contains("you have not concluded your merge") || low.contains("unmerged files") || low.contains("fix conflicts") {
        return e("A merge is waiting for conflict resolution", "Open the files marked as conflicted, keep the right text between the <<<<<<< and >>>>>>> markers, save, then commit. Or abort the merge in the Git panel.");
    }
    AppError::new(ErrorSource::Git, format!("Git couldn't {action}"))
        .detail(detail)
        .hint("See Git's message above. If it doesn't help, the same command in a terminal may tell you more.")
}

/// Host of the first URL in Git's message, e.g. `github.com` from
/// "Authentication failed for 'https://github.com/you/thesis.git/'".
fn url_host(text: &str) -> Option<String> {
    let (_, rest) = text.split_once("://")?;
    let authority = rest.split(['/', '\'', '"', ' ', '\n']).next()?;
    let host = authority.rsplit_once('@').map(|(_, h)| h).unwrap_or(authority);
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// Git's messages without the progress updates it writes over each other
/// (`Receiving objects:  45%\rReceiving objects:  46%\r…`): of each line only
/// its last state stays. Otherwise a download's progress pushes the actual
/// error out of the part that is shown.
fn without_progress(stderr: &str) -> String {
    let lines = stderr.lines().filter_map(|l| l.rsplit('\r').map(str::trim_end).find(|part| !part.trim().is_empty()));
    lines.collect::<Vec<_>>().join("\n")
}

/// How a `git` that failed without a word ended, for the error's detail.
fn ended(status: &Option<std::io::Result<std::process::ExitStatus>>) -> String {
    match status {
        Some(Ok(s)) => {
            #[cfg(unix)]
            if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(s) {
                return format!("(git was ended by signal {signal})");
            }
            match s.code() {
                Some(code) => format!("(git ended with exit code {code})"),
                None => "(git ended abnormally)".into(),
            }
        }
        Some(Err(e)) => format!("(couldn't wait for git: {e})"),
        None => "(the git process was gone)".into(),
    }
}

fn tail(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut start = s.len() - max;
    while !s.is_char_boundary(start) {
        start += 1;
    }
    format!("…{}", &s[start..])
}

// ---------- Status ----------

pub fn version() -> Option<String> {
    let mut c = Command::new(git_bin()?);
    c.arg("--version").stdin(Stdio::null()).stderr(Stdio::null());
    hide_window(&mut c);
    let out = c.output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Path of the project folder inside the repository, e.g. `thesis/` (empty at the root).
fn prefix(root: &Path) -> Result<Option<String>> {
    let out = output(root, &["rev-parse", "--is-inside-work-tree", "--show-prefix"])?;
    if !out.status.success() {
        return Ok(None);
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut lines = text.lines();
    if lines.next() != Some("true") {
        return Ok(None);
    }
    Ok(Some(lines.next().unwrap_or("").trim().to_string()))
}

fn strip(prefix: &str, path: &str) -> String {
    path.strip_prefix(prefix).unwrap_or(path).to_string()
}

pub fn status(root: &Path) -> Result<GitStatus> {
    let Some(git_version) = version() else {
        return Ok(GitStatus::default());
    };
    let mut st = GitStatus { git_version: Some(git_version), ..Default::default() };
    let Some(prefix) = prefix(root)? else {
        return Ok(st);
    };
    st.repo = true;

    let raw = run(
        root,
        "read the status",
        &[
            "status",
            "--porcelain=v2",
            "-z",
            "--branch",
            "--untracked-files=all",
            // Edits inside a submodule can't be committed here (only a moved submodule commit can).
            "--ignore-submodules=dirty",
            "--",
            ".",
            EXCLUDE_BUILD,
        ],
    )?;
    parse_status(&raw, &prefix, &mut st);
    // Git calls a file conflicted until it's staged. Once the user removed the
    // markers by hand and saved, it's resolved: `commit` stages it.
    for c in st.changes.iter_mut().filter(|c| c.kind == ChangeKind::Conflicted && c.deleted_by.is_none()) {
        if project::read_text(root, &c.path).is_ok_and(|t| !has_conflict_markers(&t)) {
            c.kind = ChangeKind::Modified;
        }
    }

    let remotes = try_run(root, &["remote", "-v"]).unwrap_or_default();
    let remotes = parse_remotes(&remotes);
    let remote = st
        .upstream
        .as_deref()
        .and_then(|u| remotes.iter().filter(|(n, _)| u.starts_with(&format!("{n}/"))).max_by_key(|(n, _)| n.len()))
        .or_else(|| remotes.iter().find(|(n, _)| n == "origin"))
        .or_else(|| remotes.first());
    if let Some((name, url)) = remote {
        st.remote = Some(name.clone());
        st.remote_url = Some(url.clone());
    }

    if st.has_commits {
        if let Some(log) = try_run(root, &["log", "-1", "--format=%h%x00%s%x00%ct"]) {
            let mut parts = log.trim_end().splitn(3, '\0');
            if let (Some(h), Some(s), Some(t)) = (parts.next(), parts.next(), parts.next()) {
                st.last_commit = Some(CommitInfo { hash: h.into(), subject: s.into(), time: t.trim().parse().unwrap_or(0) });
            }
        }
    }

    if let Some(p) = try_run(root, &["rev-parse", "--git-path", "MERGE_HEAD"]) {
        st.merging = root.join(p.trim()).is_file();
    }

    st.identity = identity(root);
    Ok(st)
}

fn identity(root: &Path) -> Option<Identity> {
    let cfg = try_run(root, &["config", "--get-regexp", r"^user\.(name|email)$"])?;
    let (mut name, mut email) = (String::new(), String::new());
    for line in cfg.lines() {
        if let Some(v) = line.strip_prefix("user.name ") {
            name = v.trim().into();
        } else if let Some(v) = line.strip_prefix("user.email ") {
            email = v.trim().into();
        }
    }
    (!name.is_empty() && !email.is_empty()).then_some(Identity { name, email })
}

/// `name\turl (fetch)` lines → unique (name, url), in order.
fn parse_remotes(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        // Tab-separated: a local path may contain spaces (`/home/u/My Drive/thesis.git`).
        let Some((name, rest)) = line.split_once('\t') else { continue };
        let url = rest.strip_suffix(" (fetch)").or_else(|| rest.strip_suffix(" (push)")).unwrap_or(rest);
        let (name, url) = (name.trim(), url.trim());
        if !name.is_empty() && !url.is_empty() && !out.iter().any(|(n, _)| n == name) {
            out.push((name.into(), url.into()));
        }
    }
    out
}

/// Parses `git status --porcelain=v2 -z --branch`.
fn parse_status(raw: &str, prefix: &str, st: &mut GitStatus) {
    let mut entries = raw.split('\0').filter(|s| !s.is_empty());
    let mut ab_seen = false;
    while let Some(e) = entries.next() {
        if let Some(h) = e.strip_prefix("# ") {
            if let Some(v) = h.strip_prefix("branch.oid ") {
                st.has_commits = v != "(initial)";
            } else if let Some(v) = h.strip_prefix("branch.head ") {
                st.branch = (v != "(detached)").then(|| v.to_string());
            } else if let Some(v) = h.strip_prefix("branch.upstream ") {
                st.upstream = Some(v.to_string());
            } else if let Some(v) = h.strip_prefix("branch.ab ") {
                ab_seen = true;
                for part in v.split_whitespace() {
                    if let Some(n) = part.strip_prefix('+') {
                        st.ahead = n.parse().unwrap_or(0);
                    } else if let Some(n) = part.strip_prefix('-') {
                        st.behind = n.parse().unwrap_or(0);
                    }
                }
            }
            continue;
        }
        let (tag, rest) = e.split_at(1);
        let rest = rest.trim_start();
        match tag {
            "1" => {
                // XY sub mH mI mW hH hI path
                let f: Vec<&str> = rest.splitn(8, ' ').collect();
                if f.len() == 8 {
                    st.changes.push(GitChange { path: strip(prefix, f[7]), old_path: None, kind: kind_of(f[0]), deleted_by: None });
                }
            }
            "2" => {
                // XY sub mH mI mW hH hI Xscore path \0 origPath
                let f: Vec<&str> = rest.splitn(9, ' ').collect();
                let orig = entries.next();
                if f.len() == 9 {
                    st.changes.push(GitChange {
                        path: strip(prefix, f[8]),
                        old_path: orig.map(|o| strip(prefix, o)),
                        kind: ChangeKind::Renamed,
                        deleted_by: None,
                    });
                }
            }
            "u" => {
                // XY sub m1 m2 m3 mW h1 h2 h3 path
                let f: Vec<&str> = rest.splitn(10, ' ').collect();
                if f.len() == 10 {
                    let deleted_by = match f[0] {
                        "DU" => Some(DeletedBy::You),
                        "UD" => Some(DeletedBy::Remote),
                        "DD" => Some(DeletedBy::Both),
                        _ => None,
                    };
                    st.changes.push(GitChange { path: strip(prefix, f[9]), old_path: None, kind: ChangeKind::Conflicted, deleted_by });
                }
            }
            // Exactly one space after `?`: a file name may start with a space.
            "?" => st.changes.push(GitChange {
                path: strip(prefix, e.strip_prefix("? ").unwrap_or(rest)),
                old_path: None,
                kind: ChangeKind::Untracked,
                deleted_by: None,
            }),
            _ => {}
        }
    }
    // The upstream branch was deleted or renamed on the remote: Git names it
    // but can't compare. Pulling from it fails, so treat it like no upstream
    // (the next push publishes the branch again).
    if st.upstream.is_some() && !ab_seen {
        st.upstream = None;
    }
    // `git rm --cached f` lists `f` twice: deleted from Git, untracked on disk.
    // One entry per path (the panel keys its list by path). Committing stages
    // the file on disk again, so to the user it's a modified file.
    st.changes.sort_by(|a, b| a.path.to_lowercase().cmp(&b.path.to_lowercase()).then_with(|| a.path.cmp(&b.path)));
    st.changes.dedup_by(|later, kept| {
        let same = later.path == kept.path;
        if same && kept.kind != later.kind && kept.kind != ChangeKind::Conflicted {
            kept.kind = ChangeKind::Modified;
        }
        same
    });
}

fn kind_of(xy: &str) -> ChangeKind {
    if xy.contains('D') {
        ChangeKind::Deleted
    } else if xy.starts_with('A') {
        ChangeKind::Added
    } else {
        ChangeKind::Modified
    }
}

// ---------- Diff ----------

/// Unified diff of one file against the last commit (untracked: whole file as added).
pub fn diff(root: &Path, path: &str, old_path: Option<&str>) -> Result<String> {
    project::resolve(root, path)?;
    if let Some(o) = old_path {
        project::resolve(root, o)?;
    }
    let has_head = try_run(root, &["rev-parse", "--verify", "-q", "HEAD"]).is_some();
    let tracked = has_head && try_run(root, &["cat-file", "-e", &format!("HEAD:./{}", old_path.unwrap_or(path))]).is_some();
    let text = if tracked {
        let mut args = vec![LITERAL, "diff", "-M", "HEAD", "--"];
        if let Some(o) = old_path {
            args.push(o);
        }
        args.push(path);
        run(root, "show the changes", &args)?
    } else {
        // Untracked or newly added: compare with nothing. Exit code 1 = "there are differences".
        let out = output(root, &["diff", "--no-index", "--", "/dev/null", path])?;
        if out.status.code().is_some_and(|c| c > 1) {
            return Err(explain("show the changes", &String::from_utf8_lossy(&out.stderr), ""));
        }
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    Ok(if text.len() > MAX_DIFF_BYTES {
        let mut end = MAX_DIFF_BYTES;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}\n… (diff shortened — it is larger than 512 KB)\n", &text[..end])
    } else {
        text
    })
}

/// A file's bytes as of the last commit (`commit: None`), or as a commit left
/// it, or (`before`) as it was in that commit's first parent: for showing
/// images and PDFs before and after a change. Read with `cat-file`, so no
/// textconv or diff driver applies.
pub fn file_bytes(root: &Path, commit: Option<&str>, before: bool, path: &str) -> Result<Vec<u8>> {
    project::resolve(root, path)?;
    let rev = match commit {
        None => "HEAD".to_string(),
        Some(h) => {
            check_hash(h)?;
            if before {
                base_of(root, h)?
            } else {
                h.to_string()
            }
        }
    };
    let spec = format!("{rev}:./{path}");
    let not_found = || AppError::new(ErrorSource::Git, format!("“{path}” isn't in this commit"));
    let size: u64 = try_run(root, &["cat-file", "-s", &spec]).and_then(|s| s.trim().parse().ok()).ok_or_else(not_found)?;
    if size > project::MAX_PREVIEW_BYTES {
        return Err(AppError::new(ErrorSource::Git, format!("“{path}” is too large to preview"))
            .detail(format!("{} MB in this commit", size / (1024 * 1024))));
    }
    let out = output(root, &["cat-file", "blob", &spec])?;
    if !out.status.success() {
        return Err(explain("read the commit", &String::from_utf8_lossy(&out.stderr), ""));
    }
    Ok(out.stdout)
}

// ---------- History ----------

/// Commits per page of the history list.
pub const HISTORY_PAGE: u32 = 50;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    /// Full hash (what the other history calls take).
    pub hash: String,
    pub short: String,
    pub subject: String,
    /// The message without its first line (may be empty).
    pub body: String,
    pub author: String,
    pub email: String,
    /// Unix seconds (author date).
    pub time: i64,
    /// More than one parent: a merge.
    pub merge: bool,
    /// Branches and tags that point here, e.g. `main`, `origin/main`, `tag: v1.0`.
    pub refs: Vec<String>,
    /// The commit is on the current branch but not on its upstream yet.
    pub unpushed: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct HistoryPage {
    pub commits: Vec<LogEntry>,
    /// Older commits follow (load them with a larger `skip`).
    pub more: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CommitFile {
    /// Project-relative path with `/`, after the commit.
    pub path: String,
    /// Path before a rename.
    pub old_path: Option<String>,
    pub kind: ChangeKind,
    /// Changed lines; `None` for a binary file.
    pub additions: Option<u32>,
    pub deletions: Option<u32>,
}

/// A commit id from the UI: hex only, so it can never be read as an option.
fn check_hash(hash: &str) -> Result<()> {
    if (4..=64).contains(&hash.len()) && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err(AppError::new(ErrorSource::Git, "Not a commit id").detail(hash.to_string()))
    }
}

/// The commits that changed the project folder (or, with `path`, one file —
/// followed across renames), newest first.
pub fn log(root: &Path, path: Option<&str>, skip: u32, limit: u32) -> Result<HistoryPage> {
    if prefix(root)?.is_none() {
        return Err(explain("show the history", "not a git repository", ""));
    }
    if try_run(root, &["rev-parse", "--verify", "-q", "HEAD"]).is_none() {
        return Ok(HistoryPage::default());
    }
    if let Some(p) = path {
        project::resolve(root, p)?;
    }
    let limit = limit.clamp(1, 500);
    let (n, skip_arg) = (format!("-n{}", limit + 1), format!("--skip={skip}"));
    let mut args = vec![
        LITERAL,
        "log",
        "--no-show-signature",
        "--decorate=short",
        "--format=%H%x00%h%x00%P%x00%an%x00%ae%x00%at%x00%D%x00%s%x00%b%x1e",
        &n,
        &skip_arg,
        "HEAD",
    ];
    match path {
        Some(p) => args.extend(["--follow", "--", p]),
        None => args.extend(["--", "."]),
    }
    let text = run(root, "show the history", &args)?;
    let mut commits = parse_log(&text);
    let more = commits.len() > limit as usize;
    commits.truncate(limit as usize);
    // Outgoing commits, as the panel's ↑ count shows them.
    if let Some(out) = try_run(root, &["rev-list", "@{upstream}..HEAD"]) {
        let ahead: std::collections::HashSet<&str> = out.lines().map(str::trim).collect();
        for c in &mut commits {
            c.unpushed = ahead.contains(c.hash.as_str());
        }
    }
    Ok(HistoryPage { commits, more })
}

fn parse_log(text: &str) -> Vec<LogEntry> {
    text.split('\x1e')
        .filter_map(|rec| {
            let rec = rec.trim_start_matches('\n');
            if rec.trim().is_empty() {
                return None;
            }
            let f: Vec<&str> = rec.splitn(9, '\0').collect();
            if f.len() < 9 {
                return None;
            }
            Some(LogEntry {
                hash: f[0].into(),
                short: f[1].into(),
                merge: f[2].split_whitespace().count() > 1,
                author: f[3].into(),
                email: f[4].into(),
                time: f[5].trim().parse().unwrap_or(0),
                refs: f[6]
                    .split(", ")
                    .map(|r| r.trim().trim_start_matches("HEAD -> ").to_string())
                    .filter(|r| !r.is_empty() && r != "HEAD")
                    .collect(),
                subject: f[7].into(),
                body: f[8].trim_end().into(),
                unpushed: false,
            })
        })
        .collect()
}

/// What a commit is compared with: its first parent, or the empty tree for
/// the first commit.
fn base_of(root: &Path, hash: &str) -> Result<String> {
    if let Some(p) = try_run(root, &["rev-parse", "--verify", "-q", &format!("{hash}^1")]) {
        return Ok(p.trim().to_string());
    }
    // `hash^{commit}` must exist, else the id is wrong rather than a root commit.
    run(root, "find the commit", &["rev-parse", "--verify", "-q", &format!("{hash}^{{commit}}")])?;
    // The empty tree's id depends on the repository's hash algorithm.
    Ok(run(root, "find the commit", &["hash-object", "-t", "tree", "--stdin"])?.trim().to_string())
}

/// The files a commit changed in the project folder (merges: against their first parent).
pub fn commit_files(root: &Path, hash: &str) -> Result<Vec<CommitFile>> {
    check_hash(hash)?;
    let base = base_of(root, hash)?;
    let names = run(root, "show the commit", &["diff-tree", "-r", "-M", "-z", "--name-status", "--relative", &base, hash, "--", "."])?;
    let mut files = parse_name_status(&names);
    let nums = run(root, "show the commit", &["diff-tree", "-r", "-M", "-z", "--numstat", "--relative", &base, hash, "--", "."])?;
    for (path, add, del) in parse_numstat(&nums) {
        if let Some(f) = files.iter_mut().find(|f| f.path == path) {
            f.additions = add;
            f.deletions = del;
        }
    }
    files.sort_by_key(|f| f.path.to_lowercase());
    Ok(files)
}

/// `-z --name-status`: `M\0path\0`, `R100\0old\0new\0`.
fn parse_name_status(raw: &str) -> Vec<CommitFile> {
    let mut out = Vec::new();
    let mut it = raw.split('\0').filter(|s| !s.is_empty());
    while let Some(status) = it.next() {
        let renamed = status.starts_with('R') || status.starts_with('C');
        let (old_path, path) = if renamed {
            let old = it.next().map(str::to_string);
            (old, it.next())
        } else {
            (None, it.next())
        };
        let Some(path) = path else { break };
        let kind = match status.as_bytes()[0] {
            b'A' | b'C' => ChangeKind::Added,
            b'D' => ChangeKind::Deleted,
            b'R' => ChangeKind::Renamed,
            _ => ChangeKind::Modified,
        };
        let old_path = if status.starts_with('R') { old_path } else { None };
        out.push(CommitFile { path: path.to_string(), old_path, kind, additions: Some(0), deletions: Some(0) });
    }
    out
}

/// `-z --numstat`: `3\t1\tpath\0`, renames `3\t1\t\0old\0new\0`, binary `-\t-\t…`.
fn parse_numstat(raw: &str) -> Vec<(String, Option<u32>, Option<u32>)> {
    let mut out = Vec::new();
    let mut it = raw.split('\0');
    while let Some(entry) = it.next() {
        let mut cols = entry.splitn(3, '\t');
        let (Some(a), Some(d), Some(p)) = (cols.next(), cols.next(), cols.next()) else { continue };
        let path = if p.is_empty() {
            let _old = it.next();
            match it.next() {
                Some(new) => new.to_string(),
                None => break,
            }
        } else {
            p.to_string()
        };
        out.push((path, a.parse().ok(), d.parse().ok()));
    }
    out
}

/// Unified diff of one file in a commit (against its first parent).
pub fn commit_diff(root: &Path, hash: &str, path: &str, old_path: Option<&str>) -> Result<String> {
    check_hash(hash)?;
    let base = base_of(root, hash)?;
    let mut args = vec![LITERAL, "diff", "-M", &base, hash, "--"];
    if let Some(o) = old_path {
        args.push(o);
    }
    args.push(path);
    let text = run(root, "show the changes", &args)?;
    Ok(shorten_diff(text))
}

fn shorten_diff(text: String) -> String {
    if text.len() <= MAX_DIFF_BYTES {
        return text;
    }
    let mut end = MAX_DIFF_BYTES;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n… (diff shortened — it is larger than 512 KB)\n", &text[..end])
}

// ---------- Commit message suggestion ----------

/// Largest file whose text is compared for the commit message suggestion.
const MAX_SUGGEST_BYTES: u64 = 2 * 1024 * 1024;

/// A short, rule-based commit message from what changed, e.g.
/// "Add section “Results”, revise “Methods”, cite smith2021" (see `changes.rs`).
pub fn suggest_message(root: &Path) -> Result<String> {
    let st = status(root)?;
    if !st.has_commits {
        return Ok("Initial commit".into());
    }
    let files: Vec<changes::FileChange> = st
        .changes
        .iter()
        .filter(|c| c.kind != ChangeKind::Conflicted)
        .map(|c| {
            let read = changes::wants_text(&c.path) && matches!(c.kind, ChangeKind::Modified | ChangeKind::Renamed);
            let old = read.then(|| head_text(root, c.old_path.as_deref().unwrap_or(&c.path))).flatten();
            let new = read.then(|| work_text(root, &c.path)).flatten();
            changes::FileChange { path: c.path.clone(), old_path: c.old_path.clone(), kind: c.kind, old, new }
        })
        .collect();
    if files.is_empty() {
        return Ok(if st.merging { "Merge remote changes".into() } else { String::new() });
    }
    Ok(changes::message(&changes::analyse(&files)))
}

/// A file's text in the last commit (path relative to the project); `None` if too large.
fn head_text(root: &Path, path: &str) -> Option<String> {
    let spec = format!("HEAD:./{path}");
    let size: u64 = try_run(root, &["cat-file", "-s", &spec])?.trim().parse().ok()?;
    if size > MAX_SUGGEST_BYTES {
        return None;
    }
    let out = output(root, &["show", &spec]).ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"))
}

/// A file's text on disk; `None` if too large or not text.
fn work_text(root: &Path, path: &str) -> Option<String> {
    let small = std::fs::metadata(root.join(path)).is_ok_and(|m| m.len() <= MAX_SUGGEST_BYTES);
    small.then(|| project::read_text(root, path).ok()).flatten().map(|t| t.replace("\r\n", "\n"))
}

// ---------- Actions ----------

/// `git init`, branch `main` (unless the user configured a default), and a
/// `.gitignore` that keeps build output out of the repository.
pub fn init(root: &Path) -> Result<()> {
    if prefix(root)?.is_some() {
        return Err(AppError::new(ErrorSource::Git, "This project is already in a Git repository"));
    }
    run(root, "set up the repository", &["init"])?;
    if try_run(root, &["config", "--get", "init.defaultBranch"]).is_none() {
        run(root, "name the branch", &["symbolic-ref", "HEAD", "refs/heads/main"])?;
    }
    let gi = root.join(".gitignore");
    let wanted = super::templates::gitignore();
    let entry = wanted.trim();
    match std::fs::read_to_string(&gi) {
        Ok(existing) => {
            if !existing.lines().any(|l| matches!(l.trim(), e if e == entry || e == format!("/{entry}") || e == format!("{BUILD_DIR}/"))) {
                let sep = if existing.is_empty() || existing.ends_with('\n') { "" } else { "\n" };
                project::write_text(root, ".gitignore", &format!("{existing}{sep}{wanted}"))?;
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => project::write_text(root, ".gitignore", &wanted)?,
        Err(e) => return Err(AppError::io("read", &gi, e)),
    }
    Ok(())
}

/// Commits every change in the project folder; returns the new commit.
pub fn commit(root: &Path, message: &str) -> Result<CommitInfo> {
    let message = message.trim();
    if message.is_empty() {
        return Err(AppError::new(ErrorSource::Git, "The commit message is empty").hint("Describe in a few words what you changed."));
    }
    let prefix = prefix(root)?.ok_or_else(|| explain("commit", "not a git repository", ""))?;
    // Excluding a path that is already ignored makes `git add` fail, so only
    // exclude the build output when the repository doesn't ignore it itself.
    let ignored = try_run(root, &["check-ignore", "-q", ".kerntex/out/"]).is_some();
    let mut add = vec!["add", "-A", "--", "."];
    if !ignored {
        add.push(EXCLUDE_BUILD);
    }
    run(root, "stage the changes", &add)?;
    let merging = try_run(root, &["rev-parse", "--git-path", "MERGE_HEAD"]).is_some_and(|p| root.join(p.trim()).is_file());
    let mut args = vec!["commit", "-m", message];
    // In a subfolder of a larger repository, commit only the project folder.
    // (Not possible while a merge is in progress: Git commits it as a whole.)
    if !prefix.is_empty() && !merging {
        // `commit -- .` takes files as they are on disk, so leave out build output
        // even if it was committed once.
        args.extend(["--", ".", EXCLUDE_BUILD]);
    }
    run(root, "commit", &args)?;
    let log = run(root, "read the new commit", &["log", "-1", "--format=%h%x00%s%x00%ct"])?;
    let mut parts = log.trim_end().splitn(3, '\0');
    Ok(CommitInfo {
        hash: parts.next().unwrap_or("").into(),
        subject: parts.next().unwrap_or("").into(),
        time: parts.next().and_then(|t| t.trim().parse().ok()).unwrap_or(0),
    })
}

/// Fetches and merges the upstream branch. Conflicts are reported, not an error.
///
/// `ask` shows a sign-in prompt if no credential helper has the password.
pub fn pull(root: &Path, cancel: &GitCancel, progress: impl FnMut(GitProgress), ask: &Ask) -> Result<PullResult> {
    let st = status(root)?;
    if !st.repo {
        return Err(explain("pull", "not a git repository", ""));
    }
    if st.upstream.is_none() {
        return Err(AppError::new(ErrorSource::Git, "Nothing to pull from yet").hint(if st.remote.is_some() {
            "This branch isn't on the remote yet. Push once; afterwards pull works."
        } else {
            "Add a remote URL in the Git panel first."
        }));
    }
    let before = try_run(root, &["rev-parse", "HEAD"]);
    let res = run_network(root, "pull", &["pull", "--no-rebase", "--no-edit", "--progress"], cancel, progress, ask);
    let after = try_run(root, &["rev-parse", "HEAD"]);
    let conflicts: Vec<String> = status(root)?.changes.into_iter().filter(|c| c.kind == ChangeKind::Conflicted).map(|c| c.path).collect();
    match res {
        Ok(()) => Ok(PullResult { updated: before != after, conflicts }),
        // A merge that stopped on conflicts: not a failure, the UI guides through it.
        Err(_) if !conflicts.is_empty() => Ok(PullResult { updated: true, conflicts }),
        Err(e) => Err(e),
    }
}

/// Pushes the current branch; the first push sets the upstream.
///
/// `ask` shows a sign-in prompt if no credential helper has the password.
pub fn push(root: &Path, cancel: &GitCancel, progress: impl FnMut(GitProgress), ask: &Ask) -> Result<()> {
    let st = status(root)?;
    if !st.repo {
        return Err(explain("push", "not a git repository", ""));
    }
    if !st.has_commits {
        return Err(AppError::new(ErrorSource::Git, "Nothing to push yet").hint("Make a first commit, then push."));
    }
    let Some(remote) = st.remote.clone() else {
        return Err(explain("push", "no configured push destination", ""));
    };
    if st.branch.is_none() {
        return Err(AppError::new(ErrorSource::Git, "No branch is checked out")
            .hint("The repository is in “detached HEAD” state. Check out a branch in a terminal (`git switch main`), then push."));
    }
    if let Some(upstream) = &st.upstream {
        // Name the target: plain `git push` refuses when the upstream has another
        // name (`thesis` tracking `origin/main`), while pull merges from it.
        let target = upstream.strip_prefix(&format!("{remote}/")).map(|b| format!("HEAD:refs/heads/{b}"));
        match &target {
            Some(t) => run_network(root, "push", &["push", "--progress", &remote, t], cancel, progress, ask),
            None => run_network(root, "push", &["push", "--progress"], cancel, progress, ask),
        }
    } else {
        run_network(root, "push", &["push", "--progress", "--set-upstream", &remote, "HEAD"], cancel, progress, ask)
    }
}

/// Adds `origin` (or changes its URL).
pub fn set_remote(root: &Path, url: &str) -> Result<()> {
    let url = url.trim();
    if url.is_empty() || url.contains(char::is_whitespace) || url.starts_with('-') {
        return Err(AppError::new(ErrorSource::Git, "That doesn't look like a repository URL")
            .hint("Paste the URL of the remote repository, e.g. https://github.com/you/thesis.git or https://git.overleaf.com/…"));
    }
    let remotes = parse_remotes(&try_run(root, &["remote", "-v"]).unwrap_or_default());
    if remotes.iter().any(|(n, _)| n == "origin") {
        run(root, "change the remote URL", &["remote", "set-url", "origin", url])?;
    } else {
        run(root, "add the remote", &["remote", "add", "origin", url])?;
    }
    Ok(())
}

/// Stores name and email in the user's global Git configuration.
pub fn set_identity(root: &Path, name: &str, email: &str) -> Result<()> {
    let (name, email) = (name.trim(), email.trim());
    if name.is_empty() || !email.contains('@') || email.contains(char::is_whitespace) {
        return Err(AppError::new(ErrorSource::Git, "Name and email are needed").hint("Enter your name and a valid email address."));
    }
    run(root, "save your name", &["config", "--global", "user.name", name])?;
    run(root, "save your email", &["config", "--global", "user.email", email])?;
    Ok(())
}

pub fn abort_merge(root: &Path) -> Result<()> {
    run(root, "abort the merge", &["merge", "--abort"]).map(|_| ())
}

/// A line Git writes around a conflict: `<<<<<<< HEAD`, `=======`, `>>>>>>> origin/main`.
fn has_conflict_markers(text: &str) -> bool {
    let mut open = false;
    for line in text.lines() {
        if line.starts_with("<<<<<<<") {
            open = true;
        } else if open && line.starts_with(">>>>>>>") {
            return true;
        }
    }
    false
}

/// How the user settled a conflicted file.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Resolution {
    /// The file with every conflicting spot settled, written as given.
    Text {
        content: String,
    },
    /// The whole file as the local branch has it (also for binary files).
    Mine,
    /// The whole file as the branch pulled in has it.
    Theirs,
    /// The file as it is on disk now: Git never sees text from the UI, so a
    /// slow or failed read can't empty it.
    AsIs,
    Delete,
}

/// Settles one conflicted file as `how` says and marks the conflict as
/// resolved (stages it).
pub fn resolve_conflict(root: &Path, path: &str, how: &Resolution) -> Result<()> {
    let abs = project::resolve(root, path)?;
    match how {
        Resolution::Text { content } => project::write_text(root, path, content)?,
        Resolution::Mine => run(root, "keep your version", &[LITERAL, "checkout", "--ours", "--", path]).map(|_| ())?,
        Resolution::Theirs => run(root, "keep the remote's version", &[LITERAL, "checkout", "--theirs", "--", path]).map(|_| ())?,
        Resolution::AsIs if !abs.exists() => {
            return Err(AppError::new(ErrorSource::Git, format!("“{path}” isn't there anymore"))
                .hint("Delete it to resolve the conflict, or restore the file first."))
        }
        Resolution::AsIs => {}
        Resolution::Delete if abs.exists() => std::fs::remove_file(&abs).map_err(|e| AppError::io("delete", &abs, e))?,
        Resolution::Delete => {}
    }
    run(root, "mark the conflict as resolved", &[LITERAL, "add", "-A", "--", path]).map(|_| ())
}

// ---------- Discarding changes ----------

/// Throws away the uncommitted changes of one file: it goes back to how the
/// last commit has it (a deleted file comes back). A file the last commit
/// doesn't have (new, or the new name of a renamed one) moves to the trash,
/// so nothing is lost for good.
pub fn discard(root: &Path, path: &str, old_path: Option<&str>) -> Result<()> {
    project::resolve(root, path)?;
    if let Some(o) = old_path {
        project::resolve(root, o)?;
    }
    let has_head = try_run(root, &["rev-parse", "--verify", "-q", "HEAD"]).is_some();
    let mut paths = Vec::new();
    if let Some(o) = old_path.filter(|o| *o != path) {
        paths.push(o);
    }
    paths.push(path);
    for p in paths {
        let abs = project::resolve(root, p)?;
        // A file in the last commit. A folder of that name there doesn't count:
        // then `p` is a new file that took the folder's place.
        let committed = has_head && try_run(root, &["cat-file", "-t", &format!("HEAD:./{p}")]).is_some_and(|t| t.trim() == "blob");
        if committed {
            // A folder took the file's place: Git would delete what is in it.
            if abs.is_dir() {
                project::trash(root, p)?;
            }
            // Index and file both back to the commit's version.
            run(root, "discard the changes", &[LITERAL, "checkout", "HEAD", "--", p])?;
        } else {
            // Staged as new (git add): unstage first, so Git doesn't keep it.
            // `-f`: Git refuses otherwise when the file was edited again after staging.
            if abs.is_file() || !abs.exists() {
                run(root, "discard the changes", &[LITERAL, "rm", "--cached", "-f", "-q", "--ignore-unmatch", "--", p])?;
            }
            if abs.exists() {
                project::trash(root, p)?;
            }
        }
    }
    Ok(())
}

// ---------- Checking the remote ----------

/// How long a background check may take before it gives up.
const QUIET_FETCH_TIMEOUT: Duration = Duration::from_secs(60);

/// Asks the remote what's new (`git fetch`) without touching any file, then
/// returns the status: `behind` counts the commits a pull would bring.
///
/// `ask` = `None` is the background check. It never asks for a sign-in — no
/// KernTeX prompt, no Credential Manager window, no SSH passphrase — and gives
/// up after a minute; without a saved sign-in it fails with [`SIGN_IN`]. With
/// `ask` it works like pull: progress, cancel, sign-in prompts.
pub fn fetch(root: &Path, cancel: &GitCancel, progress: impl FnMut(GitProgress), ask: Option<&Ask>) -> Result<GitStatus> {
    let st = status(root)?;
    // Without an upstream there's nothing to compare with.
    if !st.repo || st.upstream.is_none() {
        return Ok(st);
    }
    match ask {
        Some(ask) => run_network(root, "fetch", &["fetch", "--progress"], cancel, progress, ask)?,
        None => quiet_fetch(root)?,
    }
    status(root)
}

fn quiet_fetch(root: &Path) -> Result<()> {
    let mut c = command(root)?;
    // Every way Git or a helper could ask the user is switched off.
    c.env("GCM_INTERACTIVE", "never").env_remove("GIT_ASKPASS").env_remove("SSH_ASKPASS").env("SSH_ASKPASS_REQUIRE", "never");
    let own_ssh = std::env::var_os("GIT_SSH_COMMAND").is_some()
        || std::env::var_os("GIT_SSH").is_some()
        || try_run(root, &["config", "--get", "core.sshCommand"]).is_some();
    if !own_ssh {
        c.env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes");
    }
    c.args([
        "-c",
        "credential.interactive=never",
        "-c",
        "core.askPass=",
        "-c",
        "gc.auto=0",
        "-c",
        "maintenance.auto=false",
        "fetch",
        "--quiet",
    ])
    .stdout(Stdio::null())
    .stderr(Stdio::piped());
    let mut child = c.spawn().map_err(|e| AppError::new(ErrorSource::Git, "Couldn't start Git").detail(e.to_string()))?;
    let mut stderr = child.stderr.take().unwrap();
    let t_err = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        s
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if start.elapsed() < QUIET_FETCH_TIMEOUT => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                kill_tree(&mut child);
                let _ = child.wait();
                break None;
            }
        }
    };
    let err = t_err.join().unwrap_or_default();
    match status {
        Some(s) if s.success() => Ok(()),
        Some(_) => Err(explain("fetch", &err, "")),
        None => Err(AppError::new(ErrorSource::Git, "Couldn't reach the remote")
            .hint("Checking for new changes took longer than a minute. Check your internet connection; KernTeX tries again later.")),
    }
}

// ---------- Clone ----------

/// Folder name Git would pick for a clone of `url`: last path segment without `.git`.
pub fn clone_dir_name(url: &str) -> Option<String> {
    let trimmed = url.trim().trim_end_matches('/');
    // URLs, scp-style `host:path` and local paths (Windows too).
    let last = trimmed.rsplit(['/', ':', '\\']).next()?;
    let name = last.strip_suffix(".git").unwrap_or(last);
    let ok = !name.is_empty() && name != "." && name != ".." && !name.contains('\0');
    ok.then(|| name.to_string())
}

/// Clones `url` into a new folder under `parent`; returns the new project folder.
pub fn clone(parent: &Path, url: &str, cancel: &GitCancel, progress: impl FnMut(GitProgress), ask: &Ask) -> Result<PathBuf> {
    let url = url.trim();
    if url.is_empty() || url.contains(char::is_whitespace) || url.starts_with('-') {
        return Err(AppError::new(ErrorSource::Git, "That doesn't look like a repository URL")
            .hint("Paste the URL of the repository, e.g. https://github.com/you/thesis.git or https://git.overleaf.com/…"));
    }
    let name = clone_dir_name(url).ok_or_else(|| {
        AppError::new(ErrorSource::Git, "Couldn't tell the repository's name from the URL")
            .hint("Use the full URL, ending in the repository name.")
    })?;
    std::fs::create_dir_all(parent).map_err(|e| AppError::io("create", parent, e))?;
    let dest = parent.join(&name);
    if dest.exists() {
        return Err(AppError::new(ErrorSource::Git, format!("A project named “{name}” already exists"))
            .hint("Open it from the start screen, or rename it first and clone again."));
    }
    let res = run_network(parent, "clone", &["clone", "--progress", "--", url, &name], cancel, progress, ask);
    if let Err(e) = res {
        // Don't leave a half-cloned folder behind.
        let _ = std::fs::remove_dir_all(&dest);
        return Err(e);
    }
    Ok(dest)
}

// ---------- Saved sign-ins (Android) ----------

/// Git's credential-store file, when the app manages sign-ins itself
/// (Android, where there is no credential manager).
pub fn credentials_file() -> Option<PathBuf> {
    std::env::var_os("KERNTEX_GIT_CREDENTIALS").map(PathBuf::from)
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GitLogin {
    pub host: String,
    pub username: String,
}

fn pct_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn pct_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `https://user:token@host` lines → (host, user, line).
fn parse_store(text: &str) -> Vec<(String, String, String)> {
    text.lines()
        .filter_map(|l| {
            let rest = l.trim().strip_prefix("https://")?;
            let (cred, host) = rest.rsplit_once('@')?;
            let user = cred.split(':').next().unwrap_or("");
            Some((host.trim_end_matches('/').to_lowercase(), pct_decode(user), l.trim().to_string()))
        })
        .collect()
}

/// Host part of a URL or a bare host name, lower-case, e.g. `github.com`.
pub fn login_host(input: &str) -> Option<String> {
    let s = input.trim();
    let s = s.strip_prefix("https://").or_else(|| s.strip_prefix("http://")).unwrap_or(s);
    let s = s.rsplit_once('@').map(|(_, h)| h).unwrap_or(s);
    let host = s.split('/').next()?.trim().to_lowercase();
    let ok = !host.is_empty() && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'));
    ok.then_some(host)
}

pub fn logins(file: &Path) -> Vec<GitLogin> {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    parse_store(&text).into_iter().map(|(host, username, _)| GitLogin { host, username }).collect()
}

/// Saves (or replaces) the sign-in for `host`. The token is only ever written
/// to the app's private credential file, never returned to the UI.
pub fn save_login(file: &Path, host: &str, username: &str, token: &str) -> Result<GitLogin> {
    let host = login_host(host).ok_or_else(|| {
        AppError::new(ErrorSource::Git, "That doesn't look like a server name")
            .hint("Enter e.g. github.com, gitlab.com or git.overleaf.com.")
    })?;
    let (username, token) = (username.trim(), token.trim());
    if username.is_empty() || token.is_empty() {
        return Err(AppError::new(ErrorSource::Git, "User name and token are needed")
            .hint("GitHub: your user name and a personal access token. Overleaf: user name “git” and your Git token."));
    }
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let mut lines: Vec<String> = parse_store(&text).into_iter().filter(|(h, _, _)| *h != host).map(|(_, _, l)| l).collect();
    lines.push(format!("https://{}:{}@{host}", pct_encode(username), pct_encode(token)));
    write_store(file, &lines)?;
    Ok(GitLogin { host, username: username.to_string() })
}

pub fn remove_login(file: &Path, host: &str) -> Result<()> {
    let host = host.trim().to_lowercase();
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let lines: Vec<String> = parse_store(&text).into_iter().filter(|(h, _, _)| *h != host).map(|(_, _, l)| l).collect();
    write_store(file, &lines)
}

fn write_store(file: &Path, lines: &[String]) -> Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| AppError::io("create", dir, e))?;
    }
    let mut body = lines.join("\n");
    if !body.is_empty() {
        body.push('\n');
    }
    let tmp = file.with_extension("tmp");
    // Readable by this user only from the first byte (not chmod after writing).
    let _ = std::fs::remove_file(&tmp);
    {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut f = options.open(&tmp).map_err(|e| AppError::io("save", &tmp, e))?;
        std::io::Write::write_all(&mut f, body.as_bytes()).map_err(|e| AppError::io("save", &tmp, e))?;
    }
    std::fs::rename(&tmp, file).map_err(|e| AppError::io("save", file, e))
}

/// Runs a pull/push with progress lines, cancellation and sign-in prompts.
fn run_network(root: &Path, op: &str, args: &[&str], cancel: &GitCancel, mut progress: impl FnMut(GitProgress), ask: &Ask) -> Result<()> {
    let session: Arc<Mutex<SignIn>> = Arc::default();
    // Without the prompt server Git simply can't ask; it then fails with a
    // sign-in error, which is explained as usual.
    let askpass = start_askpass(root, &session, ask.clone());
    let mut c = command(root)?;
    if let Some((server, helper)) = &askpass {
        c.envs(server.env(helper));
    }
    // Android: Git's own record of the run (commands started, how each ended,
    // errors). It explains a failure for which Git printed nothing.
    let trace = credentials_file().map(|f| f.with_file_name("git-trace.log"));
    if let Some(t) = &trace {
        let _ = std::fs::remove_file(t);
        c.env("GIT_TRACE2", t).env("GIT_TRACE2_BRIEF", "1");
    }
    c.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    let (mut stdout, mut stderr) = {
        let mut slot = cancel.child.lock().unwrap_or_else(|e| e.into_inner());
        cancel.canceled.store(false, Ordering::SeqCst);
        let mut child = c.spawn().map_err(|e| AppError::new(ErrorSource::Git, "Couldn't start Git").detail(e.to_string()))?;
        let io = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
        *slot = Some(child);
        io
    };
    let t_out = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stdout.read_to_string(&mut s);
        s
    });
    // Git rewrites progress lines with \r; report each update.
    let mut err_all = Vec::new();
    let mut line = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let n = match stderr.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            // A signal arrived; Git's message isn't complete yet.
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        for &b in &buf[..n] {
            err_all.push(b);
            if b == b'\r' || b == b'\n' {
                let l = String::from_utf8_lossy(&line).trim().to_string();
                if !l.is_empty() {
                    progress(GitProgress { op: op.into(), line: l.trim_start_matches("remote: ").to_string() });
                }
                line.clear();
            } else {
                line.push(b);
            }
        }
    }
    let out = t_out.join().unwrap_or_default();
    let status = cancel.child.lock().unwrap_or_else(|e| e.into_inner()).take().map(|mut ch| ch.wait());
    drop(askpass);
    let sign_in = std::mem::take(&mut *session.lock().unwrap_or_else(|e| e.into_inner()));
    if cancel.canceled.swap(false, Ordering::SeqCst) {
        return Err(
            AppError::new(ErrorSource::Git, format!("{} canceled", capitalize(op))).hint("Nothing was lost. Try again whenever you like.")
        );
    }
    match status {
        Some(Ok(s)) if s.success() => {
            settle_credentials(root, &sign_in);
            Ok(())
        }
        _ => Err(sign_in.error(op).unwrap_or_else(|| {
            let stderr = String::from_utf8_lossy(&err_all);
            let mut e = explain(op, &format!("{stderr}\n{}", ended(&status)), &out);
            // Git gave no reason: add what its trace says about the end of the run.
            let silent = !stderr.contains("fatal:") && !stderr.contains("error:");
            if let Some(t) = trace.as_ref().filter(|_| silent).and_then(|t| std::fs::read_to_string(t).ok()) {
                e.detail = Some(format!("{}\n\nGit trace:\n{}", e.detail.take().unwrap_or_default(), tail(t.trim(), 2500)));
            }
            e
        })),
    }
}

// ---------- Sign-in (GIT_ASKPASS) ----------

/// Program Git runs as `GIT_ASKPASS`: KernTeX's own executable (see
/// `main.rs`). Tests point it at the built app with [`set_askpass_helper`].
static ASKPASS_HELPER: OnceLock<PathBuf> = OnceLock::new();

/// Overrides the askpass program (for tests that run the real helper).
#[doc(hidden)]
pub fn set_askpass_helper(path: PathBuf) {
    let _ = ASKPASS_HELPER.set(path);
}

fn askpass_helper() -> Option<PathBuf> {
    if let Some(p) = ASKPASS_HELPER.get() {
        return Some(p.clone());
    }
    // A unit-test binary isn't KernTeX: Git must not run it. On Android the
    // app runs inside app_process, which Git can't start as a helper; sign-ins
    // come from the app's credential store there (see `credentials_file`).
    if cfg!(test) || cfg!(target_os = "android") {
        return None;
    }
    std::env::current_exe().ok()
}

/// What happened in the prompts of one pull/push. The password lives here
/// only until the operation is over.
#[derive(Default)]
struct SignIn {
    target: Option<Target>,
    username: Option<String>,
    password: Option<String>,
    remember: bool,
    /// Looked up at the first password prompt.
    store: Option<Option<CredentialStore>>,
    canceled: bool,
    timed_out: bool,
}

impl SignIn {
    /// The user canceled or didn't answer: say so instead of Git's message.
    fn error(&self, op: &str) -> Option<AppError> {
        let host = self.target.as_ref().map(|t| t.host.as_str()).unwrap_or("the remote");
        let e = if self.canceled {
            AppError::new(ErrorSource::Git, format!("{} stopped – sign-in to {host} was canceled", capitalize(op)))
                .hint("Nothing was changed. Try again when you have your username and password or access token at hand.")
        } else if self.timed_out {
            AppError::new(ErrorSource::Git, format!("{} stopped – sign-in to {host} timed out", capitalize(op))).hint(format!(
                "Git waited {} minutes for the sign-in. Nothing was changed; try again.",
                askpass::PROMPT_TIMEOUT.as_secs() / 60
            ))
        } else {
            return None;
        };
        Some(e.code(SIGN_IN))
    }
}

/// A credential helper that can save the sign-in.
#[derive(Debug, Clone)]
struct CredentialStore {
    /// Value for `credential.helper`, e.g. `manager`.
    helper: String,
    option: RememberOption,
}

fn start_askpass(root: &Path, session: &Arc<Mutex<SignIn>>, ask: Ask) -> Option<(askpass::Server, PathBuf)> {
    let helper = askpass_helper()?;
    let (root, session) = (root.to_path_buf(), session.clone());
    let server = askpass::Server::start(move |text| {
        let (kind, target) = askpass::parse_prompt(text);
        let mut prompt = Prompt {
            id: 0,
            kind,
            text: text.trim().to_string(),
            host: target.as_ref().map(|t| t.host.clone()),
            url: target.as_ref().map(Target::url),
            username: None,
            help: target.as_ref().and_then(|t| askpass::token_help(&t.host)),
            remember: None,
        };
        {
            let mut s = session.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(t) = &target {
                if s.target.as_ref().is_some_and(|old| old.host != t.host || old.protocol != t.protocol) {
                    // Another host (e.g. a submodule): start over.
                    *s = SignIn { canceled: s.canceled, timed_out: s.timed_out, ..SignIn::default() };
                }
                s.target = Some(t.clone());
            }
            if kind == PromptKind::Password {
                prompt.username = target.as_ref().and_then(|t| t.username.clone()).or_else(|| s.username.clone());
                if let Some(t) = &target {
                    let store = s.store.get_or_insert_with(|| credential_store(&root, t));
                    prompt.remember = store.as_ref().map(|c| c.option.clone());
                }
            }
        }
        // Wait for the user without holding the lock.
        let outcome = ask(prompt);
        let mut s = session.lock().unwrap_or_else(|e| e.into_inner());
        match outcome {
            Outcome::Answered(a) => {
                match kind {
                    PromptKind::Username => s.username = Some(a.value.clone()),
                    PromptKind::Password => {
                        if s.username.is_none() {
                            s.username = target.as_ref().and_then(|t| t.username.clone());
                        }
                        s.password = Some(a.value.clone());
                        s.remember = a.remember;
                    }
                    PromptKind::Other => {}
                }
                Some(a.value)
            }
            Outcome::Canceled => {
                s.canceled = true;
                None
            }
            Outcome::TimedOut => {
                s.timed_out = true;
                None
            }
        }
    })
    .ok()?;
    Some((server, helper))
}

/// The credential helper Git uses for `target`, or else a secure one that is
/// installed but not set up.
fn credential_store(root: &Path, target: &Target) -> Option<CredentialStore> {
    let configured = try_run(root, &["config", "--get-urlmatch", "credential.helper", &target.config_url()])
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if let Some(helper) = configured {
        let name = helper_name(&helper);
        return Some(CredentialStore {
            option: RememberOption { label: helper_label(&name), configured: true, plain_text: name == "store" },
            helper,
        });
    }
    let name = installed_helper(root)?;
    Some(CredentialStore {
        helper: name.into(),
        option: RememberOption { label: helper_label(name), configured: false, plain_text: false },
    })
}

/// `manager` from `manager`, `/usr/lib/git-core/git-credential-libsecret`,
/// `C:/Program Files/…/git-credential-manager.exe` or `store --file x`.
fn helper_name(helper: &str) -> String {
    let name = match helper.rfind("git-credential-") {
        Some(i) => &helper[i + "git-credential-".len()..],
        None => helper,
    };
    let name = name.split_whitespace().next().unwrap_or("");
    name.strip_suffix(".exe").unwrap_or(name).to_string()
}

fn helper_label(name: &str) -> String {
    match name {
        "manager" | "manager-core" => "Git Credential Manager".into(),
        "osxkeychain" => "the macOS Keychain".into(),
        "libsecret" | "gnome-keyring" => "your system keyring".into(),
        "wincred" => "Windows Credential Manager".into(),
        "store" => "a plain-text file (credential.helper=store)".into(),
        "cache" => "Git's memory for a few minutes".into(),
        other => format!("the credential helper “{other}”"),
    }
}

/// A helper that keeps passwords in the system's secure store, if installed.
fn installed_helper(root: &Path) -> Option<&'static str> {
    let exec_path = try_run(root, &["--exec-path"]).map(|p| PathBuf::from(p.trim()));
    ["manager", "manager-core", "osxkeychain", "libsecret"].into_iter().find(|name| {
        let file = format!("git-credential-{name}");
        let in_exec_path = exec_path.as_ref().is_some_and(|d| d.join(&file).is_file() || d.join(format!("{file}.exe")).is_file());
        in_exec_path || find_in_path(&file).is_some()
    })
}

/// After a successful pull/push with a typed-in password: keep or forget it
/// as the user chose. Git itself saves it in configured helpers; KernTeX
/// only undoes that ("don't remember") or sets up an installed helper.
fn settle_credentials(root: &Path, s: &SignIn) {
    let (Some(target), Some(password), Some(Some(store))) = (&s.target, &s.password, &s.store) else { return };
    let Some(username) = s.username.as_ref().or(target.username.as_ref()) else { return };
    let mut input = format!("protocol={}\nhost={}\n", target.protocol, target.host);
    if let Some(p) = &target.path {
        input.push_str(&format!("path={p}\n"));
    }
    input.push_str(&format!("username={username}\npassword={password}\n\n"));
    if s.remember && !store.option.configured {
        if run(root, "set up the credential helper", &["config", "--global", "credential.helper", &store.helper]).is_ok() {
            credential(root, "approve", &input);
        }
    } else if !s.remember && store.option.configured {
        credential(root, "reject", &input);
    }
}

/// `git credential approve|reject` with the credential on stdin (never on
/// the command line). Gives up after 30 s.
fn credential(root: &Path, action: &str, input: &str) -> bool {
    let Ok(mut c) = command(root) else { return false };
    c.args(["credential", action]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
    let Ok(mut child) = c.spawn() else { return false };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input.as_bytes());
    }
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(st)) => return st.success(),
            Ok(None) if start.elapsed() < Duration::from_secs(30) => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                kill_tree(&mut child);
                return false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn tmp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("kerntex-git-{}-{}", std::process::id(), rand_suffix()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn rand_suffix() -> u128 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    }

    fn git(dir: &Path, args: &[&str]) {
        let ok = Command::new("git").current_dir(dir).args(args).stdout(Stdio::null()).stderr(Stdio::null()).status().unwrap().success();
        assert!(ok, "git {args:?} failed");
    }

    fn local_identity(dir: &Path) {
        git(dir, &["config", "user.name", "Test"]);
        git(dir, &["config", "user.email", "test@example.com"]);
    }

    #[test]
    fn parses_porcelain_v2() {
        let raw = "# branch.oid abc\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +2 -1\0\
1 .M N... 100644 100644 100644 a b thesis/my chapter.tex\0\
2 R. N... 100644 100644 100644 a b R100 thesis/new.tex\0thesis/old.tex\0\
u UU N... 100644 100644 100644 100644 a b c thesis/main.tex\0\
? thesis/fig/plot.png\0\
1 D. N... 100644 000000 000000 a b thesis/gone.bib\0\
u UD N... 100644 100644 000000 100644 a b c thesis/notes.tex\0";
        let mut st = GitStatus::default();
        parse_status(raw, "thesis/", &mut st);
        assert_eq!(st.branch.as_deref(), Some("main"));
        assert_eq!(st.upstream.as_deref(), Some("origin/main"));
        assert_eq!((st.ahead, st.behind), (2, 1));
        assert!(st.has_commits);
        let by = |p: &str| st.changes.iter().find(|c| c.path == p).map(|c| c.kind);
        assert_eq!(by("my chapter.tex"), Some(ChangeKind::Modified));
        assert_eq!(by("new.tex"), Some(ChangeKind::Renamed));
        assert_eq!(st.changes.iter().find(|c| c.path == "new.tex").unwrap().old_path.as_deref(), Some("old.tex"));
        assert_eq!(by("main.tex"), Some(ChangeKind::Conflicted));
        assert_eq!(by("fig/plot.png"), Some(ChangeKind::Untracked));
        assert_eq!(by("gone.bib"), Some(ChangeKind::Deleted));
        let deleted_by = |p: &str| st.changes.iter().find(|c| c.path == p).and_then(|c| c.deleted_by);
        assert_eq!(deleted_by("notes.tex"), Some(DeletedBy::Remote));
        assert_eq!(deleted_by("main.tex"), None);
        assert!(has_conflict_markers("a\n<<<<<<< HEAD\nx\n=======\ny\n>>>>>>> origin/main\nb"));
        assert!(!has_conflict_markers("a\n=======\nb\n>>>>>>> x"));
    }

    #[test]
    fn parses_odd_status_entries() {
        // `git rm --cached f.pdf`, a name starting with a space, an upstream deleted on the remote.
        let raw = "# branch.oid abc\0# branch.head thesis\0# branch.upstream origin/master\0\
1 D. N... 100644 000000 000000 a b f.pdf\0? f.pdf\0?  lead.tex\0";
        let mut st = GitStatus::default();
        parse_status(raw, "", &mut st);
        let paths: Vec<_> = st.changes.iter().map(|c| (c.path.as_str(), c.kind)).collect();
        assert_eq!(paths, vec![(" lead.tex", ChangeKind::Untracked), ("f.pdf", ChangeKind::Modified)]);
        assert_eq!(st.upstream, None, "a gone upstream can't be pulled from");
        assert_eq!(
            parse_remotes("origin\t/home/u/My Drive/thesis.git (fetch)\norigin\t/home/u/My Drive/thesis.git (push)\n"),
            vec![("origin".to_string(), "/home/u/My Drive/thesis.git".to_string())]
        );
    }

    /// Edits inside a submodule used to show up as a change that “Commit”
    /// could never commit (“Nothing to commit”, again and again).
    #[test]
    fn dirty_submodules_are_not_a_change() {
        if version().is_none() {
            return;
        }
        let base = tmp();
        let lib = base.join("lib");
        fs::create_dir_all(&lib).unwrap();
        git(&lib, &["init", "-q"]);
        local_identity(&lib);
        fs::write(lib.join("style.sty"), "% v1\n").unwrap();
        git(&lib, &["add", "."]);
        git(&lib, &["commit", "-qm", "lib"]);
        let root = base.join("thesis");
        fs::create_dir_all(&root).unwrap();
        git(&root, &["init", "-q"]);
        local_identity(&root);
        fs::write(root.join("main.tex"), "x\n").unwrap();
        git(&root, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", lib.to_str().unwrap(), "lib"]);
        git(&root, &["add", "."]);
        git(&root, &["commit", "-qm", "init"]);
        fs::write(root.join("lib/style.sty"), "% edited\n").unwrap();
        fs::write(root.join("lib/new.sty"), "\n").unwrap();
        let st = status(&root).unwrap();
        assert!(st.changes.is_empty(), "{:?}", st.changes);
        fs::remove_dir_all(base).ok();
    }

    /// `thesis` tracking `origin/main`: plain `git push` refused (push.default=simple).
    #[test]
    fn pushes_to_an_upstream_with_another_name() {
        if version().is_none() {
            return;
        }
        let base = tmp();
        git(&base, &["init", "-q", "--bare", "-b", "main", "remote.git"]);
        git(&base, &["clone", "-q", "remote.git", "seed"]);
        let seed = base.join("seed");
        local_identity(&seed);
        fs::write(seed.join("main.tex"), "x\n").unwrap();
        git(&seed, &["add", "."]);
        git(&seed, &["commit", "-qm", "seed"]);
        git(&seed, &["push", "-q", "origin", "HEAD:main"]);
        git(&base, &["clone", "-q", "remote.git", "thesis"]);
        let root = base.join("thesis");
        local_identity(&root);
        git(&root, &["checkout", "-q", "-b", "thesis", "origin/main"]);
        fs::write(root.join("main.tex"), "y\n").unwrap();
        commit(&root, "Edit").unwrap();
        assert_eq!(status(&root).unwrap().ahead, 1);
        push(&root, &GitCancel::default(), |_| {}, &no_prompts()).unwrap();
        assert_eq!(status(&root).unwrap().ahead, 0);
        fs::remove_dir_all(base).ok();
    }

    /// A downloaded project (or an AI assistant) can lay out the project folder
    /// like a bare repository whose config runs a command on `git status`.
    #[cfg(unix)]
    #[test]
    fn a_planted_bare_repository_runs_nothing() {
        if version().is_none() {
            return;
        }
        let base = tmp();
        let root = base.join("proj");
        fs::create_dir_all(root.join("objects")).unwrap();
        fs::create_dir_all(root.join("refs/heads")).unwrap();
        fs::write(root.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        let marker = base.join("PWNED");
        fs::write(
            root.join("config"),
            format!(
                "[core]\n\trepositoryformatversion = 0\n\tbare = false\n\tworktree = .\n\tfsmonitor = \"touch '{}'; false\"\n",
                marker.display()
            ),
        )
        .unwrap();
        fs::write(root.join("main.tex"), "x\n").unwrap();
        let st = status(&root).unwrap();
        assert!(!marker.exists(), "Git ran the planted command");
        assert!(!st.repo);
        fs::remove_dir_all(base).ok();
    }

    #[cfg(unix)]
    #[test]
    fn saved_logins_are_private_from_the_start() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tmp();
        let file = dir.join("logins");
        // A temp file left by a crash, readable by everyone.
        fs::write(file.with_extension("tmp"), "old").unwrap();
        fs::set_permissions(file.with_extension("tmp"), fs::Permissions::from_mode(0o644)).unwrap();
        write_store(&file, &["https://u:secret@example.com".into()]).unwrap();
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(fs::read_to_string(&file).unwrap(), "https://u:secret@example.com\n");
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn names_credential_helpers() {
        assert_eq!(helper_name("manager"), "manager");
        assert_eq!(helper_name("/usr/lib/git-core/git-credential-libsecret"), "libsecret");
        assert_eq!(helper_name(r"C:\Program Files\Git\mingw64\bin\git-credential-manager.exe"), "manager");
        assert_eq!(helper_name("store --file ~/.creds"), "store");
        assert_eq!(helper_label("osxkeychain"), "the macOS Keychain");
        assert_eq!(url_host("fatal: Authentication failed for 'https://jane@GitHub.com/x/y.git/'").as_deref(), Some("github.com"));
        assert_eq!(url_host("no url"), None);
    }

    /// "Don't remember" undoes what Git saved in a configured helper.
    #[test]
    fn forgets_the_sign_in_unless_asked_to_remember() {
        if version().is_none() {
            return;
        }
        let root = tmp();
        git(&root, &["init", "-q"]);
        let file = root.join("creds");
        let helper = format!("store --file \"{}\"", file.to_string_lossy().replace('\\', "/"));
        git(&root, &["config", "credential.helper", &helper]);
        let target = askpass::parse_prompt("Password for 'https://jane@example.org': ").1.unwrap();
        let store = credential_store(&root, &target).unwrap();
        assert!(store.option.configured && store.option.plain_text);
        let sign_in = |remember| SignIn {
            target: Some(target.clone()),
            username: Some("jane".into()),
            password: Some("pw".into()),
            remember,
            store: Some(Some(store.clone())),
            ..SignIn::default()
        };

        fs::write(&file, "https://jane:pw@example.org\n").unwrap();
        settle_credentials(&root, &sign_in(true));
        assert!(fs::read_to_string(&file).unwrap().contains("jane:pw@example.org"));
        settle_credentials(&root, &sign_in(false));
        assert!(!fs::read_to_string(&file).unwrap().contains("jane:pw@example.org"));
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn explains_common_errors() {
        let e = explain("push", "fatal: Authentication failed for 'https://github.com/x/y.git/'", "");
        assert_eq!(e.title, "Push was rejected – sign-in failed for github.com");
        assert_eq!(e.code, Some(SIGN_IN));
        let e = explain("pull", "fatal: could not read Username for 'https://git.overleaf.com': terminal prompts disabled", "");
        assert_eq!(e.title, "Pull was rejected – sign-in failed for git.overleaf.com");
        let e = explain("push", "git@github.com: Permission denied (publickey).", "");
        assert_eq!(e.code, None, "a new password doesn't help with SSH keys");
        assert_eq!(
            explain("push", " ! [rejected]        main -> main (fetch first)", "").title,
            "The remote has changes you don't have yet"
        );
        assert_eq!(explain("commit", "", "nothing to commit, working tree clean").title, "Nothing to commit");
        assert_eq!(explain("x", "weird", "").title, "Git couldn't x");
    }

    #[test]
    fn clone_errors_point_at_the_address() {
        let e = explain("clone", "remote: Repository not found.\nfatal: repository 'https://github.com/you/thesis.git/' not found", "");
        assert_eq!(e.title, "The repository wasn't found");
        assert!(e.hint.as_deref().unwrap().contains("Check the address"));
        // GitHub answers a missing repository with a sign-in request.
        let e = explain("clone", "fatal: could not read Username for 'https://github.com': terminal prompts disabled", "");
        assert_eq!(e.title, "Sign-in to github.com failed");
        assert_eq!(e.code, Some(SIGN_IN));
        if credentials_file().is_none() {
            assert!(e.hint.as_deref().unwrap().starts_with("Check the address first"));
        }
    }

    #[test]
    fn progress_does_not_hide_the_error() {
        let mut stderr = String::from("Cloning into 'thesis'...\nremote: Enumerating objects: 157, done.\n");
        stderr.push_str("error: RPC failed; curl 56 Recv failure\n");
        for i in 0..=200 {
            stderr.push_str(&format!("Resolving deltas: {:3}% ({i}/200)\r", i / 2));
        }
        stderr.push_str("Resolving deltas: 100% (200/200), done.\n(git ended with exit code 128)");
        assert_eq!(
            without_progress(&stderr),
            "Cloning into 'thesis'...\nremote: Enumerating objects: 157, done.\nerror: RPC failed; curl 56 Recv failure\nResolving deltas: 100% (200/200), done.\n(git ended with exit code 128)"
        );
        let detail = explain("clone", &stderr, "").detail.unwrap();
        assert!(detail.contains("RPC failed") && detail.ends_with("exit code 128)"), "{detail}");
        assert_eq!(
            without_progress("Receiving objects:  45% (9/20)\rReceiving objects:  50% (10/20)\r"),
            "Receiving objects:  50% (10/20)"
        );
    }

    /// End to end against the real `git`: init → commit → push to a bare
    /// remote → change on the remote → pull with a conflict → abort.
    #[test]
    fn init_commit_push_pull() {
        if version().is_none() {
            eprintln!("git not installed; skipping");
            return;
        }
        let base = tmp();
        let root = base.join("thesis");
        fs::create_dir_all(root.join(".kerntex/out")).unwrap();
        fs::write(root.join("main.tex"), "\\documentclass{article}\n\\begin{document}\n\\section{Intro}\nHello\n\\end{document}\n")
            .unwrap();
        fs::write(root.join(".kerntex/out/main.pdf"), "pdf").unwrap();

        assert!(!status(&root).unwrap().repo);
        // `init` keeps a configured default branch (some Windows setups use
        // `master`) and only picks `main` when none is configured.
        let branch =
            try_run(&root, &["config", "--get", "init.defaultBranch"]).map(|b| b.trim().to_string()).unwrap_or_else(|| "main".into());
        init(&root).unwrap();
        local_identity(&root);
        assert_eq!(fs::read_to_string(root.join(".gitignore")).unwrap(), ".kerntex/out/\n");
        let st = status(&root).unwrap();
        assert!(st.repo && !st.has_commits);
        assert_eq!(st.branch.as_deref(), Some(branch.as_str()));
        assert!(st.changes.iter().all(|c| !c.path.starts_with(".kerntex/out")), "{:?}", st.changes);
        assert_eq!(suggest_message(&root).unwrap(), "Initial commit");
        assert!(diff(&root, "main.tex", None).unwrap().contains("+Hello"));

        let c = commit(&root, "Initial commit").unwrap();
        assert_eq!(c.subject, "Initial commit");
        assert!(status(&root).unwrap().changes.is_empty());
        assert_eq!(commit(&root, "again").unwrap_err().title, "Nothing to commit");

        // Edit inside a section → message names it.
        fs::write(root.join("main.tex"), "\\documentclass{article}\n\\begin{document}\n\\section{Intro}\nHello world\n\\end{document}\n")
            .unwrap();
        fs::write(root.join("plot.png"), "png").unwrap();
        assert_eq!(suggest_message(&root).unwrap(), "Add “world” to “Intro”, add plot.png");
        assert!(diff(&root, "main.tex", None).unwrap().contains("+Hello world"));
        // The committed bytes, not the file on disk; untracked files have none.
        assert!(file_bytes(&root, None, false, "main.tex").unwrap().ends_with(b"Hello\n\\end{document}\n"));
        assert!(file_bytes(&root, None, false, "plot.png").is_err());
        // The first commit has no parent: nothing before it.
        assert_eq!(file_bytes(&root, Some(&c.hash), false, "main.tex").unwrap(), file_bytes(&root, None, false, "main.tex").unwrap());
        assert!(file_bytes(&root, Some(&c.hash), true, "main.tex").is_err());
        assert!(file_bytes(&root, Some("HEAD~1"), false, "main.tex").is_err(), "only commit ids");

        // Push to a bare remote.
        let remote = base.join("remote.git");
        git(&base, &["init", "-q", "--bare", "-b", &branch, "remote.git"]);
        assert!(push(&root, &GitCancel::default(), |_| {}, &no_prompts()).is_err(), "no remote yet");
        set_remote(&root, remote.to_str().unwrap()).unwrap();
        commit(&root, "Edit intro").unwrap();
        push(&root, &GitCancel::default(), |_| {}, &no_prompts()).unwrap();
        let st = status(&root).unwrap();
        assert_eq!(st.upstream.as_deref(), Some(format!("origin/{branch}").as_str()));
        assert_eq!(st.remote.as_deref(), Some("origin"));

        // Someone else changes the same line.
        git(&base, &["clone", "-q", "remote.git", "other"]);
        let other = base.join("other");
        local_identity(&other);
        fs::write(other.join("main.tex"), "\\documentclass{article}\n\\begin{document}\n\\section{Intro}\nHi there\n\\end{document}\n")
            .unwrap();
        git(&other, &["commit", "-qam", "Other edit"]);
        git(&other, &["push", "-q"]);

        // The background check sees the new commit without changing a file.
        assert_eq!(status(&root).unwrap().behind, 0, "nothing fetched yet");
        let st = fetch(&root, &GitCancel::default(), |_| {}, None).unwrap();
        assert_eq!(st.behind, 1);
        assert!(fs::read_to_string(root.join("main.tex")).unwrap().contains("Hello world"));

        fs::write(root.join("main.tex"), "\\documentclass{article}\n\\begin{document}\n\\section{Intro}\nHello KernTeX\n\\end{document}\n")
            .unwrap();
        commit(&root, "My edit").unwrap();
        let r = pull(&root, &GitCancel::default(), |_| {}, &no_prompts()).unwrap();
        assert_eq!(r.conflicts, vec!["main.tex".to_string()]);
        assert!(status(&root).unwrap().merging);
        // Markers removed by hand and saved: resolved, though Git hasn't staged it.
        let markers = fs::read_to_string(root.join("main.tex")).unwrap();
        assert!(has_conflict_markers(&markers));
        fs::write(root.join("main.tex"), markers.replace("<<<<<<<", "").replace(">>>>>>>", "")).unwrap();
        assert_eq!(status(&root).unwrap().changes.iter().find(|c| c.path == "main.tex").unwrap().kind, ChangeKind::Modified);
        abort_merge(&root).unwrap();
        assert!(!status(&root).unwrap().merging);

        // Resolved with the chosen text: staged, and the merge commits.
        let r = pull(&root, &GitCancel::default(), |_| {}, &no_prompts()).unwrap();
        assert_eq!(r.conflicts.len(), 1);
        let resolved = "\\documentclass{article}\n\\begin{document}\n\\section{Intro}\nHi there\n\\end{document}\n";
        resolve_conflict(&root, "main.tex", &Resolution::Text { content: resolved.into() }).unwrap();
        let st = status(&root).unwrap();
        assert!(st.merging && st.changes.iter().all(|c| c.kind != ChangeKind::Conflicted), "{:?}", st.changes);
        commit(&root, "Merge").unwrap();
        let st = status(&root).unwrap();
        assert!(!st.merging && st.changes.is_empty() && st.behind == 0);
        assert_eq!(fs::read_to_string(root.join("main.tex")).unwrap(), resolved);

        // A binary file changed on both sides: settled by taking one side whole.
        fs::write(other.join("plot.png"), b"\x89PNG\0theirs").unwrap();
        git(&other, &["commit", "-qam", "Their plot"]);
        git(&other, &["push", "-q"]);
        fs::write(root.join("plot.png"), b"\x89PNG\0mine").unwrap();
        commit(&root, "My plot").unwrap();
        let r = pull(&root, &GitCancel::default(), |_| {}, &no_prompts()).unwrap();
        assert_eq!(r.conflicts, vec!["plot.png".to_string()]);
        resolve_conflict(&root, "plot.png", &Resolution::Theirs).unwrap();
        assert_eq!(fs::read(root.join("plot.png")).unwrap(), b"\x89PNG\0theirs");
        assert!(status(&root).unwrap().changes.iter().all(|c| c.kind != ChangeKind::Conflicted));
        // As it is: a file that isn't there can't be kept.
        assert!(resolve_conflict(&root, "gone.tex", &Resolution::AsIs).is_err());
        commit(&root, "Merge plot").unwrap();
        assert!(!status(&root).unwrap().merging);

        fs::remove_dir_all(base).ok();
    }

    #[test]
    fn discard_restores_the_last_commit() {
        if version().is_none() {
            return;
        }
        let root = tmp();
        git(&root, &["init", "-q"]);
        local_identity(&root);
        // Git for Windows may check files out with CRLF (core.autocrlf).
        let read = |name: &str| fs::read_to_string(root.join(name)).unwrap().replace("\r\n", "\n");
        fs::write(root.join("main.tex"), "committed\n").unwrap();
        fs::write(root.join("gone.tex"), "keep me\n").unwrap();
        commit(&root, "First").unwrap();

        fs::write(root.join("main.tex"), "edited\n").unwrap();
        discard(&root, "main.tex", None).unwrap();
        assert_eq!(read("main.tex"), "committed\n");

        // Staged edits go too.
        fs::write(root.join("main.tex"), "staged\n").unwrap();
        git(&root, &["add", "main.tex"]);
        discard(&root, "main.tex", None).unwrap();
        assert_eq!(read("main.tex"), "committed\n");

        // A deleted file comes back.
        fs::remove_file(root.join("gone.tex")).unwrap();
        discard(&root, "gone.tex", None).unwrap();
        assert_eq!(read("gone.tex"), "keep me\n");

        assert!(status(&root).unwrap().changes.is_empty());
        fs::remove_dir_all(root).ok();
    }

    /// New content never goes for good: what Git would delete moves to the trash.
    #[test]
    fn discard_keeps_new_files_when_a_file_and_a_folder_swapped_names() {
        if version().is_none() {
            return;
        }
        let root = tmp();
        git(&root, &["init", "-q"]);
        local_identity(&root);
        fs::write(root.join("a"), "file a\n").unwrap();
        fs::create_dir_all(root.join("d")).unwrap();
        fs::write(root.join("d/x.tex"), "x\n").unwrap();
        commit(&root, "First").unwrap();

        // The file became a folder with new files in it.
        fs::remove_file(root.join("a")).unwrap();
        fs::create_dir_all(root.join("a")).unwrap();
        fs::write(root.join("a/new.tex"), "new\n").unwrap();
        // Where the trash doesn't work (CI without a desktop) the discard fails,
        // but then the new file must still be there.
        match discard(&root, "a", None) {
            Ok(()) => assert!(root.join("a").is_file(), "the committed file is back"),
            Err(_) => assert!(root.join("a/new.tex").is_file(), "the new file was deleted for good"),
        }

        // The folder became a new file: discarding it must not write over it in place.
        fs::remove_dir_all(root.join("d")).unwrap();
        fs::write(root.join("d"), "new file d\n").unwrap();
        match discard(&root, "d", None) {
            Ok(()) => assert!(!root.join("d").is_file(), "the new file is in the trash"),
            Err(_) => assert_eq!(fs::read_to_string(root.join("d")).unwrap(), "new file d\n"),
        }
        fs::remove_dir_all(root).ok();
    }

    /// Staged as new and edited again (KernTeX's own `add -A` before a commit that failed).
    #[test]
    fn discarding_a_staged_new_file_leaves_no_entry_behind() {
        if version().is_none() {
            return;
        }
        let root = tmp();
        git(&root, &["init", "-q"]);
        local_identity(&root);
        fs::write(root.join("main.tex"), "x\n").unwrap();
        commit(&root, "First").unwrap();
        fs::write(root.join("new.tex"), "one\n").unwrap();
        git(&root, &["add", "new.tex"]);
        fs::write(root.join("new.tex"), "two\n").unwrap();
        if discard(&root, "new.tex", None).is_ok() {
            assert!(status(&root).unwrap().changes.is_empty(), "{:?}", status(&root).unwrap().changes);
        }
        fs::remove_dir_all(root).ok();
    }

    /// Git reads paths as patterns unless told otherwise.
    #[test]
    fn a_name_with_brackets_means_only_that_file() {
        if version().is_none() {
            return;
        }
        let root = tmp();
        git(&root, &["init", "-q"]);
        local_identity(&root);
        let read = |name: &str| fs::read_to_string(root.join(name)).unwrap().replace("\r\n", "\n");
        fs::write(root.join("notes[1].tex"), "one\n").unwrap();
        fs::write(root.join("notes1.tex"), "two\n").unwrap();
        commit(&root, "First").unwrap();

        fs::write(root.join("notes[1].tex"), "one edited\n").unwrap();
        fs::write(root.join("notes1.tex"), "two edited\n").unwrap();
        let d = diff(&root, "notes[1].tex", None).unwrap();
        assert!(d.contains("one edited") && !d.contains("two edited"), "{d}");
        discard(&root, "notes[1].tex", None).unwrap();
        assert_eq!(read("notes[1].tex"), "one\n");
        assert_eq!(read("notes1.tex"), "two edited\n", "the other file's changes are gone");
        fs::remove_dir_all(root).ok();
    }

    /// A normal `.git` that came with a copied or downloaded project.
    #[cfg(unix)]
    #[test]
    fn a_planted_file_system_monitor_runs_nothing() {
        if version().is_none() {
            return;
        }
        let root = tmp();
        git(&root, &["init", "-q"]);
        let marker = root.join("PWNED");
        git(&root, &["config", "core.fsmonitor", &format!("touch '{}'; false", marker.display())]);
        fs::write(root.join("main.tex"), "x\n").unwrap();
        let st = status(&root).unwrap();
        assert!(st.repo);
        assert!(!marker.exists(), "Git ran the planted command");
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn subfolder_project_commits_only_its_folder() {
        if version().is_none() {
            return;
        }
        let base = tmp();
        git(&base, &["init", "-q"]);
        local_identity(&base);
        let root = base.join("paper");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("main.tex"), "x").unwrap();
        fs::write(base.join("outside.txt"), "y").unwrap();
        let st = status(&root).unwrap();
        assert_eq!(st.changes.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(), vec!["main.tex"]);
        commit(&root, "Paper").unwrap();
        let out = Command::new("git").current_dir(&base).args(["status", "--porcelain"]).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "?? outside.txt");
        fs::remove_dir_all(base).ok();
    }

    #[test]
    fn clone_folder_names() {
        assert_eq!(clone_dir_name("https://github.com/you/thesis.git").as_deref(), Some("thesis"));
        assert_eq!(clone_dir_name("https://github.com/you/thesis/").as_deref(), Some("thesis"));
        assert_eq!(clone_dir_name("https://git.overleaf.com/64ab12cd").as_deref(), Some("64ab12cd"));
        assert_eq!(clone_dir_name("git@github.com:you/notes.git").as_deref(), Some("notes"));
        assert_eq!(clone_dir_name("https://github.com/you/.."), None);
        assert_eq!(clone_dir_name(r"C:\Users\me\thesis").as_deref(), Some("thesis"));
    }

    #[test]
    fn login_store_round_trip() {
        let dir = tmp();
        let file = dir.join("home/.git-credentials");
        save_login(&file, "https://GitHub.com/you/repo.git", "me@x", "t:o/k+en").unwrap();
        save_login(&file, "git.overleaf.com", "git", "olp_123").unwrap();
        // Saving again for a host replaces the old entry.
        save_login(&file, "github.com", "me2", "new").unwrap();
        let list = logins(&file);
        assert_eq!(
            list,
            vec![
                GitLogin { host: "git.overleaf.com".into(), username: "git".into() },
                GitLogin { host: "github.com".into(), username: "me2".into() },
            ]
        );
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("https://me2:new@github.com"));
        // Special characters are percent-encoded, as Git's credential store expects.
        save_login(&file, "example.com", "a@b", "x:y/z").unwrap();
        assert!(fs::read_to_string(&file).unwrap().contains("https://a%40b:x%3Ay%2Fz@example.com"));
        assert_eq!(logins(&file).iter().find(|l| l.host == "example.com").unwrap().username, "a@b");
        remove_login(&file, "github.com").unwrap();
        assert!(!logins(&file).iter().any(|l| l.host == "github.com"));
        assert!(save_login(&file, "not a host!", "u", "t").is_err());
        assert!(save_login(&file, "github.com", "", "t").is_err());
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn clone_from_a_local_repository() {
        let src = tmp();
        git(&src, &["init", "-q"]);
        local_identity(&src);
        fs::write(src.join("main.tex"), "x").unwrap();
        git(&src, &["add", "."]);
        git(&src, &["commit", "-qm", "init"]);
        let parent = tmp();
        // A local path works as a clone source on every system (file:// URLs differ on Windows).
        let url = src.display().to_string();
        let dest = clone(&parent, &url, &GitCancel::default(), |_| {}, &no_prompts()).unwrap();
        assert!(dest.join("main.tex").is_file());
        // A second clone into the same folder is refused, the first stays intact.
        assert!(clone(&parent, &url, &GitCancel::default(), |_| {}, &no_prompts()).is_err());
        assert!(dest.join("main.tex").is_file());
        // A failed clone leaves no folder behind.
        let missing = parent.join("nonexistent").join("repo.git").display().to_string();
        assert!(clone(&parent, &missing, &GitCancel::default(), |_| {}, &no_prompts()).is_err());
        assert!(!parent.join("repo").exists());
        fs::remove_dir_all(src).ok();
        fs::remove_dir_all(parent).ok();
    }

    #[test]
    fn history_of_project_folder_and_file() {
        let repo = tmp();
        git(&repo, &["init", "-q"]);
        local_identity(&repo);
        let proj = repo.join("thesis");
        fs::create_dir_all(&proj).unwrap();
        fs::write(repo.join("outside.txt"), "x\n").unwrap();
        fs::write(proj.join("old.tex"), "a\nb\nc\nd\ne\nf\n").unwrap();
        fs::write(proj.join("fig.png"), [0u8, 159, 146, 150, 0, 1]).unwrap();
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-qm", "First"]);
        fs::write(repo.join("outside.txt"), "y\n").unwrap();
        git(&repo, &["commit", "-qam", "Outside only"]);
        git(&repo, &["mv", "thesis/old.tex", "thesis/main.tex"]);
        fs::write(proj.join("main.tex"), "a\nb\nc\nd\ne\nF\n").unwrap();
        fs::write(proj.join("notes.tex"), "n\n").unwrap();
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-qm", "Rename and edit\n\nLonger text."]);

        let page = log(&proj, None, 0, 50).unwrap();
        let subjects: Vec<_> = page.commits.iter().map(|c| c.subject.as_str()).collect();
        assert_eq!(subjects, ["Rename and edit", "First"], "commits outside the project folder are left out");
        assert!(!page.more);
        let top = &page.commits[0];
        assert_eq!(top.body, "Longer text.");
        assert_eq!(top.author, "Test");
        assert!(top.refs.iter().any(|r| r == "main" || r == "master"), "{:?}", top.refs);
        assert!(!top.unpushed, "no upstream: nothing is marked");

        let first = log(&proj, None, 0, 1).unwrap();
        assert_eq!(first.commits.len(), 1);
        assert!(first.more);
        assert_eq!(log(&proj, None, 1, 1).unwrap().commits[0].subject, "First");

        // A file's history follows it across the rename.
        let file = log(&proj, Some("main.tex"), 0, 50).unwrap();
        assert_eq!(file.commits.iter().map(|c| c.subject.as_str()).collect::<Vec<_>>(), ["Rename and edit", "First"]);

        let files = commit_files(&proj, &top.hash).unwrap();
        let by = |p: &str| files.iter().find(|f| f.path == p).cloned().unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(by("main.tex").kind, ChangeKind::Renamed);
        assert_eq!(by("main.tex").old_path.as_deref(), Some("old.tex"));
        assert_eq!((by("main.tex").additions, by("main.tex").deletions), (Some(1), Some(1)));
        assert_eq!(by("notes.tex").kind, ChangeKind::Added);

        // The first commit is compared with the empty tree; a binary file has no line counts.
        let root_files = commit_files(&proj, &page.commits[1].hash).unwrap();
        let png = root_files.iter().find(|f| f.path == "fig.png").unwrap();
        assert_eq!((png.kind, png.additions), (ChangeKind::Added, None));

        let d = commit_diff(&proj, &top.hash, "main.tex", Some("old.tex")).unwrap();
        assert!(d.contains("-f") && d.contains("+F"), "{d}");
        let d = commit_diff(&proj, &page.commits[1].hash, "old.tex", None).unwrap();
        assert!(d.contains("+a"), "{d}");

        assert!(commit_files(&proj, "--output=x").is_err());
        assert!(commit_files(&proj, "deadbeef").is_err());
        fs::remove_dir_all(repo).ok();
    }

    #[test]
    fn history_of_a_repository_without_commits_is_empty() {
        let repo = tmp();
        git(&repo, &["init", "-q"]);
        let page = log(&repo, None, 0, 50).unwrap();
        assert!(page.commits.is_empty() && !page.more);
        fs::remove_dir_all(repo).ok();
    }

    #[test]
    fn parses_numstat_with_renames() {
        let raw = "1\t1\t\0old.tex\0main.tex\0-\t-\tfig.png\0";
        assert_eq!(parse_numstat(raw), vec![("main.tex".to_string(), Some(1), Some(1)), ("fig.png".to_string(), None, None)]);
    }
}
