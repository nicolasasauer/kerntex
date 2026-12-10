// Before/after pictures for the design review (docs/design-review-2026-12.md),
// taken from the browser mock like `npm run screenshots`.
//
//   node scripts/design-review-shots.mjs after          # → docs/design-review/after-*.png
//   node scripts/design-review-shots.mjs before toolbar # only some scenes
//
// Needs Playwright with Chromium (see CONTRIBUTING.md, *Screenshots*).
// Strips of several states are stacked in the browser itself, so no image library is needed.

import { spawn } from "node:child_process";
import { mkdir, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const require = createRequire(import.meta.url);
const PORT = 1428;
// KERNTEX_URL: use a dev server that is already running (Vite allows only one per project).
const BASE = process.env.KERNTEX_URL ?? `http://localhost:${PORT}`;
const OUT = path.join(root, "docs/design-review");

async function startVite() {
  const vite = spawn(process.execPath, [path.join(root, "node_modules/vite/bin/vite.js"), "--port", String(PORT), "--strictPort"], { cwd: root, stdio: ["ignore", "pipe", "pipe"] });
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
  return vite;
}

async function open(browser, { theme = "light", width = 1280, height = 800, query = "?demo", settings = {}, noBuild = false } = {}) {
  const context = await browser.newContext({ viewport: { width, height }, deviceScaleFactor: 2, colorScheme: theme, reducedMotion: "reduce", locale: "en-US", timezoneId: "Europe/Berlin" });
  await context.addInitScript((s) => localStorage.setItem("kerntex.settings.v1", JSON.stringify(s)), { theme, welcomed: true, ...settings });
  const page = await context.newPage();
  await page.goto(`${BASE}/${query}`);
  if (query !== "?demo=firstrun" && !noBuild) await waitForBuild(page);
  await page.addStyleTag({ content: ".toasts { display: none !important; }" });
  return page;
}

async function waitForBuild(page) {
  const done = () => page.waitForFunction(() => window.__kerntex?.status?.state === "done", null, { timeout: 15000 });
  await done();
  await page.waitForTimeout(600);
  await done();
}

/** Stacks PNG buffers vertically (or side by side) on a canvas, with optional labels and a guide line. */
async function stack(browser, shots, { labels = [], dir = "column", guideX = null, theme = "light" } = {}) {
  const page = await (await browser.newContext({ deviceScaleFactor: 1 })).newPage();
  const b64 = shots.map((s) => s.toString("base64"));
  const png = await page.evaluate(
    async ({ b64, labels, dir, guideX, theme }) => {
      const imgs = await Promise.all(b64.map((b) => new Promise((res) => { const i = new Image(); i.onload = () => res(i); i.src = "data:image/png;base64," + b; })));
      const gap = 16, lab = labels.length ? 40 : 0;
      const W = dir === "column" ? Math.max(...imgs.map((i) => i.width)) : imgs.reduce((a, i) => a + i.width, 0) + gap * (imgs.length - 1);
      const H = dir === "column" ? imgs.reduce((a, i) => a + i.height + lab, 0) + gap * (imgs.length - 1) : Math.max(...imgs.map((i) => i.height)) + lab;
      const c = Object.assign(document.createElement("canvas"), { width: W, height: H });
      const g = c.getContext("2d");
      g.fillStyle = theme === "dark" ? "#0b0d11" : "#d9dde4";
      g.fillRect(0, 0, W, H);
      g.font = "600 24px system-ui, sans-serif";
      let x = 0, y = 0;
      imgs.forEach((im, k) => {
        if (lab) {
          g.fillStyle = theme === "dark" ? "#c9cfda" : "#2a3140";
          g.fillText(labels[k] ?? "", x + 12, y + 28);
        }
        g.drawImage(im, x, y + lab);
        if (dir === "column") y += im.height + lab + gap;
        else x += im.width + gap;
      });
      if (guideX != null) {
        g.strokeStyle = "#e03131";
        g.setLineDash([8, 6]);
        g.lineWidth = 2;
        g.beginPath();
        g.moveTo(guideX * 2, 0);
        g.lineTo(guideX * 2, H);
        g.stroke();
      }
      return c.toDataURL("image/png").split(",")[1];
    },
    { b64, labels, dir, guideX, theme },
  );
  await page.context().close();
  return Buffer.from(png, "base64");
}

const SCENES = {
  /** The toolbar through one first-run build; the dashed line marks where Compile was before the build. */
  async toolbar(browser, prefix) {
    for (const [theme, width] of [["light", 1280], ["dark", 900]]) {
      const page = await open(browser, { theme, width, query: "?demo=firstrun" });
      const clip = { x: 0, y: 0, width, height: 46 };
      // The first build of `?demo=firstrun` starts on its own; catch it at several stages.
      const shots = [];
      const labels = [];
      for (const [label, stage] of [["Package index", "Downloading the package index"], ["Downloading", "Downloading packages (2)"], ["Downloading", "Downloading packages (5)"], ["Typesetting", "Typesetting"]]) {
        await page.waitForFunction((s) => window.__kerntex?.status?.stage?.startsWith(s), stage, { timeout: 20000, polling: 20 });
        await page.waitForTimeout(250);
        shots.push(await page.screenshot({ clip }));
        labels.push(label);
      }
      await waitForBuild(page);
      shots.push(await page.screenshot({ clip }));
      labels.push("Done");
      const idle = await page.locator("header .compile").boundingBox();
      await writeFile(path.join(OUT, `${prefix}-toolbar-${theme}.png`), await stack(browser, shots, { labels, guideX: idle.x, theme }));
      await page.context().close();
    }
  },
  /** Sidebar: Files and Git tab side by side, same width. */
  async sidebar(browser, prefix) {
    for (const theme of ["light", "dark"]) {
      const page = await open(browser, { theme });
      const w = await page.locator("aside.tree").evaluate((el) => el.getBoundingClientRect().width);
      const clip = { x: 0, y: 46, width: Math.ceil(w), height: 330 };
      await page.locator("[role=tab]").nth(0).click();
      const a = await page.screenshot({ clip });
      await page.locator("[role=tab]").nth(1).click();
      await page.waitForTimeout(400);
      const b = await page.screenshot({ clip });
      await writeFile(path.join(OUT, `${prefix}-sidebar-${theme}.png`), await stack(browser, [a, b], { labels: ["Files tab", "Git tab"], dir: "row", theme }));
      await page.context().close();
    }
  },
  /** The problems panel, open, in each of its views. */
  async problems(browser, prefix) {
    for (const theme of ["light", "dark"]) {
      const page = await open(browser, { theme, query: "?demo=problems", settings: { layout: { problemsOpen: true, problems: 240 } } });
      const panel = page.locator("section.problems");
      if (!(await panel.locator(".body").count())) await page.keyboard.press("Control+j");
      await page.waitForTimeout(300);
      const box = await panel.boundingBox();
      const clip = { x: box.x, y: box.y, width: box.width, height: box.height };
      const shots = [await page.screenshot({ clip })];
      await page.getByRole("tab", { name: /^Build details/ }).or(page.locator(".problems button", { hasText: "Build details" })).first().click();
      await page.waitForTimeout(400);
      const box2 = await panel.boundingBox();
      shots.push(await page.screenshot({ clip: { x: box2.x, y: box2.y, width: box2.width, height: box2.height } }));
      await writeFile(path.join(OUT, `${prefix}-problems-${theme}.png`), await stack(browser, shots, { labels: ["Problems", "Build details"], theme }));
      await page.context().close();
    }
  },
  /** Settings dialog. */
  async dialog(browser, prefix) {
    for (const theme of ["light", "dark"]) {
      const page = await open(browser, { theme });
      await page.keyboard.press("Control+,");
      const d = page.getByRole("dialog");
      await d.waitFor();
      await page.waitForTimeout(400);
      const box = await d.boundingBox();
      await writeFile(path.join(OUT, `${prefix}-dialog-${theme}.png`), await page.screenshot({ clip: { x: box.x - 16, y: box.y - 16, width: box.width + 32, height: Math.min(box.height + 32, 620) } }));
      await page.context().close();
    }
  },
  /** Start screen (no project). */
  async start(browser, prefix) {
    for (const theme of ["light", "dark"]) {
      const page = await open(browser, { theme, query: "", noBuild: true });
      await page.waitForTimeout(600);
      await writeFile(path.join(OUT, `${prefix}-start-${theme}.png`), await page.screenshot({ clip: { x: 0, y: 0, width: 1280, height: 640 } }));
      await page.context().close();
    }
  },
  /** Editor tab bar with two files open, and the context menu of the file tree. */
  async editor(browser, prefix) {
    for (const theme of ["light", "dark"]) {
      const page = await open(browser, { theme });
      await page.evaluate(() => window.__kerntex.openFile("references.bib"));
      await page.waitForTimeout(300);
      await page.locator(".tree button.row", { hasText: "main.tex" }).first().click({ button: "right" });
      await page.waitForTimeout(400);
      await writeFile(path.join(OUT, `${prefix}-editor-${theme}.png`), await page.screenshot({ clip: { x: 0, y: 46, width: 820, height: 380 } }));
      await page.context().close();
    }
  },
  /** New-project dialog, command palette and the AI assistants dialog. */
  async dialogs(browser, prefix) {
    for (const theme of ["light", "dark"]) {
      const shots = [];
      let page = await open(browser, { theme });
      await page.keyboard.press("Control+Shift+N");
      await page.getByRole("dialog").waitFor();
      await page.waitForTimeout(500);
      let box = await page.getByRole("dialog").boundingBox();
      shots.push(await page.screenshot({ clip: { x: box.x - 12, y: box.y - 12, width: box.width + 24, height: Math.min(box.height + 24, 760 - box.y) } }));
      await page.keyboard.press("Escape");
      await page.waitForTimeout(300);
      await page.keyboard.press("Control+k");
      await page.keyboard.type("ex");
      await page.waitForTimeout(400);
      box = await page.getByRole("dialog").boundingBox();
      shots.push(await page.screenshot({ clip: { x: box.x - 12, y: box.y - 12, width: box.width + 24, height: box.height + 24 } }));
      await page.context().close();
      page = await open(browser, { theme, query: "?demo=agent", settings: { mcpEnabled: true } });
      await page.locator("button.agent").click();
      await page.getByRole("dialog").waitFor();
      await page.waitForTimeout(500);
      box = await page.getByRole("dialog").boundingBox();
      shots.push(await page.screenshot({ clip: { x: box.x - 12, y: Math.max(0, box.y - 12), width: box.width + 24, height: Math.min(box.height + 24, 780) } }));
      await page.context().close();
      await writeFile(path.join(OUT, `${prefix}-dialogs-${theme}.png`), await stack(browser, shots, { labels: ["New project", "Command palette", "AI assistants"], theme }));
    }
  },
  /** The phone layout (Android UI in the browser mock). */
  async phone(browser, prefix) {
    for (const theme of ["light", "dark"]) {
      const page = await open(browser, { theme, width: 400, height: 820, query: "?mobile&demo=problems" });
      await page.waitForTimeout(600);
      const a = await page.screenshot();
      await page.getByRole("button", { name: /Problems/ }).last().click().catch(() => {});
      await page.waitForTimeout(500);
      const b = await page.screenshot();
      await writeFile(path.join(OUT, `${prefix}-phone-${theme}.png`), await stack(browser, [a, b], { labels: ["Editor", "Problems"], dir: "row", theme }));
      await page.context().close();
    }
  },
  /** Whole window with the problems panel open. */
  async window(browser, prefix) {
    for (const theme of ["light", "dark"]) {
      const page = await open(browser, { theme, width: 1440, height: 860, query: "?demo=problems", settings: { layout: { problemsOpen: true, problems: 200 } } });
      await page.locator(".pdf canvas, canvas").first().waitFor();
      await page.waitForTimeout(500);
      await writeFile(path.join(OUT, `${prefix}-window-${theme}.png`), await page.screenshot());
      await page.context().close();
    }
  },
};

async function main() {
  const [prefix, ...wanted] = process.argv.slice(2);
  if (!prefix) throw new Error("Usage: node scripts/design-review-shots.mjs <before|after> [scene …]");
  const names = wanted.length ? wanted : Object.keys(SCENES);
  const { chromium } = require("playwright");
  await mkdir(OUT, { recursive: true });
  const vite = process.env.KERNTEX_URL ? null : await startVite();
  const browser = await chromium.launch();
  try {
    for (const n of names) {
      await SCENES[n](browser, prefix);
      console.log(`✓ ${n}`);
    }
  } finally {
    await browser.close();
    vite?.kill();
  }
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
