//! Overall progress of package downloads during one build.
//!
//! Neither Tectonic nor Typst announces how many files a document will need
//! (TeX asks for packages one by one while it reads the document), so there
//! is no honest total and no percentage. What can be counted honestly is the
//! number of files fetched so far and, where measurable, how many bytes
//! arrived. Both only ever grow, so the display never jumps backwards.

use serde::Serialize;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Downloads so far in this build; sent with every progress event once the
/// first download started.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgress {
    /// Files fetched (or being fetched) so far.
    pub files: u32,
    /// Bytes that arrived so far; `None` where they can't be measured.
    pub bytes: Option<u64>,
}

/// How often the size of the download target is measured while downloading.
pub const SAMPLE_EVERY: Duration = Duration::from_millis(500);

/// Aggregates download events and size samples into a [`DownloadProgress`].
#[derive(Debug, Default)]
pub struct DownloadTracker {
    files: u32,
    /// Size of the download target before the first download.
    baseline: Option<u64>,
    bytes: Option<u64>,
    /// A download is running (no other stage was reported since).
    active: bool,
    last_sample: Option<Instant>,
}

impl DownloadTracker {
    /// The engine started fetching one more file.
    pub fn file_started(&mut self) {
        self.files += 1;
        self.active = true;
    }

    /// The engine moved on to something else (typesetting, writing the PDF).
    pub fn paused(&mut self) {
        self.active = false;
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Records the current total size of the download target (e.g. the
    /// package cache). The first sample is the baseline; later ones count
    /// what was added since. Never goes down: engines delete temporary files.
    pub fn observe_size(&mut self, total: u64) {
        let Some(base) = self.baseline else {
            self.baseline = Some(total);
            return;
        };
        let added = total.saturating_sub(base);
        // Stay "unknown" until something arrived, so nothing shows "0 B".
        if added > 0 || self.bytes.is_some() {
            self.bytes = Some(self.bytes.map_or(added, |b| b.max(added)));
        }
    }

    /// Adds bytes counted directly while streaming (Typst).
    pub fn set_streamed(&mut self, bytes: u64) {
        self.bytes = Some(self.bytes.map_or(bytes, |b| b.max(bytes)));
    }

    /// True when it's time for the next size sample.
    pub fn sample_due(&mut self, now: Instant) -> bool {
        if self.last_sample.is_some_and(|t| now.duration_since(t) < SAMPLE_EVERY) {
            return false;
        }
        self.last_sample = Some(now);
        true
    }

    /// `None` until the first file was requested, so builds without
    /// downloads show no download indicator at all.
    pub fn summary(&self) -> Option<DownloadProgress> {
        (self.files > 0).then_some(DownloadProgress { files: self.files, bytes: self.bytes })
    }
}

/// Total size of the regular files below `dir` (not following links).
/// Missing or unreadable entries count as empty.
pub fn dir_size(dir: &Path) -> u64 {
    let mut total = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        for e in entries.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                stack.push(e.path());
            } else if ft.is_file() {
                total += e.metadata().map(|m| m.len()).unwrap_or(0);
            }
        }
    }
    total
}

/// Wraps a download stream and adds every byte read to a shared counter.
pub struct CountingReader<R> {
    inner: R,
    count: Arc<AtomicU64>,
}

impl<R> CountingReader<R> {
    pub fn new(inner: R, count: Arc<AtomicU64>) -> Self {
        Self { inner, count }
    }
}

impl<R: Read> Read for CountingReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.count.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_downloaded_means_no_indicator() {
        let mut t = DownloadTracker::default();
        t.observe_size(1000);
        t.observe_size(5000);
        assert_eq!(t.summary(), None);
    }

    #[test]
    fn counts_files_and_bytes_since_baseline() {
        let mut t = DownloadTracker::default();
        t.observe_size(10_000); // cache before the first download
        t.file_started();
        assert_eq!(t.summary(), Some(DownloadProgress { files: 1, bytes: None }));
        t.observe_size(12_500);
        t.file_started();
        t.observe_size(20_000);
        assert_eq!(t.summary(), Some(DownloadProgress { files: 2, bytes: Some(10_000) }));
    }

    #[test]
    fn bytes_never_go_down() {
        let mut t = DownloadTracker::default();
        t.observe_size(0);
        t.file_started();
        t.observe_size(8_000); // e.g. a temporary file during format generation
        t.observe_size(3_000); // … deleted again
        assert_eq!(t.summary().unwrap().bytes, Some(8_000));
        t.observe_size(9_000);
        assert_eq!(t.summary().unwrap().bytes, Some(9_000));
        // A cache cleaned by something else doesn't underflow.
        let mut t = DownloadTracker::default();
        t.observe_size(5_000);
        t.file_started();
        t.observe_size(1_000);
        assert_eq!(t.summary().unwrap().bytes, None);
    }

    #[test]
    fn streamed_bytes_are_monotonic() {
        let mut t = DownloadTracker::default();
        t.file_started();
        t.set_streamed(400);
        t.set_streamed(300);
        assert_eq!(t.summary().unwrap().bytes, Some(400));
    }

    #[test]
    fn active_until_another_stage() {
        let mut t = DownloadTracker::default();
        assert!(!t.is_active());
        t.file_started();
        assert!(t.is_active());
        t.paused();
        assert!(!t.is_active());
        assert_eq!(t.summary().unwrap().files, 1, "the count stays after pausing");
    }

    #[test]
    fn samples_are_throttled() {
        let mut t = DownloadTracker::default();
        let t0 = Instant::now();
        assert!(t.sample_due(t0));
        assert!(!t.sample_due(t0 + Duration::from_millis(100)));
        assert!(t.sample_due(t0 + SAMPLE_EVERY));
    }

    #[test]
    fn dir_size_sums_nested_files() {
        let d = std::env::temp_dir().join(format!("kerntex-dirsize-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("files/ab")).unwrap();
        std::fs::write(d.join("index"), [0u8; 100]).unwrap();
        std::fs::write(d.join("files/ab/cdef"), [0u8; 250]).unwrap();
        assert_eq!(dir_size(&d), 350);
        assert_eq!(dir_size(&d.join("missing")), 0);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn counting_reader_counts() {
        let n = Arc::new(AtomicU64::new(0));
        let mut r = CountingReader::new(&b"hello world"[..], n.clone());
        let mut out = Vec::new();
        r.read_to_end(&mut out).unwrap();
        assert_eq!(n.load(Ordering::Relaxed), 11);
    }
}
