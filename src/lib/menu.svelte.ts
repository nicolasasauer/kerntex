// The native menu bar (desktop app only). It is built from the command
// registry, so every action keeps one definition: the backend lays out the
// menus (src-tauri/src/core/menu.rs), a click comes back as the command id and
// runs here. Shortcuts are only shown in the menu, never registered natively;
// `handleGlobalKey` stays the one place that runs them, so nothing fires twice.

import { platform } from "./platform.svelte";
import { api, isTauri, toAppError, type MenuSpec } from "./api";
import { commands, commandById, isMac } from "./commands.svelte";
import { settings, recentOthers } from "./settings.svelte";
import { ws } from "./workspace.svelte";
import { toast, toastError } from "./toasts.svelte";
import { undo, redo, selectAll } from "@codemirror/commands";

/** Prefix of the standard Edit items (see `EDIT_PREFIX` in core/menu.rs). */
const EDIT_PREFIX = "edit:";

/** Prefix of the File → Open recent items; the project's root follows. */
const RECENT_PREFIX = "recent:";

/** The "Show menu bar" setting applies; macOS always shows its app-wide menu bar. */
function menuBarWanted(): boolean {
  return isMac || settings.menuBar;
}

/** True while the native menu bar is on screen, so the toolbar needs no File menu of its own. */
export function menuBarShown(): boolean {
  return isTauri && !platform.mobile && menuBarWanted();
}

function currentSpec(): MenuSpec {
  return {
    visible: menuBarWanted(),
    commands: commands.map((c) => ({
      id: c.id,
      title: c.title,
      group: c.group,
      shortcut: c.shortcut ?? null,
      enabled: !c.when || c.when(),
    })),
    recent: recentOthers(ws.project?.root).map((r) => ({ id: RECENT_PREFIX + r.root, title: r.name })),
  };
}

/** Keeps the native menu in step with settings and command state. Returns a cleanup function. */
export function initMenu(): () => void {
  if (!isTauri) return () => {}; // the browser mock has no native menu
  let sent = "";
  let wanted = "";
  let busy = false;
  let failed = false;
  // One update at a time, always the newest state last.
  async function flush() {
    if (busy || platform.mobile) return; // phones and tablets have no menu bar
    busy = true;
    while (wanted !== sent) {
      const json = wanted;
      try {
        await api.setMenu(JSON.parse(json));
        sent = json;
        failed = false;
      } catch (e) {
        sent = json; // don't retry the same state in a loop
        if (!failed) toastError(toAppError(e));
        failed = true;
      }
    }
    busy = false;
  }
  const stopEffect = $effect.root(() => {
    $effect(() => {
      wanted = JSON.stringify(currentSpec());
      flush();
    });
  });
  let unlisten: (() => void) | undefined;
  let disposed = false;
  api.onMenuCommand(runMenuItem).then((u) => (disposed ? u() : (unlisten = u)));
  return () => {
    disposed = true;
    stopEffect();
    unlisten?.();
  };
}

function runMenuItem(id: string) {
  if (id.startsWith(EDIT_PREFIX)) {
    editAction(id.slice(EDIT_PREFIX.length));
    return;
  }
  if (id.startsWith(RECENT_PREFIX)) {
    void ws.openProject(id.slice(RECENT_PREFIX.length));
    return;
  }
  const c = commandById(id);
  // The menu may lag behind the state by a moment: check again.
  if (c && (!c.when || c.when())) c.run();
}

type TextField = HTMLInputElement | HTMLTextAreaElement;

/** Undo, copy, paste … for the editor or the focused text field, like the keyboard shortcuts. */
async function editAction(action: string) {
  const el = document.activeElement as HTMLElement | null;
  const view = ws.editor?.view;
  if (view && el && view.dom.contains(el)) {
    view.focus();
    switch (action) {
      case "undo": undo(view); break;
      case "redo": redo(view); break;
      case "selectAll": selectAll(view); break;
      case "cut":
      case "copy": document.execCommand(action); break; // CodeMirror handles the clipboard events
      case "paste": {
        if (document.execCommand("paste")) break;
        const text = await clipboardText();
        if (text != null) view.dispatch(view.state.replaceSelection(text), { userEvent: "input.paste", scrollIntoView: true });
        break;
      }
    }
    return;
  }
  const field = el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement ? (el as TextField) : null;
  if (field || el?.isContentEditable) {
    el!.focus();
    if (action === "paste") {
      if (document.execCommand("paste")) return;
      const text = await clipboardText();
      // insertText keeps the field's own undo history.
      if (text != null) document.execCommand("insertText", false, text);
      return;
    }
    document.execCommand(action);
    return;
  }
  // Nothing editable has the focus: copy still works on selected text.
  if (action === "copy") document.execCommand("copy");
}

async function clipboardText(): Promise<string | null> {
  try {
    return await navigator.clipboard.readText();
  } catch (e) {
    toast({ kind: "error", source: "KernTeX", title: "Couldn't read the clipboard", body: `Paste with Ctrl+V instead.\n\n${String(e)}` });
    return null;
  }
}
