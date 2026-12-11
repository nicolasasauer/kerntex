// End-to-end test of the Android app on an emulator or device.
//
//   node scripts/android/e2e.mjs [--out e2e-out] [--package io.github.nicolasasauer.kerntex]
//
// Needs: adb on PATH with one device, the app installed from a build with
// the `e2e` Cargo feature (WebView debugging on), and `playwright-core`
// (`npm i --no-save playwright-core`).
//
// The script starts the app, connects to its WebView through the Chrome
// DevTools Protocol and drives the real Rust backend through Tauri's IPC:
// it creates every project from tests/android/projects/, compiles it with the
// bundled Tectonic (LaTeX) or Typst, checks the result against the project's
// expect.json, and exercises Git (init, commit, clone over HTTPS), spell
// checking and exports. PDFs, screenshots, logs and a report land in --out.

import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, readdirSync, statSync, writeFileSync, appendFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { createRequire } from "node:module";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const args = process.argv.slice(2);
const opt = (name, def) => {
  const i = args.indexOf(`--${name}`);
  return i >= 0 ? args[i + 1] : def;
};
const OUT = path.resolve(opt("out", "e2e-out"));
const PKG = opt("package", "io.github.nicolasasauer.kerntex");
const ONLY = opt("only", "");
mkdirSync(OUT, { recursive: true });

const require = createRequire(import.meta.url);
const { _android } = require("playwright-core");

const adb = (...a) => execFileSync("adb", a, { encoding: "utf8", maxBuffer: 64 * 1024 * 1024 }).trim();
const adbBin = (...a) => execFileSync("adb", a, { maxBuffer: 64 * 1024 * 1024 });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const results = [];
let failures = 0;
function record(name, ok, detail = "", ms = 0) {
  results.push({ name, ok, detail, ms });
  if (!ok) failures++;
  console.log(`${ok ? "✔" : "✖"} ${name}${ms ? ` (${(ms / 1000).toFixed(1)} s)` : ""}${detail ? ` — ${detail}` : ""}`);
}

async function screenshot(name) {
  try {
    writeFileSync(path.join(OUT, `${name}.png`), adbBin("exec-out", "screencap", "-p"));
  } catch (e) {
    console.log(`(screenshot ${name} failed: ${e.message})`);
  }
}

// ---------- Start the app and attach to its WebView ----------

/** Rejects after `ms` with a message saying which stage hung. */
function within(ms, what, promise) {
  let timer;
  const timeout = new Promise((_, reject) => {
    timer = setTimeout(() => reject(new Error(`${what}: no answer within ${ms / 1000} s`)), ms);
  });
  return Promise.race([promise, timeout]).finally(() => clearTimeout(timer));
}

/** The pid of the app's process, once it is running. */
async function appPid() {
  for (let i = 0; i < 60; i++) {
    try {
      const pid = adb("shell", "pidof", PKG).split(/\s+/)[0];
      if (pid) return pid;
    } catch {}
    await sleep(500);
  }
  throw new Error(`${PKG} did not start within 30 s`);
}

async function connectOnce() {
  // Restart the app before Playwright looks at the device: a device object made
  // while an older app process was alive still lists that process's WebView
  // socket for a moment, and attaching to a dead socket waits forever.
  // No -W: on slow emulators "wait for the launch to finish" can block forever.
  console.log(`e2e: starting ${PKG} …`);
  adb("shell", "am", "force-stop", PKG);
  adb("shell", "am", "start", "-n", `${PKG}/.MainActivity`);
  const pid = await appPid();
  // Playwright's Android support attaches to an app's WebView through adb.
  console.log(`e2e: looking for the device (app pid ${pid}) …`);
  const [device] = await within(60_000, "adb device list", _android.devices());
  if (!device) throw new Error("no Android device or emulator found by adb");
  try {
    console.log("e2e: waiting for the WebView …");
    // The WebView of this very process, not one left over from an earlier one.
    const socketName = `webview_devtools_remote_${pid}`;
    const webview = await within(150_000, "the app's WebView (built with the e2e feature?)", device.webView({ socketName }, { timeout: 140_000 }));
    const page = await within(60_000, "the WebView's page", webview.page());
    await page.waitForFunction(() => "__TAURI_INTERNALS__" in window, null, { timeout: 60_000 });
    console.log("e2e: connected");
    return { browser: { close: () => device.close() }, page };
  } catch (e) {
    // Drop the hung connection before the next attempt makes a new one.
    await within(10_000, "closing the device", device.close()).catch(() => {});
    throw e;
  }
}

async function connect() {
  for (let attempt = 1; ; attempt++) {
    try {
      return await connectOnce();
    } catch (e) {
      if (attempt >= 3) throw e;
      console.log(`e2e: ${e.message} — trying again (${attempt + 1}/3)`);
      try {
        adb("reconnect");
      } catch {}
      await sleep(10_000);
    }
  }
}

let { browser, page } = await connect();
const consoleLines = [];
function watch(p) {
  p.on("console", (m) => consoleLines.push(`[${m.type()}] ${m.text()}`));
  p.on("pageerror", (e) => consoleLines.push(`[pageerror] ${e.message}`));
  p.setDefaultTimeout(20 * 60_000);
}
watch(page);
let restarts = 0;

/** The app or its WebView went away (crash, killed for memory): note it and start it again. */
async function recover(err) {
  if (!/has been closed|Target closed|disconnected/i.test(String(err?.message ?? err))) throw err;
  restarts++;
  consoleLines.push(`[e2e] app/WebView went away (${restarts}): ${err.message}`);
  let pid = "";
  try {
    pid = adb("shell", "pidof", PKG);
  } catch {}
  // Logged, not failed: the step that was interrupted is retried and judged on its own.
  console.log(`⚠ app/WebView went away: ${pid ? `process ${pid} still alive (renderer gone?)` : "the app process died"} — restarting it`);
  results.push({ name: "app restarted during the test", ok: true, detail: pid ? "renderer gone" : "process died (see logcat in the job log)", ms: 0 });
  await browser.close().catch(() => {});
  ({ browser, page } = await connect());
  watch(page);
  throw err;
}
await sleep(2000);
await screenshot("01-start");

/** Calls a Tauri command; rejects with the AppError's title and hint. */
async function invoke(cmd, payload = {}, options) {
  if (restarts > 3) throw new Error("the app keeps going away; giving up");
  return page.evaluate(
    async ([cmd, payload, options, raw]) => {
      try {
        const body = raw ? new Uint8Array(raw) : payload;
        const r = await window.__TAURI_INTERNALS__.invoke(cmd, body, options);
        if (r instanceof ArrayBuffer) return { ok: true, bytes: r.byteLength, head: Array.from(new Uint8Array(r.slice(0, 5))), b64: null };
        return { ok: true, value: r };
      } catch (e) {
        return { ok: false, error: e };
      }
    },
    [cmd, payload, options ?? null, options?.raw ?? null],
  ).then((r) => {
    if (!r.ok) {
      const e = r.error;
      const msg = typeof e === "object" && e ? [e.title, e.detail, e.hint].filter(Boolean).join(" | ") : String(e);
      throw new Error(`${cmd}: ${msg}`);
    }
    return r.bytes !== undefined ? r : r.value;
  }, recover);
}

/** Fetches a binary command result (ArrayBuffer) as a Node Buffer. */
async function invokeBytes(cmd, payload) {
  const b64 = await page.evaluate(
    async ([cmd, payload]) => {
      const r = await window.__TAURI_INTERNALS__.invoke(cmd, payload);
      const u = new Uint8Array(r);
      let s = "";
      for (let i = 0; i < u.length; i += 0x8000) s += String.fromCharCode.apply(null, u.subarray(i, i + 0x8000));
      return btoa(s);
    },
    [cmd, payload],
  ).catch(recover);
  return Buffer.from(b64, "base64");
}

async function step(name, fn) {
  const t = Date.now();
  const before = restarts;
  try {
    const detail = await fn();
    record(name, true, typeof detail === "string" ? detail : "", Date.now() - t);
    return true;
  } catch (e) {
    // The app was restarted during the step (on CI emulators usually because
    // Google Play services died and took the app with it): run it once more.
    if (restarts > before && restarts <= 3) {
      try {
        const detail = await fn();
        record(name, true, `${typeof detail === "string" ? detail : ""} (after an app restart)`, Date.now() - t);
        return true;
      } catch (e2) {
        record(name, false, e2.message.slice(0, 600), Date.now() - t);
        return false;
      }
    }
    record(name, false, e.message.slice(0, 600), Date.now() - t);
    return false;
  }
}

// ---------- Environment ----------

let info;
await step("platform info", async () => {
  info = await invoke("platform_info");
  if (!info.mobile) throw new Error("platform_info.mobile is false");
  return info.projectsDir;
});

await step("bundled engines", async () => {
  const e = await invoke("detect_engines");
  if (!e.tectonic) throw new Error("Tectonic not found — libtectonic.so missing from the APK?");
  return `${e.tectonicVersion} · Typst ${e.typstVersion}`;
});

const P = info?.projectsDir ?? "";

// ---------- Projects from tests/android/projects ----------

function png(w, h, rgb = [200, 40, 40]) {
  // Minimal valid PNG (no external dependency).
  const zlib = require("node:zlib");
  const crcTable = Array.from({ length: 256 }, (_, n) => {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    return c >>> 0;
  });
  const crc = (buf) => {
    let c = 0xffffffff;
    for (const b of buf) c = crcTable[(c ^ b) & 0xff] ^ (c >>> 8);
    return (c ^ 0xffffffff) >>> 0;
  };
  const chunk = (type, data) => {
    const len = Buffer.alloc(4);
    len.writeUInt32BE(data.length);
    const td = Buffer.concat([Buffer.from(type), data]);
    const c = Buffer.alloc(4);
    c.writeUInt32BE(crc(td));
    return Buffer.concat([len, td, c]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0);
  ihdr.writeUInt32BE(h, 4);
  ihdr[8] = 8;
  ihdr[9] = 2;
  const rows = [];
  for (let y = 0; y < h; y++) rows.push(Buffer.from([0, ...Array.from({ length: w }, () => rgb).flat()]));
  return Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk("IHDR", ihdr), chunk("IDAT", zlib.deflateSync(Buffer.concat(rows))), chunk("IEND", Buffer.alloc(0))]);
}

function walk(dir, base = dir) {
  return readdirSync(dir).flatMap((n) => {
    const p = path.join(dir, n);
    return statSync(p).isDirectory() ? walk(p, base) : [path.relative(base, p).split(path.sep).join("/")];
  });
}

const corpus = path.join(root, "tests/android/projects");
const projects = readdirSync(corpus).filter((n) => !ONLY || n.includes(ONLY)).sort();
const pdfDir = path.join(OUT, "pdf");
mkdirSync(pdfDir, { recursive: true });

// LaTeX first: the very first Tectonic run downloads the package index and format.
for (const name of [...projects.filter((p) => p.startsWith("latex")), ...projects.filter((p) => !p.startsWith("latex"))]) {
  const dir = path.join(corpus, name);
  const expect = JSON.parse(readFileSync(path.join(dir, "expect.json"), "utf8"));
  const rootDir = `${P}/e2e-${name}`;
  const ok = await step(`${name}: create`, async () => {
    for (const f of walk(dir).filter((f) => f !== "expect.json")) {
      await invoke("write_file", { root: P, path: `e2e-${name}/${f}`, content: readFileSync(path.join(dir, f), "utf8"), expected: null });
    }
    for (const [rel] of Object.entries(expect.binary ?? {})) {
      const sub = rel.includes("/") ? rel.slice(0, rel.lastIndexOf("/")) : "";
      if (sub) await invoke("create_dir", { root: rootDir, path: sub }).catch(() => {});
      await invoke("upload_file", { root: rootDir, dir: sub, name: rel.split("/").pop(), data: png(16, 16).toString("base64") });
    }
  });
  if (!ok) continue;
  let proj;
  await step(`${name}: open`, async () => {
    proj = await invoke("open_project", { root: rootDir });
    if (proj.mainFile !== expect.main) throw new Error(`main file detected as ${proj.mainFile}, expected ${expect.main}`);
    return proj.mainFile;
  });
  for (const run of [1, 2]) {
    if (run === 2 && !expect.ok) break;
    await step(`${name}: compile${run === 2 ? " (again, cached)" : ""}`, async () => {
      const r = await invoke("compile", { request: { root: rootDir, mainFile: expect.main, engine: "tectonic", flavor: "xelatex" } });
      const errors = r.diagnostics.filter((d) => d.severity === "error");
      writeFileSync(path.join(OUT, `${name}.log`), r.log ?? "");
      if (expect.ok) {
        if (!r.ok) throw new Error(`failed: ${errors.map((d) => `${d.file ?? ""}:${d.line ?? ""} ${d.message}`).join("; ").slice(0, 400)}`);
        const pdf = await invokeBytes("read_pdf", { root: rootDir, mainFile: expect.main });
        if (pdf.subarray(0, 4).toString() !== "%PDF") throw new Error("output is not a PDF");
        writeFileSync(path.join(pdfDir, `${name}.pdf`), pdf);
        for (const bad of expect.noWarnings ?? []) {
          const hit = r.diagnostics.find((d) => d.message.toLowerCase().includes(bad));
          if (hit) throw new Error(`unexpected message: ${hit.message}`);
        }
        if (expect.logExcludes) {
          const stem = expect.main.replace(/\.[^.]+$/, "");
          const texLog = await invoke("read_file", { root: rootDir, path: `.kerntex/out/${stem}.log` }).catch(() => "");
          writeFileSync(path.join(OUT, `${name}.tex.log`), texLog);
          for (const bad of expect.logExcludes) {
            if (`${r.log ?? ""}\n${texLog}`.includes(bad)) throw new Error(`log contains “${bad}”`);
          }
        }
        return `${r.engineLabel}, ${(pdf.length / 1024).toFixed(0)} KB PDF, ${r.diagnostics.length} messages`;
      }
      if (r.ok) throw new Error("compiled, but an error was expected");
      if (expect.hintContains && !errors.some((d) => (d.hint ?? "").includes(expect.hintContains))) {
        throw new Error(`no hint about “${expect.hintContains}”: ${JSON.stringify(errors.map((d) => [d.message, d.hint])).slice(0, 400)}`);
      }
      if (expect.errorLine && !errors.some((d) => d.line === expect.errorLine)) {
        throw new Error(`no error on line ${expect.errorLine}: ${JSON.stringify(errors.map((d) => [d.line, d.message]))}`);
      }
      return `error reported: ${errors[0]?.message ?? "?"} (line ${errors[0]?.line ?? "?"})`;
    });
  }
}

// ---------- Built-in templates ----------

for (const template of ["article", "report", "beamer", "letter", "blank", "typstArticle", "typstReport", "typstSlides", "typstLetter", "typstBlank"]) {
  if (ONLY) break;
  await step(`template ${template}: create & compile`, async () => {
    const rootDir = await invoke("new_project", { parent: P, name: `e2e-template-${template}`, template });
    const proj = await invoke("open_project", { root: rootDir });
    const r = await invoke("compile", { request: { root: rootDir, mainFile: proj.mainFile, engine: "tectonic", flavor: "xelatex" } });
    if (!r.ok) throw new Error(r.diagnostics.filter((d) => d.severity === "error").map((d) => d.message).join("; ").slice(0, 400));
    return proj.mainFile;
  });
}

await step("welcome projects", async () => {
  const a = await invoke("welcome_project", { fresh: true });
  const b = await invoke("typst_welcome_project", { fresh: true });
  for (const rootDir of [a, b]) {
    const proj = await invoke("open_project", { root: rootDir });
    const r = await invoke("compile", { request: { root: rootDir, mainFile: proj.mainFile, engine: "tectonic", flavor: "xelatex" } });
    if (!r.ok) throw new Error(`${proj.name}: ${r.diagnostics.map((d) => d.message).join("; ").slice(0, 300)}`);
  }
});

// ---------- Editor services ----------

await step("spell check (German)", async () => {
  const rootDir = `${P}/e2e-latex-german-babel`;
  const text = "\\documentclass{article}\n\\usepackage[ngerman]{babel}\n\\begin{document}\nDas ist ein Tesst mit Fehlern.\n\\end{document}\n";
  const r = await invoke("spell_check", { root: rootDir, path: "main.tex", text, mainFile: "main.tex", fallback: null });
  const words = r.misspelled.map(([a, b]) => text.slice(a, b));
  if (!r.language || !words.includes("Tesst") || words.includes("Fehlern")) throw new Error(`language ${r.language}, flagged ${JSON.stringify(words)}`);
  return `language ${r.language}, flagged ${JSON.stringify(words)}`;
});

await step("export PDF and ZIP for sharing", async () => {
  const rootDir = `${P}/e2e-latex-article-math`;
  const pdf = await invoke("export_for_share", { root: rootDir, mainFile: "main.tex", kind: "pdf" });
  const zip = await invoke("export_for_share", { root: rootDir, mainFile: "main.tex", kind: "clean-zip" });
  // The exported ZIP comes back in as a new project ("Open with KernTeX" takes this path).
  const imported = await invoke("import_zip", { zip, destParent: P });
  const proj = await invoke("open_project", { root: imported });
  if (proj.mainFile !== "main.tex") throw new Error(`imported project has main file ${proj.mainFile}`);
  const r = await invoke("compile", { request: { root: imported, mainFile: "main.tex", engine: "tectonic", flavor: "xelatex" } });
  if (!r.ok) throw new Error("the imported project doesn't compile");
  return `${pdf.split("/").pop()}, ${zip.split("/").pop()} → ${proj.name}`;
});

// ---------- Git ----------

await step("git: bundled git runs", async () => {
  const st = await invoke("git_status", { root: `${P}/e2e-typst-basic` });
  if (!st.gitVersion) throw new Error("git --version failed — libgit.so missing or not executable");
  return st.gitVersion;
});

// Before any name and email are set, as on a fresh install: Git then makes up
// an identity for the reflog (it used to crash doing so).
await step("git: clone over HTTPS", async () => {
  const dest = await invoke("git_clone", { url: "https://github.com/octocat/Hello-World.git" });
  const st = await invoke("git_status", { root: dest });
  if (!st.repo || !st.hasCommits) throw new Error(JSON.stringify(st).slice(0, 300));
  return `${st.branch} @ ${st.lastCommit?.hash}`;
});

await step("git: init, identity, commit", async () => {
  const rootDir = `${P}/e2e-typst-basic`;
  await invoke("git_init", { root: rootDir });
  // Without a name and email a commit must ask for them, not crash or invent them.
  const refused = await invoke("git_commit", { root: rootDir, message: "No identity yet" }).then(
    () => "committed",
    (e) => String(e?.message ?? e),
  );
  if (!/name and email/i.test(refused)) throw new Error(`commit without identity: ${refused}`);
  await invoke("git_set_identity", { root: rootDir, name: "KernTeX Test", email: "test@example.com" });
  const msg = await invoke("git_suggest_message", { root: rootDir });
  const c = await invoke("git_commit", { root: rootDir, message: msg || "Initial commit" });
  const st = await invoke("git_status", { root: rootDir });
  if (!st.hasCommits || st.changes.length) throw new Error(`status after commit: ${JSON.stringify(st).slice(0, 300)}`);
  await invoke("write_file", { root: rootDir, path: "main.typ", content: "= Changed\n", expected: null });
  const diff = await invoke("git_diff", { root: rootDir, path: "main.typ", oldPath: null });
  if (!diff.includes("+= Changed")) throw new Error("diff misses the change");
  return `${c.hash} “${c.subject}”`;
});

await step("git: sign-in store", async () => {
  await invoke("git_save_login", { host: "https://example.com/x.git", username: "user@example", token: "t0k:en/+" });
  const list = await invoke("git_logins");
  if (!list.some((l) => l.host === "example.com" && l.username === "user@example")) throw new Error(JSON.stringify(list));
  await invoke("git_remove_login", { host: "example.com" });
  return "saved and removed";
});

// Everything up to the user's confirmation in the browser: GitHub hands out a
// code, the code is still there when asked again, and a poll gets through.
await step("git: sign in with GitHub (until the code)", async () => {
  const info = await invoke("platform_info");
  if (!info.githubSignIn) throw new Error("not offered");
  const code = await invoke("github_sign_in_start");
  if (!/^[A-Z0-9]{4}-[A-Z0-9]{4}$/.test(code.userCode) || !code.verificationUri.startsWith("https://github.com/login/device")) {
    throw new Error("unexpected answer");
  }
  const pending = await invoke("github_sign_in_pending");
  if (pending?.userCode !== code.userCode) throw new Error("the code wasn't kept");
  const poll = await invoke("github_sign_in_poll");
  if (poll.login || poll.offline) throw new Error(JSON.stringify({ login: !!poll.login, offline: poll.offline }));
  await invoke("github_sign_in_cancel");
  if (await invoke("github_sign_in_pending")) throw new Error("the code is still there after cancel");
  return "code, pending, poll, cancel";
});

await step("projects list and delete", async () => {
  const list = await invoke("list_projects");
  const clone = list.find((p) => p.name === "Hello-World");
  if (!clone?.git) throw new Error("clone missing from the list");
  await invoke("delete_project", { root: clone.root });
  const after = await invoke("list_projects");
  if (after.some((p) => p.name === "Hello-World")) throw new Error("still listed after delete");
  return `${list.length} projects`;
});

// ---------- UI ----------

await step("UI: start screen", async () => {
  await page.reload();
  await page.waitForFunction(() => document.querySelector(".app"), null, { timeout: 30_000 });
  await sleep(1500);
  await screenshot("02-start-screen");
});

await step("UI: open a project and compile", async () => {
  const card = page.getByText("e2e-latex-tikz-pgfplots").first();
  await card.click({ timeout: 15_000 });
  await sleep(3000);
  await screenshot("03-project");
  const compile = page.getByRole("button", { name: /compile/i }).first();
  if (await compile.count()) await compile.click();
  await sleep(8000);
  await screenshot("04-compiled");
  // Phone: the PDF is one tab away.
  const pdfTab = page.locator(".tabbar").getByText("PDF", { exact: true });
  if (await pdfTab.count()) {
    await pdfTab.click();
    await sleep(3000);
    await screenshot("04b-pdf");
  }
  if (await page.getByText("Couldn't display the PDF").count()) throw new Error("the PDF preview shows an error");
  const canvases = await page.locator(".pdf canvas, .scroller canvas").count();
  if (!canvases) throw new Error("no PDF page was drawn");
  const editTab = page.locator(".tabbar").getByText("Edit", { exact: true });
  if (await editTab.count()) await editTab.click();
});

for (const [orientation, rot] of [["landscape", "1"], ["portrait", "0"]]) {
  await step(`UI: ${orientation}`, async () => {
    adb("shell", "settings", "put", "system", "accelerometer_rotation", "0");
    adb("shell", "settings", "put", "system", "user_rotation", rot);
    await sleep(2500);
    await screenshot(`05-${orientation}`);
  });
}

await step("UI: dark mode", async () => {
  adb("shell", "cmd", "uimode", "night", "yes");
  await sleep(2500);
  await screenshot("06-dark");
  const theme = await page.evaluate(() => document.documentElement.dataset.theme);
  adb("shell", "cmd", "uimode", "night", "no");
  if (theme !== "dark") throw new Error(`the app stayed “${theme}” in system dark mode`);
});

// Last: changing the system font size may restart the activity (it shouldn't: fontScale is in configChanges).
await step("UI: system font size 130 % and 200 %", async () => {
  // Text of a fixed CSS size, measured: it must grow with the system font size (WebSettings.textZoom), like in other apps.
  const width = () =>
    page.evaluate(() => {
      const s = Object.assign(document.createElement("span"), { textContent: "MMMMMMMMMM" });
      s.style.cssText = "position:absolute;left:0;top:0;visibility:hidden;white-space:nowrap;font-size:13px";
      document.body.append(s);
      const w = s.getBoundingClientRect().width;
      s.remove();
      return w;
    });
  const base = await width();
  const seen = [];
  try {
    for (const scale of [1.3, 2]) {
      adb("shell", "settings", "put", "system", "font_scale", String(scale));
      await sleep(3000);
      const ratio = (await width()) / base;
      seen.push(`${Math.round(scale * 100)} % → ${Math.round(ratio * 100)} %`);
      await screenshot(`07-font-${Math.round(scale * 100)}`);
      if (Math.abs(ratio - scale) > 0.08) throw new Error(`system font size ${Math.round(scale * 100)} %: text in the app is ${Math.round(ratio * 100)} %`);
      if (await page.evaluate(() => document.documentElement.scrollWidth > innerWidth + 1)) throw new Error(`system font size ${Math.round(scale * 100)} %: the page scrolls sideways`);
    }
  } finally {
    adb("shell", "settings", "put", "system", "font_scale", "1.0");
    await sleep(1500);
  }
  return seen.join(", ");
});

// ---------- Report ----------

writeFileSync(path.join(OUT, "console.txt"), consoleLines.join("\n") + "\n");
await browser.close().catch(() => {});
const lines = [
  `## KernTeX Android end-to-end test`,
  ``,
  `${results.length - failures} of ${results.length} checks passed.`,
  ``,
  `| | Check | Time | Detail |`,
  `|---|---|---|---|`,
  ...results.map((r) => `| ${r.ok ? "✅" : "❌"} | ${r.name} | ${r.ms ? (r.ms / 1000).toFixed(1) + " s" : ""} | ${r.detail.replace(/\|/g, "\\|").replace(/\n/g, " ")} |`),
];
writeFileSync(path.join(OUT, "report.md"), lines.join("\n") + "\n");
writeFileSync(path.join(OUT, "report.json"), JSON.stringify(results, null, 2));
if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, lines.join("\n") + "\n");
console.log(`\n${results.length - failures}/${results.length} passed`);
process.exit(failures ? 1 : 0);
