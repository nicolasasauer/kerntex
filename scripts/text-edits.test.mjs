// node --test scripts/
// Quick-fix edits applied to the editor text (src/lib/textEdits.ts).
import { test } from "node:test";
import assert from "node:assert/strict";
import { applyEdits } from "../src/lib/textEdits.ts";

test("a fix computed from a file with Windows line endings applies to the editor text", () => {
  // As Rust computes it from `\usepackage[utf8]{inputenc}\r\n` on disk: the whole line.
  const editor = "\\documentclass{article}\n\\usepackage[utf8]{inputenc}\n\\begin{document}\n";
  const edit = { line: 2, column: 1, endLine: 3, endColumn: 1, old: "\\usepackage[utf8]{inputenc}\r\n", new: "" };
  assert.equal(applyEdits(editor, [edit]), "\\documentclass{article}\n\\begin{document}\n");
});

test("an option list over two CRLF lines", () => {
  const editor = "\\usepackage[pdftex,\n  final]{graphicx}\n";
  const edit = { line: 1, column: 13, endLine: 2, endColumn: 3, old: "pdftex,\r\n  ", new: "" };
  assert.equal(applyEdits(editor, [edit]), "\\usepackage[final]{graphicx}\n");
});

test("unchanged behaviour: columns are UTF-16, stale or overlapping edits are refused", () => {
  const editor = "😀 Ärger \\foo\n";
  assert.equal(applyEdits(editor, [{ line: 1, column: 10, old: "\\foo", new: "\\bar" }]), "😀 Ärger \\bar\n");
  assert.equal(applyEdits(editor, [{ line: 1, column: 10, old: "\\baz", new: "" }]), null);
  assert.equal(applyEdits(editor, [{ line: 9, column: 1, old: "x", new: "" }]), null);
  assert.equal(applyEdits("abcdef", [{ line: 1, column: 1, old: "abc", new: "" }, { line: 1, column: 2, old: "bc", new: "" }]), null);
});
