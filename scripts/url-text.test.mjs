// node --test scripts/
// Crash reports are cut to fit a GitHub "new issue" URL (src/lib/urlText.ts).
import { test } from "node:test";
import assert from "node:assert/strict";
import { fitEncoded } from "../src/lib/urlText.ts";

test("measures the encoded length, not the characters", () => {
  const backtrace = "  at /a/b.rs:1:2\n".repeat(300); // ~5000 characters, ~3x when encoded
  const out = fitEncoded(backtrace, 6500, "\n… (cut)");
  assert.ok(encodeURIComponent(out).length <= 6500, `${encodeURIComponent(out).length}`);
  assert.ok(out.endsWith("… (cut)"));
  assert.ok(out.length > 1000, "keeps as much as fits");
});

test("short text and emoji stay intact", () => {
  assert.equal(fitEncoded("panicked at main.rs", 6500), "panicked at main.rs");
  const out = fitEncoded("😀".repeat(2000), 600, "");
  assert.doesNotThrow(() => encodeURIComponent(out), "no half surrogate pair");
});
