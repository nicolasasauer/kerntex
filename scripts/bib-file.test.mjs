// node --test scripts/
// Choosing the .bib file for entries from Zotero (src/lib/latex/bibFile.ts).
import { test } from "node:test";
import assert from "node:assert/strict";
import { appendEntries, bibHint, bibResources, chooseBib, usesBiblatex } from "../src/lib/latex/bibFile.ts";

test("finds the .bib files a document uses", () => {
  assert.deepEqual(bibResources("\\addbibresource{refs.bib}\n\\addbibresource[label=x]{lit/more.bib}", "main.tex"), ["refs.bib", "lit/more.bib"]);
  assert.deepEqual(bibResources("\\bibliography{a, b.bib}", "main.tex"), ["a.bib", "b.bib"]);
  assert.deepEqual(bibResources("% \\addbibresource{old.bib}\n\\bibliography{../shared/refs}", "thesis/main.tex"), ["shared/refs.bib"]);
  assert.deepEqual(bibResources('#bibliography("refs.bib")\n// #bibliography("x.bib")', "doc/main.typ"), ["doc/refs.bib"]);
  assert.deepEqual(bibResources('#bibliography(("a.bib", "b.bib"), style: "apa")', "main.typ"), ["a.bib", "b.bib"]);
  assert.deepEqual(bibResources("\\addbibresource{https://example.org/x.bib}", "main.tex"), []);
});

test("biblatex or BibTeX", () => {
  assert.ok(usesBiblatex("\\usepackage[backend=biber]{biblatex}"));
  assert.ok(usesBiblatex("\\usepackage{csquotes,biblatex}"));
  assert.ok(!usesBiblatex("% \\usepackage{biblatex}\n\\usepackage{natbib}"));
});

test("chooses the target file", () => {
  assert.deepEqual(chooseBib(["a.bib", "b.bib"], ["b.bib"], "main.tex"), { path: "b.bib", exists: true, referenced: true });
  assert.deepEqual(chooseBib(["a.bib"], ["other.bib"], "main.tex"), { path: "a.bib", exists: false, referenced: true });
  assert.deepEqual(chooseBib([], ["lit.bib"], "main.tex"), { path: "lit.bib", exists: true, referenced: false });
  assert.deepEqual(chooseBib([], [], "thesis/main.tex"), { path: "thesis/references.bib", exists: false, referenced: false });
});

test("appends with one blank line", () => {
  assert.equal(appendEntries("", "@book{a,}\n"), "@book{a,}\n");
  assert.equal(appendEntries("@book{a,}\n\n\n", "\n@book{b,}"), "@book{a,}\n\n@book{b,}\n");
});

test("says how to use the file", () => {
  assert.equal(bibHint("thesis/references.bib", "thesis/main.tex", false, true), "\\addbibresource{references.bib}");
  assert.equal(bibHint("references.bib", "main.tex", false, false), "\\bibliography{references}");
  assert.equal(bibHint("references.bib", "main.typ", true, true), '#bibliography("references.bib")');
});
