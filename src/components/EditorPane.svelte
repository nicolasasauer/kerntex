<script lang="ts">
  import { onMount, untrack } from "svelte";
  import X from "@lucide/svelte/icons/x";
  import FileText from "@lucide/svelte/icons/file-text";
  import { createEditor } from "../lib/latex/editor";
  import { searchZotero, citedFromCompletion } from "../lib/zotero.svelte";
  import { ws } from "../lib/workspace.svelte";
  import { settings } from "../lib/settings.svelte";
  import { fmt, ui } from "../lib/commands.svelte";
  import Sigma from "@lucide/svelte/icons/sigma";
  import FilePreview from "./FilePreview.svelte";
  import Image from "@lucide/svelte/icons/image";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import ConflictDialog from "./ConflictDialog.svelte";
  import ContextMenu, { type MenuEntry } from "./ContextMenu.svelte";
  import BookPlus from "@lucide/svelte/icons/book-plus";
  import EyeOff from "@lucide/svelte/icons/eye-off";
  import { api, toAppError } from "../lib/api";
  import { toast, toastError } from "../lib/toasts.svelte";
  import type { EditorView } from "@codemirror/view";
  import type { SpellWord } from "../lib/latex/spell";

  let host: HTMLDivElement | undefined = $state();
  const activeTab = $derived(ws.tabs.find((t) => t.path === ws.active));

  // --- Spell checking ---
  /** Words the user chose to ignore until KernTeX restarts. */
  const ignored = new Set<string>();
  let spellFailed = false;
  let menu: { x: number; y: number; items: MenuEntry[]; version: number } | null = $state(null);
  /** Bumped when a menu opens or closes, so late suggestions don't reopen it. */
  let menuToken = 0;
  function closeMenu() {
    menuToken++;
    menu = null;
  }

  async function spellCheck(path: string, text: string) {
    const p = ws.project;
    if (!settings.spellcheck || !p) return null;
    try {
      const r = await api.spellCheck(p.root, path, text, ws.mainFile, navigator.language || null);
      spellFailed = false;
      if (ignored.size) r.misspelled = r.misspelled.filter(([f, t]) => !ignored.has(text.slice(f, t)));
      return r;
    } catch (e) {
      // Say it once, not after every pause in typing.
      if (!spellFailed) toastError(toAppError(e));
      spellFailed = true;
      return null;
    }
  }

  function spellMenu(x: number, y: number, word: SpellWord, view: EditorView) {
    const lang = word.language === "de-DE" ? "German" : "English";
    const head: MenuEntry[] = [{ heading: `Spelling · ${lang}` }];
    const tail: MenuEntry[] = [
      "separator",
      { label: `Add “${word.text}” to project dictionary`, icon: BookPlus, title: "Saved in .kerntex/dictionary.txt, so it travels with the project", run: () => addWord(word.text) },
      { label: "Ignore until KernTeX restarts", icon: EyeOff, run: () => { ignored.add(word.text); ws.editor?.refreshSpelling(); } },
    ];
    const replace = (s: string) => {
      // Only if the word is still there (the text may have changed meanwhile).
      if (view.state.sliceDoc(word.from, word.to) !== word.text) return;
      view.dispatch({ changes: { from: word.from, to: word.to, insert: s }, userEvent: "input.spell" });
      view.focus();
    };
    const show = (middle: MenuEntry[]) => {
      menu = { x, y, items: [...head, ...middle, ...tail], version: (menu?.version ?? 0) + 1 };
    };
    const token = ++menuToken;
    // Suggestions usually arrive at once; if not, show the menu without them first.
    const loading = setTimeout(() => token === menuToken && show([{ label: "Finding suggestions…", disabled: true, run: () => {} }]), 80);
    api
      .spellSuggest(word.language, word.text)
      .then((list) => {
        clearTimeout(loading);
        if (token !== menuToken) return; // closed or reopened meanwhile
        show(list.length ? list.map((s) => ({ label: s, run: () => replace(s) })) : [{ label: "No suggestions", disabled: true, run: () => {} }]);
      })
      .catch((e) => {
        clearTimeout(loading);
        if (token === menuToken) closeMenu();
        toastError(toAppError(e));
      });
  }

  async function addWord(word: string) {
    const p = ws.project;
    if (!p) return;
    try {
      await api.spellAddWord(p.root, word);
      ws.editor?.refreshSpelling();
      toast({ kind: "success", source: "KernTeX", title: `Added “${word}” to the project dictionary`, body: "Stored in .kerntex/dictionary.txt" });
    } catch (e) {
      toastError(toAppError(e));
    }
  }

  // Check again when spell checking is switched, or the language or main file changes.
  $effect(() => {
    void [settings.spellcheck, ws.project?.settings.spellLanguage, ws.mainFile];
    untrack(() => ws.editor?.refreshSpelling());
  });

  onMount(() => {
    const editor = createEditor(
      host!,
      {
        onChange: (path, text) => ws.onEdit(path, text),
        getRefs: () => ws.refs,
        searchZotero,
        onZoteroCite: citedFromCompletion,
        getDiagnostics: (path) => ws.diagnostics.filter((d) => d.file === path),
        getPreamble: (path) => ws.preambleFor(path),
        getPreambleIncludes: () => ws.preambleIncludedText(),
        packageLoads: (pkg) => ws.packageLoadsOf(pkg),
        openAt: (path, line) => void ws.openFile(path, line),
        removeLine: (path, line) => void ws.removeLine(path, line),
        addPackage: (pkg) => ws.addPackage(pkg, { reveal: true }),
        mathMacros: (path) => ws.mathMacros(path),
        editFormula: (view, pos) => {
          view.dispatch({ selection: { anchor: pos } });
          ui.formula = true;
        },
        formulaShortcut: fmt("Alt+="),
        spellCheck,
        spellMenu,
        showInPdf: (path, line) => ws.showInPdf(path, line),
        onCursor: (path, line) => {
          ws.cursor = { path, line };
        },
      },
      { fontSize: settings.fontSize, wrap: settings.wrap, completionAccept: settings.completionAccept, onSave: () => ws.save() },
    );
    ws.editor = editor;
    // Tabs may have been opened before the editor mounted.
    for (const t of ws.tabs) if (t.kind === "text") editor.open(t.path, t.saved);
    if (ws.active && activeTab?.kind === "text") editor.open(ws.active, "");
    return () => {
      ws.editor = null;
      editor.destroy();
    };
  });

  $effect(() => {
    ws.editor?.setOptions({ fontSize: settings.fontSize, wrap: settings.wrap, completionAccept: settings.completionAccept });
  });

  function name(path: string) {
    return path.split("/").pop();
  }

  /** Keys on the tab list: arrows / Home / End open the next file (and keep focus on its tab), Delete closes the focused one. */
  function tabKeys(e: KeyboardEvent) {
    const list = e.currentTarget as HTMLElement;
    const tabs = [...list.querySelectorAll<HTMLButtonElement>('[role="tab"]')];
    const i = tabs.indexOf(document.activeElement as HTMLButtonElement);
    if (i < 0) return;
    if (e.key === "Delete") {
      e.preventDefault();
      const path = tabs[i].dataset.path!;
      const to = tabs[i + 1] ?? tabs[i - 1];
      ws.closeTab(path);
      // Keep keyboard focus in the tab list (on the tab that takes its place).
      if (to) requestAnimationFrame(() => list.querySelector<HTMLElement>(`[data-path="${CSS.escape(to.dataset.path!)}"]`)?.focus());
      return;
    }
    const n = e.key === "ArrowRight" ? (i + 1) % tabs.length : e.key === "ArrowLeft" ? (i - 1 + tabs.length) % tabs.length : e.key === "Home" ? 0 : e.key === "End" ? tabs.length - 1 : -1;
    if (n < 0) return;
    e.preventDefault();
    ws.activate(tabs[n].dataset.path!);
    tabs[n].focus();
  }
</script>

<div class="pane">
  <!-- WAI-ARIA tabs: one Tab stop (the open file); ←/→/Home/End switch files, Delete closes one.
       The close buttons are for the pointer, so the tab list holds only tabs. -->
  <div class="tabbar">
  <div class="tabs" role="tablist" aria-label="Open files" tabindex="-1" onkeydown={tabKeys}>
    {#each ws.tabs as tab (tab.path)}
      <div class="tab" class:active={ws.active === tab.path} role="presentation">
        <button
          class="tab-label"
          role="tab"
          aria-selected={ws.active === tab.path}
          tabindex={ws.active === tab.path ? 0 : -1}
          aria-keyshortcuts="Delete"
          data-path={tab.path}
          title={tab.path}
          onclick={() => ws.activate(tab.path)}
          onauxclick={(e) => e.button === 1 && ws.closeTab(tab.path)}
        >
          {#if tab.kind === "preview"}<Image size={13} />{/if}
          {#if tab.conflict}<span class="conflict-icon" title="Changed outside KernTeX"><TriangleAlert size={13} /></span>{/if}
          {name(tab.path)}
          {#if ws.mainFile === tab.path}<span class="main-tag">main</span>{/if}
        </button>
        <button class="close" class:dirty={tab.dirty} title={tab.dirty ? "Unsaved changes — click to save and close" : "Close"} aria-label="Close {name(tab.path)}" tabindex="-1" aria-hidden="true" onclick={() => ws.closeTab(tab.path)}>
          <span class="dot"></span>
          <X size={13} />
        </button>
      </div>
    {/each}
  </div>
  {#if /\.(tex|ltx|typ)$/i.test(ws.active ?? "") && activeTab?.kind === "text"}
    <button type="button" class="formula-btn" title="Insert or edit a formula without knowing the commands ({fmt('Alt+=')})" onclick={() => (ui.formula = true)}>
      <Sigma size={14} aria-hidden="true" /><span>Formula</span>
    </button>
  {/if}
  </div>
  {#if activeTab?.conflict}
    {@const deleted = activeTab.conflict.disk === null}
    {@const path = activeTab.path}
    <div class="conflict" role="alert">
      <TriangleAlert size={16} />
      <p>
        <strong>“{name(path)}” was {deleted ? "deleted" : "changed"} outside KernTeX</strong>
        <span class="muted">(e.g. by Git or another program) while you had unsaved edits. KernTeX won't save until you choose.</span>
      </p>
      <div class="conflict-actions">
        {#if deleted}
          <button class="btn small" onclick={() => ws.loadTheirs(path)} title="Discard your unsaved edits">Close file</button>
          <button class="btn small primary" onclick={() => ws.keepMine(path)} title="Save your version again">Keep mine</button>
        {:else}
          <button class="btn small" onclick={() => (ws.comparing = path)}>Compare</button>
          <button class="btn small" onclick={() => ws.loadTheirs(path)} title="Discard your unsaved edits">Load version on disk</button>
          <button class="btn small primary" onclick={() => ws.keepMine(path)} title="Save your version over the one on disk">Keep mine</button>
        {/if}
      </div>
    </div>
  {/if}
  <div class="host" class:hidden={!ws.active || activeTab?.kind !== "text"} bind:this={host}></div>
  {#if activeTab?.kind === "preview"}
    {#key activeTab.path}<FilePreview path={activeTab.path} />{/key}
  {:else if !ws.active}
    <div class="empty">
      <FileText size={34} strokeWidth={1.4} />
      <p>Open a file from the tree on the left.</p>
      <p class="muted"><kbd>{fmt("Mod+K")}</kbd> shows all commands</p>
    </div>
  {/if}
</div>
{#if menu}
  {#key menu.version}
    <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={closeMenu} />
  {/key}
{/if}
{#if ws.comparing}
  {@const p = ws.comparing}
  <ConflictDialog path={p} onClose={() => (ws.comparing = null)} />
{/if}

<style>
  .pane {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-height: 0;
    background: var(--editor-bg);
  }
  .tabbar {
    flex: none;
    display: flex;
    align-items: stretch;
    height: var(--panel-head-h);
    background: var(--surface);
    border-bottom: 1px solid var(--border);
  }
  .tabs {
    flex: 1;
    min-width: 0;
    display: flex;
    overflow-x: auto;
    scrollbar-width: none;
  }
  .formula-btn {
    flex: none;
    display: flex;
    align-items: center;
    gap: 5px;
    margin: 4px 6px;
    padding: 0 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--surface);
    color: var(--text);
    font: inherit;
    font-size: var(--text-sm);
    cursor: pointer;
  }
  .formula-btn:hover {
    background: var(--hover);
    border-color: var(--accent);
  }
  .tab {
    display: flex;
    align-items: center;
    border-right: 1px solid var(--border);
    color: var(--text-muted);
    position: relative;
    flex: none;
  }
  .tab.active {
    background: var(--editor-bg);
    color: var(--text);
  }
  .tab.active::after {
    content: "";
    position: absolute;
    left: 0;
    right: 0;
    top: 0;
    height: 2px;
    background: var(--accent);
  }
  .tab-label {
    display: flex;
    align-items: center;
    gap: var(--space-1_5);
    height: 100%;
    padding: 0 var(--space-1) 0 var(--space-3);
    border: none;
    background: transparent;
    cursor: pointer;
    white-space: nowrap;
  }
  .tab:not(.active):hover {
    background: var(--hover);
  }
  .tab-label:active {
    background: var(--pressed);
  }
  .main-tag {
    font-size: 10px;
    line-height: 16px;
    padding: 0 var(--space-1);
    border-radius: var(--radius-xs);
    background: var(--accent-soft);
    color: var(--accent);
    font-weight: var(--weight-semibold);
  }
  .close {
    display: grid;
    place-items: center;
    width: var(--control-h-sm);
    height: var(--control-h-sm);
    margin-right: var(--space-1);
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
    transition: background var(--dur-fast) var(--ease), color var(--dur-fast) var(--ease);
  }
  .close > :global(*) {
    grid-area: 1 / 1;
  }
  .close:hover {
    background: var(--hover);
    color: var(--text);
  }
  .close:active {
    background: var(--pressed);
  }
  .close .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--warning);
    display: none;
  }
  .close.dirty .dot {
    display: block;
  }
  .close.dirty :global(svg) {
    display: none;
  }
  .close.dirty:hover .dot {
    display: none;
  }
  .close.dirty:hover :global(svg) {
    display: block;
  }
  .conflict-icon {
    display: inline-flex;
    color: var(--warning);
  }
  .conflict {
    flex: none;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    background: var(--warning-soft);
    border-bottom: 1px solid var(--border);
    color: var(--text);
    font-size: var(--text-sm);
  }
  .conflict > :global(svg) {
    flex: none;
    color: var(--warning);
  }
  .conflict p {
    flex: 1;
    margin: 0;
    min-width: 0;
  }
  .conflict-actions {
    flex: none;
    display: flex;
    gap: var(--space-1_5);
  }
  .btn.small {
    height: 26px;
    padding: 0 var(--space-2);
    font-size: var(--text-sm);
  }
  .host {
    flex: 1;
    min-height: 0;
    user-select: text;
  }
  .host.hidden {
    display: none;
  }
  .empty {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-1);
    color: var(--text-faint);
  }
  .empty p {
    margin: var(--space-1) 0 0;
    color: var(--text-muted);
  }
</style>
