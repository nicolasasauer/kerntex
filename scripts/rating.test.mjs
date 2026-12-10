// node --test scripts/
// When KernTeX asks for a Store rating (src/lib/ratingRules.ts).
import { test } from "node:test";
import assert from "node:assert/strict";
import { markAsked, recordBuild, shouldAsk } from "../src/lib/ratingRules.ts";

const fresh = { builds: 0, days: [], asked: 0, done: false };

test("asks after five good builds on three days", () => {
  let s = fresh;
  for (const day of ["2026-12-01", "2026-12-02", "2026-12-02", "2026-12-03"]) s = recordBuild(s, day);
  assert.equal(shouldAsk(s), false, "only four builds");
  s = recordBuild(s, "2026-12-03");
  assert.equal(shouldAsk(s), true);
});

test("never twice on the same day: a second prompt needs three new days", () => {
  let s = fresh;
  for (const day of ["2026-12-01", "2026-12-02", "2026-12-03", "2026-12-03", "2026-12-03"]) s = recordBuild(s, day);
  s = markAsked(s);
  for (let i = 0; i < 10; i++) s = recordBuild(s, "2026-12-03");
  assert.equal(shouldAsk(s), false, "asked again minutes later");
  for (const day of ["2026-12-05", "2026-12-08", "2026-12-09"]) s = recordBuild(s, day);
  assert.equal(shouldAsk(s), true);
  assert.equal(shouldAsk(markAsked(s)), false, "at most twice");
});
