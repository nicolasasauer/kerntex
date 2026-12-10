//! Crash reports that stay on this computer.
//!
//! KernTeX sends nothing anywhere (no telemetry). When it panics, or on Windows
//! when it hits an unhandled native exception, it writes a short text report into
//! `<local data>/crashes/`. On the next start the app offers to open a GitHub issue
//! with it ("Report a problem"); the user sees and sends it themselves.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

/// Reports kept; older ones are deleted.
const KEEP: usize = 10;
/// Suffix of reports the user has already been told about.
const SEEN: &str = ".seen";

static DIR: OnceLock<PathBuf> = OnceLock::new();

/// `<local data dir>/<app id>/crashes`, the same base Tauri uses for
/// `app_local_data_dir` (inside an MSIX package Windows redirects it).
pub fn default_dir(app_id: &str) -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    }?;
    Some(base.join(app_id).join("crashes"))
}

/// Writes a report on every panic (then runs the default hook) and, on Windows,
/// on unhandled native exceptions. Call once, as early as possible.
pub fn install(dir: PathBuf) {
    if DIR.set(dir).is_err() {
        return;
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let what = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "(no message)".into());
        let at = info.location().map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column())).unwrap_or_default();
        let backtrace = std::backtrace::Backtrace::force_capture();
        let body = format!(
            "Kind: panic\nThread: {}\nMessage: {what}\nLocation: {at}\n\nBacktrace:\n{backtrace}",
            thread.name().unwrap_or("(unnamed)")
        );
        let _ = write_report(&body);
        previous(info);
    }));
    #[cfg(windows)]
    native::install();
}

/// Records a fatal error that isn't a panic (e.g. the window couldn't be created).
pub fn record_error(what: &str, detail: &str) {
    let _ = write_report(&format!("Kind: fatal error\nMessage: {what}\n\n{detail}"));
}

fn header() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    format!("KernTeX {}\nOS: {} {}\nTime: {secs} (Unix)\n", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH)
}

fn write_report(body: &str) -> std::io::Result<PathBuf> {
    let dir = DIR.get().ok_or_else(|| std::io::Error::other("crash reports not set up"))?;
    fs::create_dir_all(dir)?;
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let path = dir.join(format!("crash-{nanos}.txt"));
    let mut f = fs::File::create(&path)?;
    write!(f, "{}{body}", header())?;
    prune(dir);
    Ok(path)
}

/// All reports, newest first.
fn reports(dir: &Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("crash-")))
        .collect();
    // crash-<nanos>.txt sorts by time once the number is compared, not the text.
    all.sort_by_key(|p| std::cmp::Reverse(stamp(p)));
    all
}

fn stamp(p: &Path) -> u128 {
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
    name.trim_start_matches("crash-").split('.').next().and_then(|n| n.parse().ok()).unwrap_or(0)
}

fn prune(dir: &Path) {
    for old in reports(dir).into_iter().skip(KEEP) {
        let _ = fs::remove_file(old);
    }
}

/// A report the user hasn't been shown yet.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CrashReport {
    pub path: String,
    pub text: String,
}

/// The newest report not shown before, marked as shown. Older unseen ones are
/// marked too: one notice per start is enough.
pub fn take_unseen(dir: &Path) -> Option<CrashReport> {
    let unseen: Vec<PathBuf> = reports(dir).into_iter().filter(|p| !p.to_string_lossy().ends_with(SEEN)).collect();
    let newest = unseen.first()?.clone();
    let text = fs::read_to_string(&newest).ok()?;
    let mut shown = newest.clone().into_os_string();
    shown.push(SEEN);
    for p in &unseen {
        let mut seen = p.clone().into_os_string();
        seen.push(SEEN);
        let _ = fs::rename(p, seen);
    }
    Some(CrashReport { path: PathBuf::from(shown).to_string_lossy().into_owned(), text })
}

/// The folder reports are written to, once [`install`] ran.
pub fn dir() -> Option<&'static Path> {
    DIR.get().map(PathBuf::as_path)
}

#[cfg(windows)]
mod native {
    //! Access violations, stack overflows and other native faults skip Rust's
    //! panic hook. Windows calls this filter first; we note the exception code and
    //! address, then let Windows Error Reporting carry on as before.
    use windows_sys::Win32::System::Diagnostics::Debug::{SetUnhandledExceptionFilter, EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS};

    pub fn install() {
        unsafe {
            SetUnhandledExceptionFilter(Some(filter));
        }
    }

    unsafe extern "system" fn filter(info: *const EXCEPTION_POINTERS) -> i32 {
        let (code, address) = match unsafe { info.as_ref().and_then(|i| i.ExceptionRecord.as_ref()) } {
            Some(r) => (r.ExceptionCode as u32, r.ExceptionAddress as usize),
            None => (0, 0),
        };
        let name = match code {
            0xC0000005 => "access violation",
            0xC00000FD => "stack overflow",
            0xC0000409 => "stack buffer overrun / fail-fast",
            0xC000001D => "illegal instruction",
            0xC0000094 => "integer divide by zero",
            0xC0000374 => "heap corruption",
            0x80000003 => "breakpoint",
            _ => "native exception",
        };
        let thread = std::thread::current();
        let _ = super::write_report(&format!(
            "Kind: {name}\nCode: 0x{code:08X}\nAddress: 0x{address:X}\nThread: {}\n",
            thread.name().unwrap_or("(unnamed)")
        ));
        EXCEPTION_CONTINUE_SEARCH
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unseen_reports_are_returned_once_newest_first() {
        let dir = std::env::temp_dir().join(format!("kerntex-crash-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("crash-100.txt"), "old").unwrap();
        fs::write(dir.join("crash-2000.txt"), "new").unwrap();
        let r = take_unseen(&dir).unwrap();
        assert_eq!(r.text, "new");
        assert!(r.path.ends_with("crash-2000.txt.seen"));
        assert!(dir.join("crash-100.txt.seen").exists());
        assert!(take_unseen(&dir).is_none());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_the_newest_reports_are_kept() {
        let dir = std::env::temp_dir().join(format!("kerntex-crash-prune-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for n in 1..=(KEEP as u32 + 3) {
            fs::write(dir.join(format!("crash-{n}.txt")), "x").unwrap();
        }
        prune(&dir);
        let left = reports(&dir);
        assert_eq!(left.len(), KEEP);
        assert_eq!(stamp(&left[0]), KEEP as u128 + 3);
        fs::remove_dir_all(&dir).unwrap();
    }
}
