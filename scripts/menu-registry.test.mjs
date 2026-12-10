// node --test scripts/
// The native menu bar is built from the command registry
// (src/lib/commands.svelte.ts) by src-tauri/src/core/menu.rs. These checks
// keep the two in step: every command lands in a menu the table knows, and
// every shortcut can be shown in the menu on each platform.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const read = (p) => readFileSync(new URL(`../${p}`, import.meta.url), "utf8");
const registry = read("src/lib/commands.svelte.ts");
const menuRs = read("src-tauri/src/core/menu.rs");

/** `{ id: "…", …, group: "…", shortcut?: "…" }` entries of `commands`. */
const commands = [...registry.matchAll(/\{ id: "(\w+)"[^\n]*?group: "([^"]+)"(?:, shortcut: "([^"]+)")?/g)].map(
  ([, id, group, shortcut]) => ({ id, group, shortcut }),
);

/** Groups each top-level menu shows (`MENUS` in menu.rs). */
const menuGroups = [...menuRs.match(/const MENUS[^=]*= \[([\s\S]*?)\];/)[1].matchAll(/\("([^"]+)", &\[([^\]]*)\]\)/g)].flatMap(
  ([, , groups]) => [...groups.matchAll(/"([^"]+)"/g)].map((m) => m[1]),
);

/** Command ids menu.rs refers to by name. */
const idsInRust = [
  ...[...menuRs.match(/const APP_MENU_COMMANDS[^=]*= \[([^;]*)\];/)[1].matchAll(/\("(\w+)",/g)].map((m) => m[1]),
  ...[...menuRs.match(/const NOT_ON_MAC[^=]*= \[([^;]*)\];/)[1].matchAll(/"(\w+)"/g)].map((m) => m[1]),
  menuRs.match(/const RECENT_AFTER: &str = "(\w+)";/)[1],
];

test("the registry is parsed", () => {
  assert.ok(commands.length > 30, `only ${commands.length} commands found`);
  assert.ok(menuGroups.includes("File") && menuGroups.includes("Help"));
});

test("every command group has its place in the menu bar", () => {
  const unknown = commands.filter((c) => !menuGroups.includes(c.group));
  assert.deepEqual(unknown, [], "add the group to MENUS in src-tauri/src/core/menu.rs");
});

test("command ids named in menu.rs exist", () => {
  const ids = new Set(commands.map((c) => c.id));
  for (const id of idsInRust) assert.ok(ids.has(id), `menu.rs refers to a command "${id}" the registry doesn't have`);
});

test("every ⌘ shortcut becomes a macOS key equivalent", () => {
  // Keys `mac_accelerator` in menu.rs turns into an accelerator.
  const keyOk = (k) => /^[A-Za-z0-9]$/.test(k) || ["Enter", "=", "-", ",", "."].includes(k);
  for (const { id, shortcut } of commands) {
    if (!shortcut?.includes("Mod")) continue;
    const parts = shortcut.split("+");
    const key = parts.pop();
    assert.ok(keyOk(key), `${id}: key "${key}" of ${shortcut} would show no shortcut in the macOS menu`);
    assert.ok(parts.every((p) => ["Mod", "Shift", "Alt"].includes(p)), `${id}: unknown modifier in ${shortcut}`);
  }
});

test("no command takes a shortcut macOS reserves", () => {
  // ⌘Q quit, ⌘H hide, ⌘M minimize, ⌘W close window (app and Window menus).
  const reserved = ["Mod+Q", "Mod+H", "Mod+M", "Mod+W", "Mod+Alt+H"];
  for (const { id, shortcut } of commands) assert.ok(!reserved.includes(shortcut), `${id}: ${shortcut} is taken on macOS`);
});
