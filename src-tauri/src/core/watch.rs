//! Notices changes made to the open project outside KernTeX (Git, another
//! editor, a sync tool) and reports them, debounced, as project-relative
//! paths. The UI decides what to do: refresh the tree, reload an unchanged
//! tab, or ask when the user has unsaved edits.
//!
//! KernTeX's own saves show up here too. They are filtered in the UI by
//! comparing the file on disk with the text the editor last saved, which also
//! covers atomic saves (temp file + rename) on every platform.

use super::error::{AppError, ErrorSource, Result};
use super::project::{to_rel, SKIP_DIRS};
use notify::event::{AccessKind, EventKind};
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use serde::Serialize;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

/// Quiet time before a batch of changes is reported (a `git checkout`
/// touches many files at once).
pub const DEBOUNCE: Duration = Duration::from_millis(250);
/// Upper bound, so a steady stream of changes is still reported.
const MAX_DELAY: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FsChange {
    /// Project-relative, forward slashes.
    pub path: String,
    /// Whether the path exists now (false: deleted or renamed away).
    pub exists: bool,
}

/// Watches until dropped.
pub struct ProjectWatcher {
    root: PathBuf,
    _watcher: RecommendedWatcher,
}

impl ProjectWatcher {
    pub fn root(&self) -> &Path {
        &self.root
    }
}

/// Starts watching `root` recursively; `on_change` runs on a background
/// thread with each debounced batch.
pub fn watch(root: &Path, mut on_change: impl FnMut(Vec<FsChange>) + Send + 'static) -> Result<ProjectWatcher> {
    let (tx, rx) = mpsc::channel::<notify::Result<notify::Event>>();
    let mut watcher = notify::recommended_watcher(tx).map_err(watch_error)?;
    watcher.watch(root, RecursiveMode::Recursive).map_err(watch_error)?;

    // Events may use the canonical path (e.g. /private/var on macOS).
    let roots: Vec<PathBuf> = [Some(root.to_path_buf()), root.canonicalize().ok()].into_iter().flatten().collect();
    let base = root.to_path_buf();
    std::thread::spawn(move || {
        // Ends when the watcher (and with it the sender) is dropped.
        while let Ok(first) = rx.recv() {
            let mut batch = BTreeSet::new();
            collect(first, &roots, &mut batch);
            let started = Instant::now();
            loop {
                let left = MAX_DELAY.saturating_sub(started.elapsed());
                match rx.recv_timeout(DEBOUNCE.min(left)) {
                    Ok(ev) => collect(ev, &roots, &mut batch),
                    Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
            if !batch.is_empty() {
                on_change(
                    batch
                        .into_iter()
                        .map(|path: String| {
                            let exists = base.join(&path).exists();
                            FsChange { path, exists }
                        })
                        .collect(),
                );
            }
        }
    });
    Ok(ProjectWatcher { root: root.to_path_buf(), _watcher: watcher })
}

fn collect(ev: notify::Result<notify::Event>, roots: &[PathBuf], out: &mut BTreeSet<String>) {
    let Ok(ev) = ev else { return };
    if matches!(ev.kind, EventKind::Access(AccessKind::Read | AccessKind::Open(_) | AccessKind::Other | AccessKind::Any)) {
        return;
    }
    for p in &ev.paths {
        if let Some(rel) = roots.iter().find_map(|r| to_rel(r, p)) {
            if is_relevant(&rel) {
                out.insert(rel);
            }
        }
    }
}

/// Skips build output, Git internals and KernTeX's own temp files.
pub fn is_relevant(rel: &str) -> bool {
    if rel.is_empty() || rel.ends_with(".kerntex-tmp") {
        return false;
    }
    !rel.split('/').any(|part| SKIP_DIRS.contains(&part))
}

fn watch_error(e: notify::Error) -> AppError {
    let hint = if matches!(e.kind, notify::ErrorKind::MaxFilesWatch) {
        "The system's limit for watched folders is reached (on Linux: fs.inotify.max_user_watches). KernTeX still checks before every save that it won't overwrite changes."
    } else {
        "Changes made by other programs (Git, other editors) won't appear automatically. Reopen the project to see them. KernTeX still checks before every save that it won't overwrite changes."
    };
    AppError::new(ErrorSource::FileSystem, "Can't watch the project folder for changes").detail(e.to_string()).hint(hint)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::{Arc, Mutex};

    #[test]
    fn filters_noise() {
        assert!(is_relevant("main.tex"));
        assert!(is_relevant("chapters/intro.tex"));
        assert!(!is_relevant(".kerntex/out/main.pdf"));
        assert!(!is_relevant(".git/index"));
        assert!(!is_relevant("sub/node_modules/x.js"));
        assert!(!is_relevant("main.tex.kerntex-tmp"));
        assert!(!is_relevant(""));
    }

    fn wait_for(seen: &Arc<Mutex<Vec<FsChange>>>, pred: impl Fn(&[FsChange]) -> bool) -> bool {
        let until = Instant::now() + Duration::from_secs(10);
        while Instant::now() < until {
            if pred(&seen.lock().unwrap()) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }

    #[test]
    fn reports_external_changes() {
        let root = std::env::temp_dir().join(format!("kerntex-watch-{}", std::process::id()));
        fs::create_dir_all(root.join(".kerntex/out")).unwrap();
        fs::write(root.join("main.tex"), "a").unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        let w = watch(&root, move |b| sink.lock().unwrap().extend(b)).unwrap();
        assert_eq!(w.root(), root);

        fs::write(root.join("main.tex"), "b").unwrap();
        fs::write(root.join(".kerntex/out/main.log"), "ignored").unwrap();
        fs::create_dir(root.join("chapters")).unwrap();
        fs::write(root.join("chapters/new.tex"), "c").unwrap();
        // A brand-new folder is reported itself (its first files may come
        // before the folder is watched); that's enough to refresh the tree.
        let ok = wait_for(&seen, |s| {
            s.iter().any(|c| c.path == "main.tex" && c.exists) && s.iter().any(|c| c.path.starts_with("chapters") && c.exists)
        });
        assert!(ok, "{:?}", seen.lock().unwrap());
        assert!(seen.lock().unwrap().iter().all(|c| !c.path.starts_with(".kerntex")), "build output is ignored");

        seen.lock().unwrap().clear();
        fs::remove_file(root.join("main.tex")).unwrap();
        assert!(wait_for(&seen, |s| s.iter().any(|c| c.path == "main.tex" && !c.exists)));
        drop(w);
        fs::remove_dir_all(root).ok();
    }
}
