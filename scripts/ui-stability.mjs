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

test("Screen readers can find their way: landmarks, a heading, an editor named after its file", async () => {
  for (const query of ["", "?demo"]) {
    let page;
    if (query) page = await open({ query });
    else {
      // The start screen never builds, so don't wait for one.
      const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, locale: "en-US" });
      await context.addInitScript(() => localStorage.setItem("kerntex.settings.v1", JSON.stringify({ welcomed: true })));
      page = await context.newPage();
      await page.goto(`${BASE}/`);
      await page.getByRole("heading", { name: "KernTeX" }).waitFor();
    }
    assert.equal(await page.getByRole("main").count(), 1, `${query || "start"}: one <main>`);
    assert.equal(await page.getByRole("heading", { level: 1 }).count(), 1, `${query || "start"}: one level-one heading`);
    assert.equal(await page.getByRole("banner").count(), 1, `${query || "start"}: the toolbar is the banner`);
    if (query) {
      assert.equal(await page.getByRole("complementary", { name: "Project sidebar" }).count(), 1, "the sidebar is a named landmark");
      assert.equal(await page.getByRole("textbox", { name: "Editor: main.tex" }).count(), 1, "the editor is named after the open file");
      await page.locator("[role=tree] button.row", { hasText: "references.bib" }).click();
      await page.getByRole("textbox", { name: "Editor: references.bib" }).waitFor({ timeout: 3000 }).catch(() => assert.fail("the editor's name didn't follow the open file"));
    }
    await page.context().close();
  }
});

/**
 * Static checks on every screen: names, target sizes, contrast, truncation,
 * horizontal scroll and script errors (docs/ui-quality-checklist.md §5, §8, §9, §12).
 * Runs inside the page; returns a list of problems.
 */
function audit() {
  const problems = [];
  const visible = (el) => {
    const r = el.getBoundingClientRect();
    const s = getComputedStyle(el);
    return r.width > 0 && r.height > 0 && s.visibility !== "hidden" && s.display !== "none" && r.bottom > 0 && r.right > 0 && r.top < innerHeight && r.left < innerWidth;
  };
  const name = (el) => (el.getAttribute("aria-label") || el.textContent || el.title || "").trim().replace(/\s+/g, " ");
  const describe = (el) => `${el.tagName.toLowerCase()}${el.className && typeof el.className === "string" ? "." + el.className.trim().split(/\s+/).filter((c) => !c.startsWith("svelte-")).join(".") : ""} "${name(el).slice(0, 30)}"`;
  // Content, not chrome: the editor text, the PDF and its link overlays.
  const content = (el) => el.closest(".cm-editor, .pdf .page, .pdflink, .textLayer, .annotationLayer");
  const controls = [...document.querySelectorAll("button, a[href], input, select, textarea, [role=tab], [role=radio], [role=menuitem]")].filter((el) => visible(el) && !content(el));

  for (const el of controls) {
    if (!name(el) && !el.labels?.length && !el.getAttribute("aria-labelledby") && !el.getAttribute("placeholder")) problems.push(`no accessible name: ${describe(el)}`);
    const r = el.getBoundingClientRect();
    // WCAG 2.5.8: 24 × 24 px, except links inside a sentence and native switches.
    const inline = getComputedStyle(el).display === "inline" || el.closest("p");
    if ((r.width < 24 || r.height < 24) && !inline && !el.classList.contains("switch") && el.type !== "checkbox" && el.type !== "radio" && el.type !== "range")
      problems.push(`target ${Math.round(r.width)}×${Math.round(r.height)} px: ${describe(el)}`);
  }

  // Truncated text needs a tooltip somewhere up the tree.
  for (const el of document.querySelectorAll("body *")) {
    if (el.children.length || !visible(el) || content(el)) continue;
    const s = getComputedStyle(el);
    if (s.textOverflow === "ellipsis" && el.scrollWidth > el.clientWidth + 1 && !el.closest("[title]")) problems.push(`truncated without tooltip: ${describe(el)}`);
  }

  // Text contrast against the blended background behind it (WCAG 1.4.3).
  const rgb = (c) => (c.match(/[\d.]+/g) || []).map(Number);
  const lum = ([r, g, b]) => [r, g, b].map((v) => ((v /= 255) <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4)).reduce((a, v, i) => a + v * [0.2126, 0.7152, 0.0722][i], 0);
  const background = (el) => {
    const layers = [];
    for (let e = el; e; e = e.parentElement) {
      const c = rgb(getComputedStyle(e).backgroundColor);
      if (c.length >= 3 && (c[3] ?? 1) > 0) {
        layers.push(c);
        if ((c[3] ?? 1) >= 1) break;
      }
    }
    return layers.reverse().reduce((base, c) => base.map((v, i) => v * (1 - (c[3] ?? 1)) + c[i] * (c[3] ?? 1)), [255, 255, 255]);
  };
  for (const el of document.querySelectorAll("body *")) {
    if (![...el.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim()) || !visible(el) || content(el)) continue;
    if (el.closest(":disabled, .generated, [aria-hidden=true], .cm-gutters")) continue;
    let o = 1;
    for (let e = el; e; e = e.parentElement) o *= +getComputedStyle(e).opacity;
    if (o < 0.99) continue;
    const s = getComputedStyle(el);
    const bg = background(el);
    const fg = rgb(s.color);
    const a = fg[3] ?? 1;
    const f = fg.slice(0, 3).map((v, i) => v * a + bg[i] * (1 - a));
    const [l1, l2] = [lum(f), lum(bg)];
    const ratio = (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
    const large = parseFloat(s.fontSize) >= 18.66 || (parseFloat(s.fontSize) >= 14 && +s.fontWeight >= 700);
    if (ratio < (large ? 3 : 4.5) - 0.05) problems.push(`contrast ${ratio.toFixed(2)}:1: ${describe(el)}`);
  }

  if (document.documentElement.scrollWidth > innerWidth || document.body.scrollWidth > innerWidth) problems.push("horizontal page scroll");
  return [...new Set(problems)];
}

test("Every screen: names, target sizes, contrast, truncation, no horizontal scroll, no script errors", async () => {
  const failures = [];
  const modes = [
    { id: "start", query: "", noBuild: true },
    { id: "demo", query: "?demo" },
    { id: "problems", query: "?demo=problems", settings: { layout: { problemsOpen: true, problems: 220 } } },
    { id: "typst", query: "?demo=typst" },
    { id: "agent", query: "?demo=agent", settings: { mcpEnabled: true } },
  ];
  for (const mode of modes)
    for (const theme of ["light", "dark"])
      for (const width of [700, 1280]) {
        const context = await browser.newContext({ viewport: { width, height: 760 }, colorScheme: theme, locale: "en-US", reducedMotion: "reduce" });
        await context.addInitScript((s) => localStorage.setItem("kerntex.settings.v1", JSON.stringify(s)), { theme, welcomed: true, ...mode.settings });
        const page = await context.newPage();
        const errors = [];
        page.on("pageerror", (e) => errors.push(`script error: ${e.message}`));
        await page.goto(`${BASE}/${mode.query}`);
        if (mode.noBuild) await page.waitForTimeout(800);
        else await idle(page);
        await page.addStyleTag({ content: ".toasts { display: none !important; }" });
        for (const p of [...errors, ...(await page.evaluate(audit))]) failures.push(`${mode.id} ${theme} ${width}px — ${p}`);
        await context.close();
      }
  assert.deepEqual(failures, [], `UI audit found ${failures.length} problem(s):\n  ${failures.join("\n  ")}`);
});
