// node --test scripts/
// What the "Import from GitHub" dialog makes of a pasted address (src/lib/gitUrl.ts).
import { test } from "node:test";
import assert from "node:assert/strict";
import { cloneTarget } from "../src/lib/gitUrl.ts";

const url = (s) => cloneTarget(s)?.url;

test("owner/repo means GitHub", () => {
  assert.deepEqual(cloneTarget("nicolasasauer/kerntex"), { url: "https://github.com/nicolasasauer/kerntex.git", expanded: true });
  assert.equal(url("  you/thesis.git  "), "https://github.com/you/thesis.git");
  assert.equal(url("you/my-thesis_2025/"), "https://github.com/you/my-thesis_2025.git");
});

test("GitHub addresses without scheme, from the browser and from the Code button", () => {
  assert.equal(url("github.com/you/thesis"), "https://github.com/you/thesis.git");
  assert.equal(url("https://github.com/you/thesis"), "https://github.com/you/thesis.git");
  assert.equal(url("https://www.github.com/you/thesis/"), "https://github.com/you/thesis.git");
  assert.deepEqual(cloneTarget("https://github.com/you/thesis.git"), { url: "https://github.com/you/thesis.git", expanded: false });
});

test("a link into a repository leads to the repository", () => {
  assert.equal(url("https://github.com/you/thesis/tree/main/chapters"), "https://github.com/you/thesis.git");
  assert.equal(url("https://github.com/you/thesis/blob/main/main.tex#L12"), "https://github.com/you/thesis.git");
  assert.equal(url("https://github.com/you/thesis/issues?q=is%3Aopen"), "https://github.com/you/thesis.git");
});

test("other servers and forms stay as typed", () => {
  for (const s of [
    "https://gitlab.com/you/thesis.git",
    "https://git.overleaf.com/64a1b2c3d4e5f6",
    "git@github.com:you/thesis.git",
    "https://codeberg.org/you/thesis",
    "gitlab.com/thesis",
    "https://github.com/you/thesis/unknown-page/x",
    "https://github.com/you",
  ]) {
    assert.deepEqual(cloneTarget(s), { url: s, expanded: false }, s);
  }
});

test("an empty field gives nothing", () => {
  assert.equal(cloneTarget("   "), null);
});
