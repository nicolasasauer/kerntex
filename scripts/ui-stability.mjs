// UI stability tests: controls must not move when they are clicked, pressed, or
// when the state they show changes (docs/ui-quality-checklist.md, section 1).
// Runs the UI with the mock backend in Chromium:
//
//   npm run test:ui
//
// Needs Playwright with Chromium (see CONTRIBUTING.md, *Screenshots*). Set
// KERNTEX_URL to use a dev server that is already running (`npm run dev`).
// Not part of `npm run test:scripts`, which runs without a browser.

import { spawn } from "node:child_process";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { test, before, after } from "node:test";
import assert from "node:assert/strict";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const require = createRequire(import.meta.url);
const PORT = 1429;
const BASE = process.env.KERNTEX_URL ?? `http://localhost:${PORT}`;

/** Half a pixel: sub-pixel rounding, nothing a person would see. */
const TOLERANCE = 0.5;

let vite = null;
let browser;

before(async () => {
  const { chromium } = require("playwright");
  if (!process.env.KERNTEX_URL) {
    vite = spawn(process.execPath, [path.join(root, "node_modules/vite/bin/vite.js"), "--port", String(PORT), "--strictPort"], { cwd: root, stdio: ["ignore", "pipe", "pipe"] });
    await new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error("Vite didn't start within 30 s")), 30000);
      vite.stdout.on("data", (d) => {
        if (String(d).replace(/\x1b\[[0-9;]*m/g, "").includes("Local:")) {
          clearTimeout(timer);
          resolve();
        }
      });
      vite.on("exit", (code) => reject(new Error(`Vite exited with code ${code}`)));
    });
  }
  browser = await chromium.launch();
});

after(async () => {
  await browser?.close();
  vite?.kill();
});

async function open({ query = "?demo", width = 1280, height = 800, theme = "light", settings = {} } = {}) {
  // Real motion: transitions must not move things either, so reduced motion stays off.
  const context = await browser.newContext({ viewport: { width, height }, colorScheme: theme, locale: "en-US" });
  await context.addInitScript((s) => localStorage.setItem("kerntex.settings.v1", JSON.stringify(s)), { theme, welcomed: true, ...settings });
  const page = await context.newPage();
  await page.goto(`${BASE}/${query}`);
  if (query !== "?demo=firstrun") await idle(page);
  // Toasts come and go on their own; they are not under test.
  await page.addStyleTag({ content: ".toasts { display: none !important; }" });
  return page;
}

async function idle(page) {
  const done = () => page.waitForFunction(() => window.__kerntex?.status?.state === "done", null, { timeout: 20000 });
  await done();
  await page.waitForTimeout(400);
  await done();
}

/** Boxes of all elements matching each selector, keyed by selector and index. */
async function boxes(page, selectors) {
  return page.evaluate((sels) => {
    const out = {};
    for (const s of sels) {
      document.querySelectorAll(s).forEach((el, i) => {
        const r = el.getBoundingClientRect();
        if (r.width || r.height) out[`${s} #${i}`] = [r.x, r.y, r.width, r.height].map((v) => Math.round(v * 10) / 10);
      });
    }
    return out;
  }, selectors);
}

function assertSame(a, b, what) {
  const moved = Object.keys(a)
    .filter((k) => k in b && a[k].some((v, i) => Math.abs(v - b[k][i]) > TOLERANCE))
    .map((k) => `${k}: [${a[k]}] → [${b[k]}]`);
  assert.deepEqual(moved, [], `${what} moved:\n  ${moved.join("\n  ")}`);
}

const TOOLBAR = ["header button", "header .status-slot"];

test("Compile keeps its place through a whole build, first run included", async () => {
  for (const width of [1280, 760]) {
    const page = await open({ query: "?demo=firstrun", width });
    const compile = page.locator("header .compile");
    await page.waitForFunction(() => window.__kerntex?.status?.state === "running", null, { timeout: 10000 });
    const seen = new Set();
    const actions = new Set();
    // Sample the button (Stop while running, Compile after) every 50 ms until the build ends.
    while (true) {
      const st = await page.evaluate(() => window.__kerntex?.status?.state);
      const b = await compile.boundingBox();
      if (b) seen.add([b.x, b.y, b.width, b.height].map((v) => Math.round(v)).join(","));
      const a = await page.locator("header .actions").boundingBox();
      if (a) actions.add([a.x, a.width].map((v) => Math.round(v)).join(","));
      if (st === "done") break;
      await page.waitForTimeout(50);
    }
    assert.equal(seen.size, 1, `At ${width} px the Compile/Stop button had ${seen.size} positions: ${[...seen].join(" | ")}`);
    assert.equal(actions.size, 1, `At ${width} px the icons on the right moved: ${[...actions].join(" | ")}`);
    await page.context().close();
  }
});

test("Pressing a control doesn't change its size or position", async () => {
  const page = await open();
  const targets = ["header .compile", 'header [aria-label="Toggle theme"]', "header .palette-btn", 'header [aria-label="Settings"]', ".tree [role=tab]:nth-child(2)", ".problems .collapse"];
  for (const sel of targets) {
    const el = page.locator(sel).first();
    const a = await el.boundingBox();
    await page.mouse.move(a.x + a.width / 2, a.y + a.height / 2);
    await page.mouse.down();
    await page.waitForTimeout(200); // longer than any press transition
    const b = await el.boundingBox();
    // Release elsewhere, so the press doesn't become a click.
    await page.mouse.move(2, 400);
    await page.mouse.up();
    assertSame({ [sel]: [a.x, a.y, a.width, a.height] }, { [sel]: [b.x, b.y, b.width, b.height] }, `Pressed ${sel}`);
  }
  await page.context().close();
});

test("Toggles and tabs stay put when their state changes", async () => {
  for (const theme of ["light", "dark"]) {
    const page = await open({ theme, query: "?demo=problems" });
    const clicks = [
      ['header [aria-label="Toggle theme"]', TOOLBAR],
      ['header [aria-label="Toggle theme"]', TOOLBAR],
      ['[aria-label="Toggle generated files"]', [...TOOLBAR, ".tree [role=tab]", ".tree .head button"]],
      ['[aria-label="Toggle generated files"]', [...TOOLBAR, ".tree [role=tab]", ".tree .head button"]],
      // Files ↔ Git: the tab strip must look the same on both tabs.
      [".tree [role=tab]:nth-child(2)", [...TOOLBAR, ".tree [role=tab]"]],
      [".tree [role=tab]:nth-child(1)", [...TOOLBAR, ".tree [role=tab]"]],
      // The panel toggles change the layout below the toolbar, never the toolbar itself.
      ['header [aria-label="Toggle PDF preview"]', TOOLBAR],
      ['header [aria-label="Toggle PDF preview"]', TOOLBAR],
      ['header [aria-label="Toggle file tree"]', TOOLBAR],
      ['header [aria-label="Toggle file tree"]', TOOLBAR],
    ];
    for (const [sel, watch] of clicks) {
      const a = await boxes(page, [...watch, sel]);
      await page.locator(sel).first().click();
      await page.waitForTimeout(350);
      const b = await boxes(page, [...watch, sel]);
      assertSame(a, b, `${theme}: after clicking ${sel}, something`);
    }
    await page.context().close();
  }
});

test("Problems panel: view tabs and filters keep their boxes when selected", async () => {
  const page = await open({ query: "?demo=problems", settings: { layout: { problemsOpen: true, problems: 220 } } });
  const watch = [".problems .collapse", ".problems [role=tab]", ".problems .seg button"];
  const panelTop = async () => (await page.locator("section.problems").boundingBox()).y;
  for (const name of ["Errors", "Warnings", "Info", "All"]) {
    const a = await boxes(page, watch);
    await page.locator(".problems .seg button", { hasText: name }).click();
    await page.waitForTimeout(250);
    assertSame(a, await boxes(page, watch), `Filter "${name}": the panel header`);
  }
  // Switching views: the tabs themselves never move (the panel may grow for Build details).
  for (const name of ["Raw log", "Problems", "Build details", "Problems"]) {
    const top = await panelTop();
    const a = await boxes(page, [".problems [role=tab]"]);
    await page.locator(".problems [role=tab]", { hasText: name }).click();
    await page.waitForTimeout(250);
    const dy = (await panelTop()) - top;
    const b = Object.fromEntries(Object.entries(await boxes(page, [".problems [role=tab]"])).map(([k, v]) => [k, [v[0], v[1] - dy, v[2], v[3]]]));
    assertSame(a, b, `View "${name}": the view tabs`);
  }
  await page.context().close();
});

test("Settings: the theme switch keeps its segments in place", async () => {
  const page = await open();
  await page.keyboard.press("Control+,");
  const seg = "[role=dialog] #theme button";
  await page.locator(seg).first().waitFor();
  await page.waitForTimeout(400); // let the dialog finish opening
  for (const name of ["Dark", "Light", "System"]) {
    const a = await boxes(page, [seg, "[role=dialog]"]);
    await page.locator(seg, { hasText: name }).click();
    await page.waitForTimeout(300);
    assertSame(a, await boxes(page, [seg, "[role=dialog]"]), `Theme "${name}": the switch or the dialog`);
  }
  await page.context().close();
});
