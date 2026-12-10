// node --test scripts/
// Download progress shown while compiling (src/lib/downloads.ts).
import { test } from "node:test";
import assert from "node:assert/strict";
import { downloadSummary, formatBytes, mergeDownloads } from "../src/lib/downloads.ts";

test("formats sizes calmly", () => {
  assert.equal(formatBytes(0), "< 1 KB");
  assert.equal(formatBytes(1023), "< 1 KB");
  assert.equal(formatBytes(1024), "1 KB");
  assert.equal(formatBytes(740 * 1024 + 300), "740 KB");
  assert.equal(formatBytes(3.42 * 1024 * 1024), "3.4 MB");
  assert.equal(formatBytes(128.4 * 1024 * 1024), "128 MB");
  assert.equal(formatBytes(1.25 * 1024 ** 3), "1.3 GB");
});

test("summarises files and bytes", () => {
  assert.equal(downloadSummary({ files: 1, bytes: null }), "1 file");
  assert.equal(downloadSummary({ files: 12, bytes: 0 }), "12 files");
  assert.equal(downloadSummary({ files: 12, bytes: 3.4 * 1024 * 1024 }), "12 files · 3.4 MB");
});

test("never goes backwards", () => {
  assert.equal(mergeDownloads(null, null), null);
  assert.deepEqual(mergeDownloads(null, { files: 1, bytes: null }), { files: 1, bytes: null });
  // A later step without download info keeps the last count.
  assert.deepEqual(mergeDownloads({ files: 3, bytes: 500 }, null), { files: 3, bytes: 500 });
  assert.deepEqual(mergeDownloads({ files: 3, bytes: 500 }, { files: 2, bytes: 400 }), { files: 3, bytes: 500 });
  assert.deepEqual(mergeDownloads({ files: 3, bytes: 500 }, { files: 4, bytes: null }), { files: 4, bytes: 500 });
  assert.deepEqual(mergeDownloads({ files: 3, bytes: null }, { files: 4, bytes: 900 }), { files: 4, bytes: 900 });
});
