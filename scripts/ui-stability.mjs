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

test("Tab in the editor: people are told how to leave it, and can make Tab move focus", async () => {
  const page = await open();
  const editor = page.locator(".cm-content");
  assert.match((await editor.getAttribute("aria-description")) ?? "", /Escape, then Tab/, "the editor says how to leave it");
  const inEditor = () => page.evaluate(() => !!document.activeElement?.closest(".cm-editor"));
  const doc = () => page.evaluate(() => document.querySelector(".cm-content").textContent);
  // Escape, then Tab leaves without typing anything.
  await editor.click();
  const before = await doc();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Tab");
  assert.equal(await inEditor(), false, "Escape, then Tab moves focus out of the editor");
  assert.equal(await doc(), before, "and doesn't indent");
  // The command palette switches Tab to moving focus for good.
  await page.keyboard.press("Control+k");
  await page.getByRole("textbox", { name: "Search commands" }).fill("tab key moves focus");
  await page.keyboard.press("Enter");
  await page.locator("[role=dialog]").waitFor({ state: "detached" });
  await editor.click();
  for (let i = 0; i < 2; i++) {
    await page.keyboard.press("Tab");
    assert.equal(await inEditor(), false, `with the mode on, Tab #${i + 1} leaves the editor`);
    assert.equal(await doc(), before, "without indenting");
    await editor.click();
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

test("Narrow window (200 % zoom): the sidebar floats over the editor instead of squeezing it", async () => {
  const page = await open({ width: 700, height: 760 });
  const editorLeft = async () => (await page.locator("main .editor").boundingBox()).x;
  assert.equal(await page.locator("aside.tree").count(), 0, "with a file open, the editor gets the whole width");
  const left = await editorLeft();
  assert.ok(left < 10, `the editor starts at the left edge (x = ${left})`);
  await page.keyboard.press("Control+Shift+b");
  await page.locator("aside.tree.floating").waitFor();
  assert.equal(await editorLeft(), left, "opening the sidebar doesn't move the editor");
  assert.equal(await page.locator("main[inert]").count(), 1, "what's under the sidebar is out of reach, like under a dialog");
  await page.locator("aside.tree [role=treeitem]").first().focus();
  await page.keyboard.press("Escape");
  await page.locator("aside.tree").waitFor({ state: "detached" });
  assert.equal(await page.evaluate(() => document.activeElement?.getAttribute("aria-label")), "Toggle file tree", "Escape closes it and focus goes back to its button");
  assert.equal(await page.locator("main[inert]").count(), 0);
  await page.keyboard.press("Control+Shift+b");
  await page.locator("aside.tree [role=treeitem]", { hasText: "references.bib" }).click();
  await page.locator("aside.tree").waitFor({ state: "detached" });
  await page.context().close();
  // A wide window keeps the sidebar as a column.
  const wide = await open();
  assert.equal(await wide.locator("aside.tree:not(.floating)").count(), 1, "1280 px: the sidebar is a column");
  assert.equal(await wide.locator("main[inert]").count(), 0);
  await wide.context().close();
});

test("Android system font size 130 % and 200 %: nothing clipped, cut off or covered (A11Y-20)", async () => {
  // The Android app passes the system font size on to the web view (textZoom), which scales text but not
  // the layout. text-size-adjust in a mobile browser does the same, so it stands in for it here.
  const failures = [];
  for (const [width, height, device] of [[412, 915, "phone"], [900, 1200, "tablet"]])
    for (const scale of [130, 200])
      for (const view of device === "phone" ? ["start", "editor", "files", "pdf", "problems", "git"] : ["start", "editor"]) {
        const context = await browser.newContext({ viewport: { width, height }, isMobile: true, hasTouch: true, locale: "en-US", reducedMotion: "reduce" });
        await context.addInitScript((s) => {
          localStorage.setItem("kerntex.settings.v1", JSON.stringify({ welcomed: true }));
          document.addEventListener("DOMContentLoaded", () => document.head.append(Object.assign(document.createElement("style"), { textContent: `html { -webkit-text-size-adjust: ${s}%; text-size-adjust: ${s}%; }` })));
        }, scale);
        const page = await context.newPage();
        const errors = [];
        page.on("pageerror", (e) => errors.push(`script error: ${e.message}`));
        await page.goto(`${BASE}/?mobile${view === "start" ? "" : "&demo"}`);
        if (view === "start") await page.waitForTimeout(800);
        else await idle(page);
        await page.addStyleTag({ content: ".toasts { display: none !important; }" });
        if (!["start", "editor"].includes(view)) {
          await page.locator("nav.tabbar button").filter({ has: page.locator(".tl", { hasText: new RegExp(`^${view}$`, "i") }) }).click();
          await page.waitForTimeout(400);
        }
        for (const p of [...errors, ...(await page.evaluate(audit))]) failures.push(`${device} ${scale}% ${view} — ${p}`);
        await context.close();
      }
  assert.deepEqual(failures, [], `${failures.length} problem(s) with larger system text:\n  ${failures.join("\n  ")}`);
});

test("Touch: two fingers zoom the PDF, not the app (A11Y-13)", async () => {
  // The app itself doesn't pinch-zoom (meta viewport); the PDF does, around the fingers.
  const context = await browser.newContext({ viewport: { width: 900, height: 1100 }, hasTouch: true, isMobile: true, locale: "en-US" });
  await context.addInitScript(() => localStorage.setItem("kerntex.settings.v1", JSON.stringify({ welcomed: true })));
  const page = await context.newPage();
  await page.goto(`${BASE}/?mobile&demo`);
  await page.locator(".pdfview .scroller canvas").first().waitFor({ timeout: 20000 });
  await page.waitForTimeout(500);
  const zoom = () => page.locator(".pdfview select.zoom").inputValue();
  assert.equal(await zoom(), "fit-width");
  const box = await page.locator(".pdfview .scroller").boundingBox();
  const cx = box.x + box.width / 2;
  const cy = box.y + box.height / 2;
  const fingers = (d) => [{ x: cx - d, y: cy, id: 1 }, { x: cx + d, y: cy, id: 2 }];
  const cdp = await context.newCDPSession(page);
  await cdp.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: fingers(50) });
  for (let d = 60; d <= 150; d += 10) await cdp.send("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: fingers(d) });
  await cdp.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  await page.waitForFunction(() => document.querySelector(".pdfview select.zoom")?.value !== "fit-width", null, { timeout: 5000 }).catch(() => {});
  const after = await zoom();
  assert.ok(Number(after) > 1.2, `spreading two fingers zooms the PDF in (zoom is now ${after})`);
  assert.equal(await page.evaluate(() => visualViewport.scale), 1, "the app itself doesn't zoom");
  await context.close();
});

test("Screen readers hear how a build ended (a live region that is there before it starts)", async () => {
  const page = await open({ query: "?demo=problems" });
  // Mark the live regions that exist now: a region added together with its text is often not read out.
  await page.evaluate(() => document.querySelectorAll("[aria-live], [role=status], [role=alert]").forEach((e) => e.setAttribute("data-was-there", "")));
  await page.locator(".cm-content").click();
  await page.keyboard.press("Control+Enter");
  await page.waitForFunction(() => window.__kerntex?.status?.state === "running", null, { timeout: 10000 });
  await idle(page);
  const said = await page.evaluate(() =>
    [...document.querySelectorAll("[data-was-there]")]
      .filter((e) => e.isConnected && (e.getAttribute("aria-live") ?? (e.getAttribute("role") === "alert" ? "assertive" : "polite")) !== "off")
      .map((e) => e.textContent.trim())
      .filter(Boolean),
  );
  assert.ok(said.some((t) => /1 warning/i.test(t)), `No live region announced the result "1 warning"; live regions said: ${JSON.stringify(said)}`);
  await page.context().close();
});

test("Escape closes menus and dialogs and puts focus back where it was", async () => {
  const page = await open();
  const focused = () => page.evaluate(() => {
    const e = document.activeElement;
    return e && e !== document.body ? `${e.tagName.toLowerCase()} "${(e.getAttribute("aria-label") || e.textContent).trim().replace(/\s+/g, " ").slice(0, 30)}"` : "body";
  });
  const cases = [
    ["File menu", page.locator("header button.file"), (p) => p.keyboard.press("Enter"), "[role=menu]"],
    ["file tree context menu", page.locator("[role=tree] button.row", { hasText: "main.tex" }), (p) => p.keyboard.press("Shift+F10"), "[role=menu]"],
    ["command palette", page.locator(".cm-content"), (p) => p.keyboard.press("Control+k"), "[role=dialog]"],
    ["settings", page.locator(".cm-content"), (p) => p.keyboard.press("Control+,"), "[role=dialog]"],
  ];
  for (const [what, from, openIt, overlay] of cases) {
    await from.first().focus();
    const before = await focused();
    await openIt(page);
    await page.locator(overlay).first().waitFor({ timeout: 3000 }).catch(() => assert.fail(`${what} didn't open from the keyboard`));
    assert.ok(await page.evaluate((sel) => document.querySelector(sel)?.contains(document.activeElement), overlay), `${what}: focus didn't move into it`);
    await page.keyboard.press("Escape");
    await page.locator(overlay).waitFor({ state: "detached", timeout: 2000 });
    assert.equal(await focused(), before, `${what}: after Escape focus should be back on ${before}`);
  }
  await page.context().close();
});

/**
 * axe-core findings that are known and listed in docs/a11y-review-2026-12.md, as
 * [rule, part of the selector]. Each one is to be fixed; remove it here when it is.
 */
const AXE_KNOWN = [
  ["region", "Resize file tree"], // the sidebar splitter sits between <aside> and <main> (A11Y-12)
  // CodeMirror's scroller holds the contenteditable, which axe doesn't count as focusable.
  ["scrollable-region-focusable", ".cm-scroller"],
  // No pinch zoom for the whole app on Android, on purpose: the PDF zooms with two fingers (A11Y-13, accepted).
  ["meta-viewport", "meta"],
];

test("axe-core finds nothing new on any screen", async () => {
  let source;
  try {
    source = require("fs").readFileSync(require.resolve("axe-core/axe.min.js"), "utf8");
  } catch {
    assert.fail("axe-core is missing: npm i --no-save axe-core@4.14.0 (see CONTRIBUTING.md, *Screenshots*)");
  }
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
      for (const width of [640, 1280]) {
        const context = await browser.newContext({ viewport: { width, height: 760 }, colorScheme: theme, locale: "en-US", reducedMotion: "reduce" });
        await context.addInitScript((s) => localStorage.setItem("kerntex.settings.v1", JSON.stringify(s)), { theme, welcomed: true, ...mode.settings });
        const page = await context.newPage();
        await page.goto(`${BASE}/${mode.query}`);
        if (mode.noBuild) await page.waitForTimeout(800);
        else await idle(page);
        await page.addStyleTag({ content: ".toasts { display: none !important; }" });
        await page.addScriptTag({ content: source });
        const found = await page.evaluate(async () =>
          (await window.axe.run(document, { resultTypes: ["violations"] })).violations.flatMap((v) => v.nodes.map((n) => [v.id, n.target.join(" "), v.help])),
        );
        for (const [rule, target, help] of found)
          if (!AXE_KNOWN.some(([r, part]) => r === rule && target.includes(part))) failures.push(`${mode.id} ${theme} ${width}px — ${rule}: ${target} (${help})`);
        await context.close();
      }
  assert.deepEqual([...new Set(failures)], [], `axe-core found ${failures.length} problem(s):\n  ${[...new Set(failures)].join("\n  ")}`);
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
  // Inert content (under the floating sidebar) can't be reached on purpose, like the page under a dialog.
  const controls = [...document.querySelectorAll("button, a[href], input, select, textarea, [role=tab], [role=radio], [role=menuitem]")].filter((el) => visible(el) && !content(el) && !el.closest("[inert]"));

  for (const el of controls) {
    if (!name(el) && !el.labels?.length && !el.getAttribute("aria-labelledby") && !el.getAttribute("placeholder")) problems.push(`no accessible name: ${describe(el)}`);
    const r = el.getBoundingClientRect();
    // WCAG 2.5.8: 24 × 24 px, except links inside a sentence and native switches.
    const inline = getComputedStyle(el).display === "inline" || el.closest("p");
    if ((r.width < 24 || r.height < 24) && !inline && !el.classList.contains("switch") && el.type !== "checkbox" && el.type !== "radio" && el.type !== "range")
      problems.push(`target ${Math.round(r.width)}×${Math.round(r.height)} px: ${describe(el)}`);
  }

  // Text stays inside its box: a fixed height clips larger text (system font size on Android, WCAG 1.4.4).
  for (const el of document.querySelectorAll("button, select, input, [role=tab], li, .row")) {
    if (!visible(el) || content(el) || el.closest("[inert]")) continue;
    const box = el.getBoundingClientRect();
    if (el.tagName === "SELECT") {
      // A select's text can't be measured: its content box must hold a line of its font.
      const s = getComputedStyle(el);
      const inner = el.clientHeight - parseFloat(s.paddingTop) - parseFloat(s.paddingBottom);
      if (inner < parseFloat(s.fontSize) * 1.15) problems.push(`text taller than its box (${Math.round(inner)} px for ${s.fontSize} text): ${describe(el)}`);
      continue;
    }
    const range = document.createRange();
    for (const node of [...el.querySelectorAll("*"), el].flatMap((t) => [...t.childNodes]).filter((n) => n.nodeType === 3 && n.textContent.trim())) {
      range.selectNodeContents(node);
      const r = range.getBoundingClientRect();
      if (r.height && (r.top < box.top - 1 || r.bottom > box.bottom + 1)) {
        problems.push(`text sticks out of its box (${Math.round(r.height)} px text, ${Math.round(box.height)} px box): ${describe(el)}`);
        break;
      }
    }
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
    // The editor's own text counts too (line numbers, comments): only the PDF is someone else's colours.
    if (![...el.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim()) || !visible(el) || (content(el) && !el.closest(".cm-editor"))) continue;
    if (el.closest(":disabled, .generated, [aria-hidden=true]")) continue;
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
    // Only rounding tolerance: 4.45:1 is not 4.5:1.
    if (ratio < (large ? 3 : 4.5) - 0.005) problems.push(`contrast ${ratio.toFixed(2)}:1: ${describe(el)}`);
  }

  // Nothing cut off or covered (WCAG 1.4.10 reflow): outside a scrolling container, the middle of
  // every control must be on screen and the control must be what's there (not something on top of it).
  const scrolls = (e) => /(auto|scroll)/.test(getComputedStyle(e).overflowX + getComputedStyle(e).overflowY);
  for (const el of document.querySelectorAll("button, a[href], input, select, textarea, [role=tab], [role=radio], [role=menuitem]")) {
    const r = el.getBoundingClientRect();
    const s = getComputedStyle(el);
    if (!r.width || !r.height || s.visibility === "hidden" || content(el) || el.closest("[inert]")) continue;
    let a = el.parentElement;
    while (a && a !== document.body && !scrolls(a)) a = a.parentElement;
    if (a && a !== document.body) continue; // reachable by scrolling that container
    const x = r.left + r.width / 2;
    const y = r.top + r.height / 2;
    if (x < 0 || y < 0 || x > innerWidth || y > innerHeight) {
      problems.push(`off screen: ${describe(el)}`);
      continue;
    }
    const top = document.elementFromPoint(x, y);
    if (top && !el.contains(top) && !top.contains(el)) problems.push(`covered by ${describe(top)}: ${describe(el)}`);
  }

  if (document.documentElement.scrollWidth > innerWidth || document.body.scrollWidth > innerWidth) problems.push("horizontal page scroll");
  return [...new Set(problems)];
}

/** Opens the sidebar (Ctrl+Shift+B) when it is closed. */
async function openSidebar(page) {
  if (!(await page.locator("aside.tree").count())) await page.keyboard.press("Control+Shift+b");
  await page.locator("aside.tree").waitFor();
  await page.waitForTimeout(300);
}

test("Every screen: names, target sizes, contrast, truncation, nothing cut off, no horizontal scroll, no script errors", async () => {
  const failures = [];
  const modes = [
    { id: "start", query: "", noBuild: true },
    { id: "demo", query: "?demo" },
    { id: "problems", query: "?demo=problems", settings: { layout: { problemsOpen: true, problems: 220 } } },
    { id: "typst", query: "?demo=typst" },
    { id: "agent", query: "?demo=agent", settings: { mcpEnabled: true } },
    // The other sidebar tabs, search with results.
    // (In a narrow window the sidebar floats and closes once a file is open: open it as a person would.)
    { id: "outline", query: "?demo", settings: { layout: { side: "outline" } }, then: openSidebar },
    { id: "search", query: "?demo", settings: { layout: { side: "search" } }, then: async (page) => { await openSidebar(page); await page.getByPlaceholder("Search in project").fill("section"); await page.locator(".search button[title*=':']").first().waitFor({ timeout: 5000 }); } },
    { id: "git", query: "?demo", settings: { layout: { side: "git" } }, then: openSidebar },
  ];
  for (const mode of modes)
    for (const theme of ["light", "dark"])
      // 640 × 380: a 1280 × 760 window at 200 % zoom (WCAG 1.4.4, 1.4.10).
      for (const [width, height] of [[640, 380], [700, 760], [1280, 760]]) {
        const context = await browser.newContext({ viewport: { width, height }, colorScheme: theme, locale: "en-US", reducedMotion: "reduce" });
        await context.addInitScript((s) => localStorage.setItem("kerntex.settings.v1", JSON.stringify(s)), { theme, welcomed: true, ...mode.settings });
        const page = await context.newPage();
        const errors = [];
        page.on("pageerror", (e) => errors.push(`script error: ${e.message}`));
        await page.goto(`${BASE}/${mode.query}`);
        if (mode.noBuild) await page.waitForTimeout(800);
        else await idle(page);
        await mode.then?.(page);
        await page.addStyleTag({ content: ".toasts { display: none !important; }" });
        for (const p of [...errors, ...(await page.evaluate(audit))]) failures.push(`${mode.id} ${theme} ${width}px — ${p}`);
        await context.close();
      }
  assert.deepEqual(failures, [], `UI audit found ${failures.length} problem(s):\n  ${failures.join("\n  ")}`);
});

test("The file tree is a tree: items with level and state, arrow keys to move and open folders", async () => {
  const page = await open();
  const tree = page.getByRole("tree", { name: "Project files" });
  const main = tree.getByRole("treeitem", { name: "main.tex" });
  assert.equal(await main.count(), 1, "main.tex is a tree item");
  assert.equal(await main.getAttribute("aria-selected"), "true", "the open file is the selected item");
  assert.equal(await main.getAttribute("aria-level"), "1");
  const chapters = tree.getByRole("treeitem", { name: "chapters" });
  assert.equal(await chapters.getAttribute("aria-expanded"), "false");
  const focused = () => page.evaluate(() => `${document.activeElement?.getAttribute("role")} ${document.activeElement?.textContent.trim()} ${document.activeElement?.getAttribute("aria-level")}`);
  await chapters.focus();
  await page.keyboard.press("ArrowRight");
  assert.equal(await chapters.getAttribute("aria-expanded"), "true", "→ opens a folder");
  await page.keyboard.press("ArrowDown");
  assert.match(await focused(), /^treeitem \S+ 2$/, "↓ moves into the folder");
  await page.keyboard.press("ArrowLeft");
  assert.match(await focused(), /^treeitem chapters 1$/, "← on a file goes to its folder");
  await page.keyboard.press("ArrowLeft");
  assert.equal(await chapters.getAttribute("aria-expanded"), "false", "← closes the folder");
  await page.keyboard.press("End");
  assert.match(await focused(), /^treeitem references\.bib 1$/, "End goes to the last item");
  await page.context().close();
});

test("Editor tabs: one Tab stop, arrows switch files, Delete closes, nothing nested in a tab", async () => {
  const page = await open();
  await page.locator("[role=tree] button.row", { hasText: "references.bib" }).click();
  const list = page.getByRole("tablist", { name: "Open files" });
  const tab = (name) => list.getByRole("tab", { name: new RegExp(`^${name.replace(".", "\\.")}`) });
  await tab("references.bib").waitFor();
  assert.equal(await list.getByRole("tab").count(), 2, "two open files, two tabs");
  // Only the tabs themselves are in the list's accessibility tree, and only the selected one is a Tab stop.
  const stops = await page.evaluate(() =>
    [...document.querySelectorAll('[role="tablist"][aria-label="Open files"] :is(button, [tabindex])')]
      .filter((e) => e.tabIndex >= 0 && !e.closest("[aria-hidden=true]"))
      .map((e) => `${e.getAttribute("role")} ${e.getAttribute("aria-selected")} ${e.textContent.trim()}`),
  );
  assert.deepEqual(stops, ["tab true references.bib"], "one Tab stop in the tab list: the open file");
  assert.equal(await page.locator('[role="tab"] button, [role="tab"] [tabindex]').count(), 0, "no control nested in a tab");
  const focused = () => page.evaluate(() => `${document.activeElement?.getAttribute("role")} ${document.activeElement?.getAttribute("aria-selected")} ${document.activeElement?.textContent.trim()}`);
  await tab("references.bib").focus();
  await page.keyboard.press("ArrowLeft");
  assert.match(await focused(), /^tab true main\.tex/, "← opens the previous file and focuses its tab");
  await page.keyboard.press("End");
  assert.match(await focused(), /^tab true references\.bib/, "End goes to the last file");
  await page.keyboard.press("Delete");
  await page.waitForFunction(() => document.querySelectorAll('[role="tablist"][aria-label="Open files"] [role="tab"]').length === 1);
  await page.waitForTimeout(100);
  assert.match(await focused(), /^tab true main\.tex/, "Delete closes the file; focus stays in the tab list");
  await page.context().close();
});
