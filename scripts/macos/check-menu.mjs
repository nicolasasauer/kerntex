// node scripts/macos/check-menu.mjs <menu.json>
//
// Checks the macOS menu bar of the running app, as read through the
// Accessibility API by `ax.js dump`, against the command registry
// (src/lib/commands.svelte.ts) and the layout rules in
// src-tauri/src/core/menu.rs. Prints every problem and exits with 1 if
// there are any. Runs in the "macOS menu" workflow (CONTRIBUTING.md).
import { readFileSync } from "node:fs";

const read = (p) => readFileSync(new URL(`../../${p}`, import.meta.url), "utf8");
const bar = JSON.parse(readFileSync(process.argv[2], "utf8"));
const registry = read("src/lib/commands.svelte.ts");
const menuRs = read("src-tauri/src/core/menu.rs");

// --- What menu.rs and the registry say ------------------------------------

/** Registry entries: one `{ id: "…", … }` per line of `commands`. */
const commands = [...registry.matchAll(/^\s*\{ id: "(\w+)",.*$/gm)].map(([line, id]) => {
  const title = line.match(/title: "([^"]*)"/)?.[1] ?? line.match(/title: `([^`$]*)/)?.[1];
  return { id, title, literal: /title: "/.test(line), group: line.match(/group: "([^"]+)"/)?.[1], shortcut: line.match(/shortcut: "([^"]+)"/)?.[1] };
});
const MENUS = [...menuRs.match(/const MENUS[^=]*= \[([\s\S]*?)\];/)[1].matchAll(/\("&?([^"]+)", &\[([^\]]*)\]\)/g)].map(([, title, groups]) => ({
  title,
  groups: [...groups.matchAll(/"([^"]+)"/g)].map((m) => m[1]),
}));
const APP_MENU = Object.fromEntries([...menuRs.match(/const APP_MENU_COMMANDS[^=]*= \[([^;]*)\];/)[1].matchAll(/\("(\w+)", "([^"]+)"\)/g)].map((m) => [m[1], m[2]]));
const NOT_ON_MAC = [...menuRs.match(/const NOT_ON_MAC[^=]*= \[([^;]*)\];/)[1].matchAll(/"(\w+)"/g)].map((m) => m[1]);

// --- Helpers ---------------------------------------------------------------

const problems = [];
const fail = (msg) => problems.push(msg);
const ok = (cond, msg) => cond || fail(msg);

// AXMenuItemCmdModifiers: 0 = ⌘ alone; bits: 1 Shift, 2 Option, 4 Control, 8 no ⌘.
const SHIFT = 1, OPTION = 2, CONTROL = 4, NO_CMD = 8;
function keyName(i) {
  if (i.cmdChar == null && i.cmdGlyph == null) return null;
  const m = i.cmdMods ?? 0;
  const mods = `${m & CONTROL ? "⌃" : ""}${m & OPTION ? "⌥" : ""}${m & SHIFT ? "⇧" : ""}${m & NO_CMD ? "" : "⌘"}`;
  const ch = i.cmdChar == null ? `glyph${i.cmdGlyph}` : i.cmdChar === "\r" || i.cmdChar === "\u0003" ? "↩" : i.cmdChar.toUpperCase();
  return mods + ch;
}
/** The key equivalent `mac_accelerator` in menu.rs gives a registry shortcut, as `keyName` shows it; null for none. */
function expectedKey(shortcut) {
  if (!shortcut || !shortcut.includes("Mod")) return null;
  const parts = shortcut.endsWith("++") ? null : shortcut.split("+");
  if (!parts) return null;
  const key = parts.pop();
  if (!(/^[A-Za-z0-9]$/.test(key) || ["Enter", "=", "-", ",", "."].includes(key))) return null;
  return `${parts.includes("Alt") ? "⌥" : ""}${parts.includes("Shift") ? "⇧" : ""}⌘${key === "Enter" ? "↩" : key.toUpperCase()}`;
}
const titles = (items) => items.map((i) => i.title);
const label = (t) => t.replace(/&&/g, "&").replace(/\t/g, " ");
const findTop = (title) => bar.find((t) => t.title === title);
const find = (menu, pred) => menu?.items.find((i) => (typeof pred === "string" ? i.title === pred : pred(i.title)));
function expectItem(menu, title, key, what) {
  const i = find(menu, title);
  if (!i) return fail(`${menu?.title ?? "?"}: no item ${what ?? JSON.stringify(title)} (has: ${titles(menu?.items ?? []).join(" | ")})`);
  if (key !== undefined) ok(keyName(i) === key, `${menu.title} → ${i.title}: key equivalent ${keyName(i) ?? "none"}, expected ${key ?? "none"}`);
  return i;
}

// --- The menu bar ------------------------------------------------------------

const appName = bar[1]?.title;
const registryMenus = MENUS.filter((m) => commands.some((c) => m.groups.includes(c.group) && !NOT_ON_MAC.includes(c.id) && !(c.id in APP_MENU)) || m.title === "Edit");
const expectedTops = [registryMenus.map((m) => m.title), "Window"].flat();
// Help stays last, Window right before it.
expectedTops.splice(expectedTops.indexOf("Help"), 1);
expectedTops.push("Help");
ok(bar[0]?.title === "Apple", `first menu is ${JSON.stringify(bar[0]?.title)}, expected the Apple menu`);
ok(appName === "KernTeX", `the app menu is titled ${JSON.stringify(appName)}, expected "KernTeX"`);
ok(
  JSON.stringify(titles(bar.slice(2))) === JSON.stringify(expectedTops),
  `menus are ${titles(bar.slice(2)).join(", ")}; expected ${expectedTops.join(", ")}`,
);

// App menu: About, Settings… from the registry, then the system's items.
const app = bar[1];
if (app) {
  expectItem(app, APP_MENU.about, null);
  expectItem(app, APP_MENU.settings, expectedKey(commands.find((c) => c.id === "settings")?.shortcut));
  const services = expectItem(app, "Services");
  ok(services && services.children !== undefined, "app menu → Services has no submenu");
  expectItem(app, (t) => /^Hide(?! Others)/.test(t), "⌘H", "Hide KernTeX");
  expectItem(app, "Hide Others", "⌥⌘H");
  expectItem(app, "Show All", null);
  expectItem(app, (t) => /^Quit/.test(t), "⌘Q", "Quit KernTeX");
  ok(app.items.at(-1)?.title.startsWith("Quit"), "Quit is not the last item of the app menu");
}

// Edit: the native items first, then the registry's Edit commands.
const edit = findTop("Edit");
if (edit) {
  const head = titles(edit.items.slice(0, 7));
  ok(
    JSON.stringify(head) === JSON.stringify(["Undo", "Redo", "", "Cut", "Copy", "Paste", "Select All"]),
    `Edit starts with ${head.map((t) => t || "—").join(", ")}; expected Undo, Redo, —, Cut, Copy, Paste, Select All`,
  );
  for (const [t, k] of [["Undo", "⌘Z"], ["Redo", "⇧⌘Z"], ["Cut", "⌘X"], ["Copy", "⌘C"], ["Paste", "⌘V"], ["Select All", "⌘A"]]) expectItem(edit, t, k);
}

// File ends with Close Window; Window holds Minimize and Zoom.
const file = findTop("File");
if (file) expectItem(file, "Close Window", "⌘W");
const windowMenu = findTop("Window");
if (windowMenu) {
  expectItem(windowMenu, "Minimize", "⌘M");
  expectItem(windowMenu, "Zoom");
}

// Every registry command in its menu, in registry order, with its key equivalent.
for (const m of MENUS) {
  const top = findTop(m.title);
  const wanted = commands.filter((c) => m.groups.includes(c.group) && !NOT_ON_MAC.includes(c.id) && !(c.id in APP_MENU));
  if (!top) continue; // reported above
  // One section per group: registry order holds within a group.
  const last = {};
  for (const c of wanted) {
    const want = label(c.title);
    const idx = top.items.findIndex((i) => (c.literal ? i.title === want : i.title.startsWith(want)));
    if (idx < 0) {
      fail(`${m.title}: command "${c.id}" (${want}) is missing`);
      continue;
    }
    ok(idx > (last[c.group] ?? -1), `${m.title}: "${want}" is out of registry order`);
    last[c.group] = idx;
  }
  // Sections in the order of their groups.
  const firsts = m.groups.map((g) => top.items.findIndex((i) => wanted.some((c) => c.group === g && i.title.startsWith(label(c.title))))).filter((i) => i >= 0);
  ok(firsts.every((v, k) => k === 0 || v > firsts[k - 1]), `${m.title}: sections are not in the order ${m.groups.join(", ")}`);
  for (const c of wanted) {
    const want = label(c.title);
    const idx = top.items.findIndex((i) => (c.literal ? i.title === want : i.title.startsWith(want)));
    if (idx < 0) continue;
    const i = top.items[idx];
    const key = expectedKey(c.shortcut);
    ok(keyName(i) === key, `${m.title} → ${i.title}: key equivalent ${keyName(i) ?? "none"}, expected ${key ?? "none"}${c.shortcut ? ` (registry: ${c.shortcut})` : ""}`);
  }
}
for (const id of NOT_ON_MAC) {
  const c = commands.find((x) => x.id === id);
  ok(!bar.some((t) => t.items.some((i) => i.title === label(c?.title ?? ""))), `"${id}" should not be in the macOS menu bar`);
}
for (const [id, l] of Object.entries(APP_MENU)) {
  const c = commands.find((x) => x.id === id);
  const elsewhere = bar.slice(2).some((t) => t.items.some((i) => i.title === label(c?.title ?? "") || i.title === l));
  ok(!elsewhere, `"${id}" should only be in the app menu`);
}

// A project is open (the example project on first start), so its commands are enabled.
for (const [menu, id] of [["File", "save"], ["File", "newFile"]]) {
  const c = commands.find((x) => x.id === id);
  const i = find(findTop(menu), label(c.title));
  if (i) ok(i.enabled === true, `${menu} → ${i.title} is disabled although a project is open`);
}

// No key equivalent twice; ⌘Q / ⌘H / ⌘M / ⌘W only for the system's items.
const seen = new Map();
const walk = (items, path) => {
  for (const i of items) {
    const k = keyName(i);
    if (k) {
      if (seen.has(k)) fail(`${k} is used twice: ${seen.get(k)} and ${path} → ${i.title}`);
      else seen.set(k, `${path} → ${i.title}`);
    }
    if (Array.isArray(i.children)) walk(i.children, `${path} → ${i.title}`);
  }
};
for (const t of bar.slice(1)) walk(t.items, t.title);
const reserved = { "⌘Q": /^Quit/, "⌘H": /^Hide(?! Others)/, "⌘M": /^Minimize$/, "⌘W": /^Close( Window)?$/ };
for (const [k, re] of Object.entries(reserved)) {
  const owner = seen.get(k);
  ok(owner && re.test(owner.split(" → ").at(-1)), `${k} belongs to ${owner ?? "nothing"}, expected the system's item`);
}

// --- Report ------------------------------------------------------------------

console.log(`Menu bar: ${titles(bar).join(" | ")}`);
for (const t of bar.slice(1)) {
  console.log(`\n${t.title}`);
  for (const i of t.items) {
    if (!i.title) console.log("  ────");
    else console.log(`  ${i.enabled === false ? "(off) " : ""}${i.title}${keyName(i) ? `   ${keyName(i)}` : ""}${i.children !== undefined ? "  ▸" : ""}`);
  }
}
if (problems.length) {
  console.log(`\n${problems.length} problem(s):`);
  for (const p of problems) console.log(`::error title=macOS menu::${p}`);
  process.exit(1);
}
console.log(`\nAll checks passed (${commands.length} registry commands, ${seen.size} key equivalents).`);
