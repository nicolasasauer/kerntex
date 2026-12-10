// Overall package-download progress during a compile (Tectonic's first run,
// new packages, Typst packages). The backend counts files and measures bytes;
// no engine announces a total, so there is no percentage — see core/downloads.rs.
import type { DownloadProgress } from "./types";

const UNITS = ["KB", "MB", "GB"];

/** "740 KB", "3.4 MB", "128 MB": one decimal only while it's informative, so the width stays calm. */
export function formatBytes(bytes: number): string {
  if (bytes < 1024) return "< 1 KB";
  let v = bytes / 1024;
  let i = 0;
  while (v >= 1024 && i < UNITS.length - 1) {
    v /= 1024;
    i++;
  }
  const digits = i > 0 && v < 100 ? 1 : 0;
  return `${v.toFixed(digits)} ${UNITS[i]}`;
}

/** "1 file", "12 files · 3.4 MB" */
export function downloadSummary(d: DownloadProgress): string {
  const files = `${d.files} file${d.files === 1 ? "" : "s"}`;
  return d.bytes != null && d.bytes > 0 ? `${files} · ${formatBytes(d.bytes)}` : files;
}

/** The newer of two reports; counts never go back (events can't arrive out of order today, but stay safe). */
export function mergeDownloads(prev: DownloadProgress | null, next: DownloadProgress | null | undefined): DownloadProgress | null {
  if (!next) return prev;
  if (!prev) return next;
  const bytes = prev.bytes == null ? next.bytes : next.bytes == null ? prev.bytes : Math.max(prev.bytes, next.bytes);
  return { files: Math.max(prev.files, next.files), bytes };
}
