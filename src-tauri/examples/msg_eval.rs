//! Replays the commits of a Git repository through the commit message
//! suggestion (`core/changes.rs`) and prints one JSON line per commit: the
//! real message, the facts and the suggested message. Input for comparing
//! the rule-based messages with real ones and with local language models
//! (#26).
//!
//! cargo run --example msg_eval -- <repo> [max commits] > out.jsonl

use std::path::Path;
use std::process::Command;

use kerntex_lib::core::changes::{analyse, message, wants_text, FileChange};
use kerntex_lib::core::git::ChangeKind;

fn git(repo: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git").current_dir(repo).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let repo = Path::new(args.get(1).expect("usage: msg_eval <repo> [max commits]"));
    let max: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(usize::MAX);
    let name = repo.file_name().unwrap().to_string_lossy().to_string();
    let log = git(repo, &["log", "--no-merges", "--format=%H%x00%P%x00%s", "--", "*.tex", "*.typ", "*.bib"]).unwrap_or_default();
    let mut done = 0;
    for line in log.lines() {
        let mut parts = line.splitn(3, '\0');
        let (hash, parents, subject) = (parts.next().unwrap(), parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        let Some(parent) = parents.split_whitespace().next() else { continue };
        let Some(status) = git(repo, &["diff-tree", "-r", "-M", "--name-status", parent, hash]) else { continue };
        let mut files = Vec::new();
        for l in status.lines() {
            let cols: Vec<&str> = l.split('\t').collect();
            let (kind, old_path, path) = match cols.first().and_then(|s| s.chars().next()) {
                Some('M') => (ChangeKind::Modified, None, cols[1]),
                Some('A') => (ChangeKind::Added, None, cols[1]),
                Some('D') => (ChangeKind::Deleted, None, cols[1]),
                Some('R') if cols.len() == 3 => (ChangeKind::Renamed, Some(cols[1].to_string()), cols[2]),
                _ => continue,
            };
            let read = wants_text(path) && matches!(kind, ChangeKind::Modified | ChangeKind::Renamed);
            let old = read.then(|| git(repo, &["show", &format!("{parent}:{}", old_path.as_deref().unwrap_or(path))])).flatten();
            let new = read.then(|| git(repo, &["show", &format!("{hash}:{path}")])).flatten();
            files.push(FileChange { path: path.to_string(), old_path, kind, old, new });
        }
        if files.is_empty() || files.len() > 40 {
            continue;
        }
        let facts = analyse(&files);
        // The raw diff, to compare "facts in" with "diff in" for a model.
        let mut diff = git(repo, &["diff", "-M", parent, hash, "--", "*.tex", "*.typ", "*.bib"]).unwrap_or_default();
        if diff.len() > 8000 {
            let mut end = 8000;
            while !diff.is_char_boundary(end) {
                end -= 1;
            }
            diff.truncate(end);
        }
        let line = serde_json::json!({
            "diff": diff,
            "repo": name,
            "commit": &hash[..10],
            "real": subject,
            "files": files.len(),
            "facts": facts.iter().map(|f| f.to_string()).collect::<Vec<_>>(),
            "rules": message(&facts),
        });
        println!("{line}");
        done += 1;
        if done >= max {
            break;
        }
    }
}
