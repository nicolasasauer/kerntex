// node --test scripts/
// Packages loaded in files the preamble \input's count for the missing-package
// check (src/lib/latex/packages.ts).
import { test } from "node:test";
import assert from "node:assert/strict";
import { findMissingPackages, preambleIncludes, packageLoads } from "../src/lib/latex/packages.ts";

const main = "\\documentclass{thesisclass}\n\\input{macros}\n\\usepackage{mystyle}\n\\begin{document}\n\\printbibliography\n\\end{document}\n";
const macros = "\\usepackage[style=numeric,\n backend=bibtex]{biblatex}\n\\addbibresource{references.bib}\n";

test("finds \\input'ed files and local .sty packages, relative to the main folder", () => {
  const files = new Set(["thesis/macros.tex", "thesis/mystyle.sty", "thesis/main.tex"]);
  assert.deepEqual(preambleIncludes(main, "thesis", (p) => files.has(p)), ["thesis/macros.tex", "thesis/mystyle.sty"]);
  assert.deepEqual(preambleIncludes("% \\input{macros}\n\\input sections/a.tex", "", () => true), ["sections/a.tex", "sections/a.tex.tex"]);
});

test("a package loaded in an included file isn't reported missing", () => {
  assert.equal(findMissingPackages(main).map((m) => m.pkg).join(), "biblatex");
  assert.deepEqual(findMissingPackages(main, main, macros), []);
  // An included chapter, with the main file as preamble source.
  assert.deepEqual(findMissingPackages("\\printbibliography", main, macros), []);
});

test("packageLoads: lines and whether options are given", () => {
  assert.deepEqual(packageLoads(macros, "biblatex"), [{ line: 1, options: true }]);
  assert.deepEqual(packageLoads("x\n\\usepackage{a,biblatex}\n% \\usepackage{biblatex}\n\\usepackage[]{biblatex}", "biblatex"), [
    { line: 2, options: false },
    { line: 4, options: false },
  ]);
});
