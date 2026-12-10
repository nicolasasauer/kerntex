// JavaScript for Automation (osascript -l JavaScript), macOS only. Reads and
// drives a running app through the Accessibility API (System Events), for
// the macOS menu bar end-to-end test (scripts/macos/menu-e2e.sh).
//
//   osascript -l JavaScript ax.js dump <pid>            menu bar as JSON
//   osascript -l JavaScript ax.js click <pid> <menu> <item>
//   osascript -l JavaScript ax.js focused <pid>         focused element and its ancestors, as JSON
//   osascript -l JavaScript ax.js window <pid>          {x, y, w, h} of the front window
//
// Needs Accessibility access for the calling process (System Settings →
// Privacy & Security → Accessibility).

function proc(pid) {
  const se = Application("System Events");
  const found = se.processes.whose({ unixId: Number(pid) })();
  if (found.length === 0) throw new Error(`no process with pid ${pid}`);
  return found[0];
}

function attr(el, name) {
  try {
    const v = el.attributes.byName(name).value();
    return v === undefined ? null : v;
  } catch (e) {
    return null;
  }
}

function prop(f) {
  try {
    const v = f();
    return v === undefined ? null : v;
  } catch (e) {
    return null;
  }
}

function item(mi, depth) {
  const out = {
    title: prop(() => mi.name()) || "",
    enabled: prop(() => mi.enabled()),
    cmdChar: attr(mi, "AXMenuItemCmdChar"),
    cmdMods: attr(mi, "AXMenuItemCmdModifiers"),
    cmdGlyph: attr(mi, "AXMenuItemCmdGlyph"),
    cmdKey: attr(mi, "AXMenuItemCmdVirtualKey"),
  };
  const subs = prop(() => mi.menus()) || [];
  if (subs.length > 0) {
    const children = prop(() => subs[0].menuItems()) || [];
    // Services can hold dozens of system items; their count is enough.
    out.children = depth > 0 || out.title === "Services" ? children.length : children.map((c) => item(c, depth + 1));
  }
  return out;
}

function dump(pid) {
  const bar = proc(pid).menuBars[0];
  return bar.menuBarItems().map((top) => {
    const menus = prop(() => top.menus()) || [];
    const items = menus.length > 0 ? prop(() => menus[0].menuItems()) || [] : [];
    return { title: prop(() => top.name()) || "", items: items.map((mi) => item(mi, 0)) };
  });
}

function click(pid, menu, title) {
  const p = proc(pid);
  const tops = p.menuBars[0].menuBarItems();
  // The app menu is titled with the app's name; "@app" means "the one after the Apple menu".
  const top = menu === "@app" ? tops[1] : tops.find((t) => prop(() => t.name()) === menu);
  if (!top) throw new Error(`no menu "${menu}"`);
  const items = top.menus[0].menuItems();
  const mi = items.find((i) => prop(() => i.name()) === title);
  if (!mi) throw new Error(`no item "${title}" in menu "${menu}"`);
  mi.click();
  return { clicked: `${prop(() => top.name())} → ${title}` };
}

function focused(pid) {
  let el = attr(proc(pid), "AXFocusedUIElement");
  const chain = [];
  for (let i = 0; el && i < 40; i++) {
    chain.push({
      role: attr(el, "AXRole"),
      subrole: attr(el, "AXSubrole"),
      description: attr(el, "AXDescription"),
      title: attr(el, "AXTitle"),
    });
    el = attr(el, "AXParent");
  }
  return chain;
}

function win(pid) {
  const w = proc(pid).windows[0];
  const [x, y] = w.position();
  const [width, height] = w.size();
  return { x, y, w: width, h: height };
}

function run(argv) {
  const [cmd, pid, ...rest] = argv;
  switch (cmd) {
    case "dump":
      return JSON.stringify(dump(pid));
    case "click":
      return JSON.stringify(click(pid, rest[0], rest[1]));
    case "focused":
      return JSON.stringify(focused(pid));
    case "window":
      return JSON.stringify(win(pid));
    default:
      throw new Error(`unknown command "${cmd}"`);
  }
}
