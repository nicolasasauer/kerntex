// node --test scripts/
// Bold and italic (Mod+B, Mod+I): src/lib/latex/emphasis.ts.
import { test } from "node:test";
import assert from "node:assert/strict";
import { emphasisMarks, toggleEmphasis } from "../src/lib/latex/emphasis.ts";

/** Applies the edit; the selection afterwards is shown between [ and ]. */
function run(doc, path, kind) {
  const from = doc.indexOf("[");
  const to = doc.indexOf("]") - 1;
  const text = doc.replace("[", "").replace("]", "");
  const e = toggleEmphasis(text, from, to, emphasisMarks(path, kind));
  const out = text.slice(0, e.from) + e.insert + text.slice(e.to);
  return out.slice(0, e.selFrom) + "[" + out.slice(e.selFrom, e.selTo) + "]" + out.slice(e.selTo);
}

test("marks by file type", () => {
  assert.deepEqual(emphasisMarks("a/main.tex", "bold"), ["\\textbf{", "}"]);
  assert.deepEqual(emphasisMarks("main.TEX", "italic"), ["\\emph{", "}"]);
  assert.deepEqual(emphasisMarks("main.typ", "bold"), ["*", "*"]);
  assert.deepEqual(emphasisMarks("main.typ", "italic"), ["_", "_"]);
  assert.equal(emphasisMarks("refs.bib", "bold"), null);
  assert.equal(emphasisMarks("notes.md", "italic"), null);
});

test("wraps the selection and keeps the text selected", () => {
  assert.equal(run("a [very] big", "x.tex", "bold"), "a \\textbf{[very]} big");
  assert.equal(run("a [very] big", "x.tex", "italic"), "a \\emph{[very]} big");
  assert.equal(run("a [very] big", "x.typ", "bold"), "a *[very]* big");
  assert.equal(run("a [very] big", "x.typ", "italic"), "a _[very]_ big");
});

test("nothing selected: the cursor ends up between the marks", () => {
  assert.equal(run("a [] b", "x.tex", "bold"), "a \\textbf{[]} b");
  assert.equal(run("[]", "x.typ", "italic"), "_[]_");
});

test("pressed again, the marks come off", () => {
  assert.equal(run("a \\textbf{[very]} big", "x.tex", "bold"), "a [very] big");
  assert.equal(run("a [\\textbf{very}] big", "x.tex", "bold"), "a [very] big");
  assert.equal(run("a *[very]* big", "x.typ", "bold"), "a [very] big");
  assert.equal(run("a \\textbf{[]} b", "x.tex", "bold"), "a [] b");
  // Bold inside italic is another command: it is added, not swapped.
  assert.equal(run("a \\emph{[very]} big", "x.tex", "bold"), "a \\emph{\\textbf{[very]}} big");
});

test("marks that belong to two commands stay", () => {
  // \textbf{a} and \textbf{b}: the selection between them is not inside one command.
  assert.equal(run("\\textbf{[a} and \\textbf{b]}", "x.tex", "bold"), "\\textbf{\\textbf{[a} and \\textbf{b]}}");
  assert.equal(run("[\\textbf{a} and \\textbf{b}]", "x.tex", "bold"), "\\textbf{[\\textbf{a} and \\textbf{b}]}");
});
