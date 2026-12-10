// node --test scripts/
// Where "Add \usepackage{…}" inserts its line (src/lib/latex/packages.ts).
import { test } from "node:test";
import assert from "node:assert/strict";
import { usepackageInsertPos } from "../src/lib/latex/packages.ts";

const insert = (doc) => {
  const p = usepackageInsertPos(doc);
  return doc.slice(0, p) + "\n\\usepackage{graphicx}" + doc.slice(p);
};

test("after a \\usepackage whose options span several lines, not inside them", () => {
  const doc = "\\documentclass{article}\n\\usepackage[colorlinks=true,\n  linkcolor=blue]{hyperref}\n\\begin{document}\nx\n\\end{document}\n";
  assert.equal(
    insert(doc),
    "\\documentclass{article}\n\\usepackage[colorlinks=true,\n  linkcolor=blue]{hyperref}\n\\usepackage{graphicx}\n\\begin{document}\nx\n\\end{document}\n",
  );
});

test("after a multi-line \\documentclass when there is no \\usepackage", () => {
  const doc = "\\documentclass[a4paper,\n  11pt]{article}\n\\begin{document}\n";
  assert.equal(insert(doc), "\\documentclass[a4paper,\n  11pt]{article}\n\\usepackage{graphicx}\n\\begin{document}\n");
});

test("one-line commands, braces in options and comments", () => {
  assert.equal(
    insert("\\documentclass{article}\n\\usepackage{amsmath} % maths\n\\usepackage[font={small,it}]{caption}\n\\begin{document}"),
    "\\documentclass{article}\n\\usepackage{amsmath} % maths\n\\usepackage[font={small,it}]{caption}\n\\usepackage{graphicx}\n\\begin{document}",
  );
  assert.equal(
    insert("\\documentclass{article}\n\\usepackage[% options\n  ngerman]{babel}\n\\begin{document}"),
    "\\documentclass{article}\n\\usepackage[% options\n  ngerman]{babel}\n\\usepackage{graphicx}\n\\begin{document}",
  );
});
