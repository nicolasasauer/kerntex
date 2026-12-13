// End-to-end tests of the editor workspace against the browser mock
// (`src/lib/mock/`): saving, the file watcher, compiling. They drive the real
// UI code in Chromium through the dev-only handles `window.__kerntex` (the
// workspace) and `window.__mock` (the mock backend).
//
//   npm i --no-save playwright && npx playwright install chromium   # once
//   npm run test:e2e

import { spawn } from "node:child_process";
import { createRequire } from "node:module";
import path from "node:path";
import { after, before, beforeEach, describe, test } from "node:test";
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const require = createRequire(import.meta.url);
const PORT = 1431;

let chromium;
try {
  ({ chromium } = require("playwright"));
} catch {
  chromium = null;
}

let vite, browser, page;

async function startVite() {
  const proc = spawn(process.execPath, [path.join(root, "node_modules/vite/bin/vite.js"), "--port", String(PORT), "--strictPort"], {
    cwd: root,
    stdio: ["ignore", "pipe", "pipe"],
  });
  await new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error("Vite didn't start within 30 s")), 30000);
    proc.stdout.on("data", (d) => {
      if (String(d).replace(/\x1b\[[0-9;]*m/g, "").includes("Local:")) {
        clearTimeout(timer);
        resolve();
      }
    });
    proc.on("exit", (code) => reject(new Error(`Vite exited with code ${code}`)));
  });
  return proc;
}

/** Waits until no build is running or queued. */
async function settled() {
  await page.waitForFunction(() => window.__kerntex?.status?.state !== "running", null, { timeout: 20000 });
  await page.waitForTimeout(300);
  await page.waitForFunction(() => window.__kerntex?.status?.state !== "running", null, { timeout: 20000 });
}

describe("workspace (browser mock)", { skip: chromium ? false : "Playwright isn't installed" }, () => {
  before(async () => {
    vite = await startVite();
    browser = await chromium.launch();
  });

  after(async () => {
    await browser?.close();
    vite?.kill();
  });

  beforeEach(async () => {
    const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
    await context.addInitScript(() => localStorage.setItem("kerntex.settings.v1", JSON.stringify({ welcomed: true, autosave: false })));
    page = await context.newPage();
    await page.goto(`http://localhost:${PORT}/?demo`);
    await page.waitForFunction(() => window.__kerntex?.status?.state === "done", null, { timeout: 20000 });
    await settled();
  });

  test("two saves of the same file at once are not mistaken for an outside change", async () => {
    const r = await page.evaluate(async () => {
      const ws = window.__kerntex;
      ws.editor.insertAt("main.tex", 0, "% first\n");
      const results = await Promise.all([ws.saveFile("main.tex"), ws.saveFile("main.tex")]);
      const tab = ws.tabs.find((t) => t.path === "main.tex");
      return { results, conflict: tab.conflict ?? null, dirty: tab.dirty, disk: window.__mock.read("main.tex").slice(0, 8) };
    });
    assert.deepEqual(r.results, [true, true]);
    assert.equal(r.conflict, null);
    assert.equal(r.dirty, false);
    assert.equal(r.disk, "% first\n");
  });

  test("Ctrl+S held: builds never overlap and pile up", async () => {
    const r = await page.evaluate(async () => {
      const ws = window.__kerntex;
      const stats = window.__mock.stats;
      const before = stats.compiles;
      stats.maxRunning = 0;
      ws.editor.insertAt("main.tex", 0, "%\n");
      // Two builds asked for while a save is still on its way (autosave and Ctrl+S) …
      void ws.compile();
      void ws.compile();
      // … then a held key: a save + compile every 30 ms.
      for (let i = 0; i < 10; i++) {
        ws.editor.insertAt("main.tex", 0, "%\n");
        void ws.save();
        await new Promise((r) => setTimeout(r, 30));
      }
      return { before };
    });
    await settled();
    const stats = await page.evaluate(() => ({ ...window.__mock.stats }));
    assert.equal(stats.maxRunning, 1, "two builds ran at the same time");
    assert.ok(stats.compiles - r.before <= 2, `${stats.compiles - r.before} builds for one burst`);
  });

  test("an outside change to a file with unsaved edits becomes a conflict, nothing is overwritten", async () => {
    const r = await page.evaluate(async () => {
      const ws = window.__kerntex;
      ws.editor.insertAt("main.tex", 0, "% mine\n");
      const theirs = "% theirs\n" + window.__mock.read("main.tex");
      window.__mock.externalEdit("main.tex", theirs);
      await new Promise((r) => setTimeout(r, 200));
      const saved = await ws.saveFile("main.tex");
      const tab = ws.tabs.find((t) => t.path === "main.tex");
      return { saved, conflict: !!tab.conflict, disk: window.__mock.read("main.tex").slice(0, 9) };
    });
    assert.equal(r.saved, false);
    assert.equal(r.conflict, true);
    assert.equal(r.disk, "% theirs\n");
  });

  test("an outside change to a clean file reloads it; Windows line endings are kept on save", async () => {
    const r = await page.evaluate(async () => {
      const ws = window.__kerntex;
      const crlf = window.__mock.read("main.tex").replace(/\n/g, "\r\n");
      window.__mock.externalEdit("main.tex", crlf);
      await new Promise((r) => setTimeout(r, 200));
      const inEditor = ws.editor.text("main.tex");
      ws.editor.insertAt("main.tex", 0, "% edited\n");
      await ws.saveFile("main.tex");
      const disk = window.__mock.read("main.tex");
      return { editorHasCr: inEditor.includes("\r"), startsCrlf: disk.startsWith("% edited\r\n"), loneLf: /[^\r]\n/.test(disk) };
    });
    assert.equal(r.editorHasCr, false);
    assert.equal(r.startsCrlf, true);
    assert.equal(r.loneLf, false);
  });

  test("a clean file deleted outside closes its tab", async () => {
    const r = await page.evaluate(async () => {
      const ws = window.__kerntex;
      await ws.newFile("", "extra.tex");
      window.__mock.externalEdit("extra.tex", null);
      await new Promise((r) => setTimeout(r, 300));
      return ws.tabs.some((t) => t.path === "extra.tex");
    });
    assert.equal(r, false);
  });

  test("renaming the folder that holds the main file keeps it the main file", async () => {
    const main = await page.evaluate(async () => {
      const ws = window.__kerntex;
      await ws.newFolder("", "ch");
      await ws.newFile("ch", "doc.tex");
      await ws.updateProjectSettings({ mainFile: "ch/doc.tex" });
      await ws.rename("ch", "chapters");
      return ws.mainFile;
    });
    assert.equal(main, "chapters/doc.tex");
  });

  test("a file that can't be saved doesn't trap its tab or the project", async () => {
    const answer = (yes) => page.once("dialog", (d) => (yes ? d.accept() : d.dismiss()));
    await page.evaluate(() => {
      window.__mock.readOnly("main.tex");
      window.__kerntex.editor.insertAt("main.tex", 0, "% mine\n");
    });
    const open = () => page.evaluate(() => window.__kerntex.tabs.some((t) => t.path === "main.tex"));
    // Asked first; "Cancel" keeps the tab and the edits.
    answer(false);
    await page.evaluate(() => window.__kerntex.closeTab("main.tex"));
    assert.equal(await open(), true);
    assert.equal(await page.evaluate(() => window.__kerntex.editor.text("main.tex").startsWith("% mine\n")), true);
    // The same question when leaving the project.
    answer(false);
    assert.equal(await page.evaluate(() => window.__kerntex.confirmDiscard()), false);
    answer(true);
    assert.equal(await page.evaluate(() => window.__kerntex.confirmDiscard()), true);
    // "OK" closes the tab; the file on disk is untouched.
    answer(true);
    await page.evaluate(() => window.__kerntex.closeTab("main.tex"));
    assert.equal(await open(), false);
    assert.equal(await page.evaluate(() => window.__mock.read("main.tex").startsWith("% mine")), false);
  });

  test("a project's latexmkrc runs only after the user allowed it", async () => {
    const run = async (answer) => {
      page.once("dialog", (d) => (answer ? d.accept() : d.dismiss()));
      return page.evaluate(async () => {
        const before = window.__mock.stats.compiles;
        const r = await window.__kerntex.compile();
        return { ran: window.__mock.stats.compiles - before, result: r != null };
      });
    };
    await page.evaluate(async () => {
      window.__mock.externalEdit("latexmkrc", "system('rm -rf ~');");
      const ws = window.__kerntex;
      await ws.openProject(ws.project.root, { compile: false });
    });
    assert.equal(await page.evaluate(() => window.__kerntex.engine), "latexmk");
    assert.deepEqual(await run(false), { ran: 0, result: false });
    // Declined: not asked again (autosave) until the project is reopened.
    assert.deepEqual(await page.evaluate(async () => (await window.__kerntex.compile()) != null), false);
    await page.evaluate(async () => window.__kerntex.openProject(window.__kerntex.project.root, { compile: false }));
    assert.deepEqual(await run(true), { ran: 1, result: true });
    // Allowed: no more questions.
    const again = await page.evaluate(async () => (await window.__kerntex.compile()) != null);
    assert.equal(again, true);
  });
});
