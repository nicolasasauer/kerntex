// node --test scripts/
// Stored settings are read safely (src/lib/settingsRules.ts).
import { test } from "node:test";
import assert from "node:assert/strict";
import { mergeStored } from "../src/lib/settingsRules.ts";

const defaults = {
  theme: "system",
  engine: "tectonic",
  autosaveDelayMs: 1500,
  fontSize: 14,
  autosave: true,
  pdfZoom: "fit-width",
  recent: [],
  shellEscapeProjects: [],
  layout: { tree: 240, side: "files" },
};

test("values of the wrong type, unknown choices and bad numbers fall back", () => {
  const s = mergeStored(defaults, {
    recent: null,
    autosaveDelayMs: -5,
    engine: "pdflatex",
    theme: 3,
    fontSize: "big",
    autosave: "yes",
    pdfZoom: Infinity,
    shellEscapeProjects: ["/a", 7],
    layout: { tree: "wide", side: "git" },
  });
  assert.deepEqual(s.recent, []);
  assert.equal(s.autosaveDelayMs, 300, "clamped, not autosave on every keystroke");
  assert.equal(s.engine, "tectonic");
  assert.equal(s.theme, "system");
  assert.equal(s.fontSize, 14);
  assert.equal(s.autosave, true);
  assert.equal(s.pdfZoom, "fit-width");
  assert.deepEqual(s.shellEscapeProjects, ["/a"]);
  assert.deepEqual(s.layout, { tree: 240, side: "git" });
});

test("good values, older objects and garbage", () => {
  const s = mergeStored(defaults, { engine: "latexmk", autosaveDelayMs: 2 ** 40, pdfZoom: 1.25, recent: [{ root: "/p", name: "p", openedAt: 1 }, null] });
  assert.equal(s.engine, "latexmk");
  assert.equal(s.autosaveDelayMs, 60000);
  assert.equal(s.pdfZoom, 1.25);
  assert.equal(s.recent.length, 1);
  assert.deepEqual(mergeStored(defaults, null), defaults);
  assert.deepEqual(mergeStored(defaults, "x"), defaults);
  assert.notEqual(mergeStored(defaults, {}).recent, defaults.recent, "a copy, not the defaults themselves");
});
