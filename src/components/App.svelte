<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { git } from "../lib/git.svelte";
  import { ws } from "../lib/workspace.svelte";
  import { settings, effectiveTheme, setSystemDark } from "../lib/settings.svelte";
  import { ui, handleGlobalKey } from "../lib/commands.svelte";
  import { isTauri } from "../lib/api";
  import { initMenu } from "../lib/menu.svelte";
  import { toast } from "../lib/toasts.svelte";
  import { checkCrashReport } from "../lib/crash";
  import Toolbar from "./Toolbar.svelte";
  import StartScreen from "./StartScreen.svelte";
  import FileTree from "./FileTree.svelte";
  import GitPanel from "./GitPanel.svelte";
  import OutlinePanel from "./OutlinePanel.svelte";
  import SearchPanel from "./SearchPanel.svelte";
  import EditorPane from "./EditorPane.svelte";
  import PdfView from "./PdfView.svelte";
  import ProblemsPanel from "./ProblemsPanel.svelte";
  import CommandPalette from "./CommandPalette.svelte";
  import SettingsDialog from "./SettingsDialog.svelte";
  import NewProjectDialog from "./NewProjectDialog.svelte";
  import AboutDialog from "./AboutDialog.svelte";
  import FormulaDialog from "./FormulaDialog.svelte";
  import McpDialog from "./McpDialog.svelte";
  import GitSignInDialog from "./GitSignInDialog.svelte";
  import MergeDialog from "./MergeDialog.svelte";
  import { mcp, initMcp } from "../lib/mcp.svelte";
  import { loadZoteroAccount } from "../lib/zotero.svelte";
  import Toasts from "./Toasts.svelte";
  import Splitter from "./Splitter.svelte";
  import MobileStart from "./MobileStart.svelte";
  import CloneDialog from "./CloneDialog.svelte";
  import GitAccountsDialog from "./GitAccountsDialog.svelte";
  import KeyBar from "./KeyBar.svelte";
  import FolderTree from "@lucide/svelte/icons/folder-tree";
  import Code from "@lucide/svelte/icons/code";
  import FileText from "@lucide/svelte/icons/file-text";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import GitBranch from "@lucide/svelte/icons/git-branch";
  import { platform, viewport, isCompact, initPlatform } from "../lib/platform.svelte";
  import { github } from "../lib/github.svelte";
  import { setSystemBarTheme, onIncoming, onSystemDark } from "../lib/device";
  import type { MobileView } from "../lib/commands.svelte";

  let dragging = $state(false);
  let main: HTMLDivElement | undefined = $state();

  $effect(() => {
    document.documentElement.dataset.theme = effectiveTheme();
    // Android: status and navigation bar colours follow the app's theme.
    if (platform.mobile) setSystemBarTheme(settings.theme);
  });

  const compact = $derived(isCompact());
  /**
   * The sidebar floats over the editor instead of taking a column: tablets in portrait,
   * and narrow desktop windows (a small window, or 200 % zoom), where a 240 px column
   * would leave the editor a few words per line.
   */
  const overlayTree = $derived(!compact && viewport.width < (platform.mobile ? 1000 : 800));
  const errorCount = $derived(ws.diagnostics.filter((d) => d.severity === "error").length);
  /** Editor focused on a phone: show the extra keys, hide the tab bar while typing. */
  let editorFocused = $state(false);

  // Phone: opening a file (tree, problem, PDF jump) shows the editor.
  let lastActive: string | null = null;
  $effect(() => {
    const a = ws.active;
    if (a && a !== lastActive && compact) untrack(() => (ui.mobileView = "editor"));
    if (a && a !== lastActive && overlayTree && L.side !== "git") untrack(() => (L.treeOpen = false));
    lastActive = a;
  });
  // Tablet in portrait: start with the editor and PDF, the sidebar a tap away.
  // (Desktop keeps the sidebar as the person left it; it closes once they pick a file.)
  $effect(() => {
    if (ws.project?.root && overlayTree && platform.mobile) untrack(() => (L.treeOpen = false));
  });

  /** Close the floating sidebar and give focus back to the toolbar button that opens it. */
  function closeOverlayTree() {
    L.treeOpen = false;
    queueMicrotask(() => document.querySelector<HTMLElement>('header [aria-label="Toggle file tree"]')?.focus());
  }
  // A finished, successful build on a phone: point at the PDF.
  let pdfFresh = $state(false);
  $effect(() => {
    const st = ws.status;
    if (st.state === "done" && st.result.ok && !st.result.canceled) untrack(() => (pdfFresh = ui.mobileView !== "pdf"));
  });
  $effect(() => {
    if (ui.mobileView === "pdf") pdfFresh = false;
  });

  const TABS: { id: MobileView; label: string; icon: typeof Code }[] = [
    { id: "files", label: "Files", icon: FolderTree },
    { id: "editor", label: "Edit", icon: Code },
    { id: "pdf", label: "PDF", icon: FileText },
    { id: "problems", label: "Problems", icon: CircleAlert },
    { id: "git", label: "Git", icon: GitBranch },
  ];

  /** Android back button: close what's on top, step back, then leave the app. */
  async function back(): Promise<void> {
    const anyOpen = document.querySelector(".ctx-menu, .context-menu, [role=menu]");
    if (anyOpen) {
      document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
      return;
    }
    if (ui.palette) return void (ui.palette = false);
    if (ui.settings) return void (ui.settings = false);
    if (ui.formula) return void (ui.formula = false);
    if (ui.newProject) return void (ui.newProject = false);
    if (ui.about) return void (ui.about = false);
    if (ui.clone) return void (ui.clone = false);
    if (ui.gitAccounts) return void (ui.gitAccounts = false);
    if (ws.project) {
      if (compact && ui.mobileView !== "editor") return void (ui.mobileView = "editor");
      await ws.closeProject();
      return;
    }
    if (!isTauri) return;
    const { exit } = await import("@tauri-apps/api/app");
    await exit(0);
  }

  async function handleDrop(paths: string[]) {
    const p = paths[0];
    if (!p) return;
    if (/\.zip$/i.test(p)) await ws.importZip(p);
    else if (/\.(tex|bib|pdf|png|jpe?g)$/i.test(p)) {
      toast({ kind: "info", source: "KernTeX", title: "Drop a folder or a .zip", body: "To open a project, drop its folder (or an Overleaf ZIP) here." });
    } else await ws.openProject(p);
  }

  /** Project folder under a (physical-pixel) drop position, or null if not over the tree. */
  function treeDirAt(px: number, py: number): string | null {
    if (!ws.project) return null;
    const dpr = window.devicePixelRatio || 1;
    const el = document.elementFromPoint(px / dpr, py / dpr);
    if (!el?.closest(".filetree")) return null;
    const row = el.closest<HTMLElement>("[data-dir]");
    return row?.dataset.dir ?? "";
  }

  // Git status follows the open project and every write KernTeX makes.
  $effect(() => {
    void ws.project?.root;
    void ws.fsVersion;
    untrack(() => git.schedule(ws.fsVersion === 0 ? 0 : 400));
  });

  onMount(() => {
    void loadZoteroAccount();
    initPlatform().then(async () => {
      // A GitHub sign-in started before the app was closed may still wait for its confirmation.
      if (platform.githubSignIn) void github.resume();
      if (!platform.mobile || !isTauri) return;
      onIncoming((zip) => void ws.importZipFromPath(zip));
      onSystemDark(setSystemDark);
      const { onBackButtonPress } = await import("@tauri-apps/api/app");
      await onBackButtonPress(() => void back());
    });
    const focusIn = (e: FocusEvent) => (editorFocused = !!(e.target as HTMLElement | null)?.closest?.(".cm-editor"));
    window.addEventListener("focusin", focusIn);
    window.addEventListener("focusout", () => setTimeout(() => (editorFocused = !!document.activeElement?.closest(".cm-editor")), 0));
    ws.init();
    void checkCrashReport();
    initMcp();
    git.init();
    const disposeMenu = initMenu();
    // Changes made outside KernTeX (terminal, other editors): re-check on focus.
    // Back in front: also ask the remote what's new (at most every couple of minutes).
    const onFocus = () => {
      git.schedule(100);
      void git.checkRemote();
    };
    window.addEventListener("focus", onFocus);
    // While KernTeX is open, look for new commits on the remote now and then.
    const remoteTimer = setInterval(() => {
      if (document.visibilityState === "visible") void git.checkRemote();
    }, 5 * 60_000);
    // Dev-only handle for automated UI checks (stripped from production builds).
    if (import.meta.env.DEV) (window as unknown as { __kerntex: unknown }).__kerntex = ws;
    let unlisten: (() => void) | undefined;
    if (isTauri) {
      import("@tauri-apps/api/webview").then(async ({ getCurrentWebview }) => {
        unlisten = await getCurrentWebview().onDragDropEvent((e) => {
          const t = e.payload.type;
          if (t === "leave") {
            dragging = false;
            ui.dropDir = null;
            return;
          }
          // Over the file tree of an open project → add files to the folder under the pointer.
          const dir = "position" in e.payload ? treeDirAt(e.payload.position.x, e.payload.position.y) : null;
          if (t === "enter" || t === "over") {
            ui.dropDir = dir;
            dragging = dir === null;
          } else if (t === "drop") {
            dragging = false;
            ui.dropDir = null;
            if (dir !== null) ws.addFiles(dir, e.payload.paths);
            else handleDrop(e.payload.paths);
          }
        });
      });
    }
    // First start: open the example project, compiled.
    if (!settings.welcomed && settings.recent.length === 0 && !new URLSearchParams(location.search).has("mobile")) ws.openWelcome();
    const params = new URLSearchParams(location.search);
    if (!isTauri && params.has("demo")) ws.openWelcome();

    const beforeUnload = () => {
      if (ws.dirtyCount > 0) ws.saveAll();
    };
    window.addEventListener("beforeunload", beforeUnload);
    // Closing the window waits for the save, and asks before edits
    // that can't be saved (changed outside, read-only) are dropped.
    let unlistenClose: (() => void) | undefined;
    let disposed = false;
    if (isTauri) {
      void import("@tauri-apps/api/window").then(async ({ getCurrentWindow }) => {
        const un = await getCurrentWindow().onCloseRequested(async (event) => {
          if (!(await ws.confirmDiscard())) event.preventDefault();
        });
        if (disposed) un();
        else unlistenClose = un;
      });
    }
    // Android may end an app in the background without warning: save when it leaves the screen.
    const hidden = () => {
      if (document.visibilityState === "hidden" && ws.dirtyCount > 0) ws.saveAll();
      // Back on screen (Android doesn't always send focus): ask the remote what's new.
      if (document.visibilityState === "visible") void git.checkRemote();
    };
    document.addEventListener("visibilitychange", hidden);
    return () => {
      unlisten?.();
      disposeMenu();
      ws.dispose();
      window.removeEventListener("beforeunload", beforeUnload);
      disposed = true;
      unlistenClose?.();
      document.removeEventListener("visibilitychange", hidden);
      window.removeEventListener("focus", onFocus);
      clearInterval(remoteTimer);
    };
  });

  const L = settings.layout;
</script>

<svelte:window onkeydown={handleGlobalKey} />

{#snippet sidebar()}
  {#if L.side === "git"}<GitPanel />{:else if L.side === "outline"}<OutlinePanel />{:else if L.side === "search"}<SearchPanel />{:else}<FileTree />{/if}
{/snippet}

<div class="app">
  {#if ws.project || !platform.mobile}<Toolbar />{/if}

  {#if ws.project && compact}
    <!-- Phone: one panel at a time, all kept alive (editor state, PDF position). -->
    <main class="phone">
      <h1 class="sr-only">{ws.project.name} — KernTeX</h1>
      <div class="pane" class:shown={ui.mobileView === "files"}><FileTree /></div>
      <div class="pane" class:shown={ui.mobileView === "git"}><GitPanel /></div>
      <div class="pane editor" class:shown={ui.mobileView === "editor"}>
        <EditorPane />
        {#if editorFocused && ui.mobileView === "editor"}<KeyBar />{/if}
      </div>
      <div class="pane" class:shown={ui.mobileView === "pdf"}><PdfView /></div>
      <div class="pane" class:shown={ui.mobileView === "problems"}><ProblemsPanel fill /></div>
    </main>
    {#if !(viewport.keyboard && editorFocused)}
      <nav class="tabbar" aria-label="Views">
        {#each TABS as t (t.id)}
          <button class="tab" class:on={ui.mobileView === t.id} aria-current={ui.mobileView === t.id ? "page" : undefined} onclick={() => (ui.mobileView = t.id)}>
            <span class="ti">
              <t.icon size={21} />
              {#if t.id === "problems" && errorCount > 0}<span class="badge">{errorCount}</span>{/if}
              {#if t.id === "pdf" && pdfFresh}<span class="dot"></span>{/if}
            </span>
            <span class="tl">{t.label}</span>
          </button>
        {/each}
      </nav>
    {/if}
  {:else if ws.project}
    <div class="workspace" class:overlay-tree={overlayTree} bind:this={main}>
      {#if L.treeOpen && overlayTree}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <div class="scrim" onclick={() => (L.treeOpen = false)}></div>
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <aside class="tree floating" aria-label="Project sidebar" onkeydown={(e) => e.key === "Escape" && !e.defaultPrevented && (e.preventDefault(), closeOverlayTree())} style:width="{Math.max(L.tree, 300)}px">
          {@render sidebar()}
        </aside>
      {:else if L.treeOpen}
        <aside class="tree" aria-label="Project sidebar" style:width="{L.tree}px">
          {@render sidebar()}
        </aside>
        <Splitter
          dir="x"
          onDrag={(dx) => (L.tree = Math.max(160, Math.min(520, L.tree + dx)))}
          label="Resize file tree"
        />
      {/if}

      <!-- Under the floating sidebar: out of reach until it closes, like under a dialog. -->
      <main class="center" inert={L.treeOpen && overlayTree}>
        <h1 class="sr-only">{ws.project.name} — KernTeX</h1>
        <div class="editor-pdf">
          <div class="editor" style:flex-basis={L.pdfOpen ? `${(1 - L.pdf) * 100}%` : "100%"}>
            <EditorPane />
            {#if platform.mobile && editorFocused}<KeyBar />{/if}
          </div>
          {#if L.pdfOpen}
            <Splitter
              dir="x"
              onDrag={(dx) => {
                const w = main?.querySelector(".editor-pdf")?.clientWidth ?? 1000;
                L.pdf = Math.max(0.2, Math.min(0.8, L.pdf - dx / w));
              }}
              label="Resize PDF preview"
            />
            <div class="pdf" style:flex-basis="{L.pdf * 100}%">
              <PdfView />
            </div>
          {/if}
        </div>
        {#if L.problemsOpen}
          <Splitter dir="y" onDrag={(dy) => (L.problems = Math.max(90, Math.min(600, L.problems - dy)))} label="Resize problems panel" />
        {/if}
        <ProblemsPanel />
      </main>
    </div>
  {:else if platform.mobile}
    <MobileStart />
  {:else}
    <StartScreen />
  {/if}

  {#if dragging}
    <div class="dropzone">
      <div>Drop a project folder or an Overleaf ZIP</div>
    </div>
  {/if}

  {#if ws.busy}
    <div class="busy" role="status"><span class="spinner"></span>{ws.busy}</div>
  {/if}

  {#if ui.palette}<CommandPalette />{/if}
  {#if ui.settings}<SettingsDialog />{/if}
  {#if ui.newProject}<NewProjectDialog />{/if}
  {#if ui.about}<AboutDialog />{/if}
  {#if ui.formula}<FormulaDialog />{/if}
  {#if mcp.dialog && !platform.mobile}<McpDialog />{/if}
  {#if ui.clone}<CloneDialog />{/if}
  {#if ui.gitAccounts}<GitAccountsDialog />{/if}
  {#if git.resolving}{#key git.resolving}<MergeDialog path={git.resolving} onClose={() => (git.resolving = null)} />{/key}{/if}
  {#if git.prompt}{#key git.prompt.id}<GitSignInDialog prompt={git.prompt} />{/key}{/if}
  <Toasts />
</div>

<style>
  .app {
    display: flex;
    flex-direction: column;
    height: 100%;
  }
  .workspace {
    flex: 1;
    display: flex;
    min-height: 0;
  }
  .tree {
    flex: none;
    background: var(--surface);
    border-right: 1px solid var(--border);
    min-width: 0;
    /* SideTabs shows its labels only when the sidebar is wide enough — the same
       for every tab, so switching tabs never changes the tab strip. */
    container: sidebar / inline-size;
    animation: slide-in var(--dur) var(--ease);
  }
  .workspace.overlay-tree {
    position: relative;
  }
  .tree.floating {
    position: absolute;
    top: 0;
    bottom: 0;
    left: 0;
    z-index: 20;
    box-shadow: var(--shadow-lg);
  }
  .scrim {
    position: absolute;
    inset: 0;
    z-index: 19;
    background: var(--backdrop);
    animation: fade-in var(--dur) var(--ease);
  }
  .center {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .editor-pdf {
    flex: 1;
    display: flex;
    min-height: 0;
  }
  .editor,
  .pdf {
    min-width: 0;
    flex-grow: 1;
    flex-shrink: 1;
    display: flex;
    flex-direction: column;
  }
  .pdf {
    animation: fade-in var(--dur) var(--ease);
  }
  .phone {
    flex: 1;
    min-height: 0;
    position: relative;
  }
  .pane {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    background: var(--surface);
    visibility: hidden;
    pointer-events: none;
  }
  .pane.shown {
    visibility: visible;
    pointer-events: auto;
    animation: fade-in var(--dur-fast) var(--ease);
  }
  .pane > :global(*) {
    min-height: 0;
  }
  .pane.editor > :global(:first-child) {
    flex: 1;
  }
  .tabbar {
    flex: none;
    display: grid;
    grid-template-columns: repeat(5, 1fr);
    background: var(--surface);
    border-top: 1px solid var(--border);
  }
  .tab {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-0_5);
    padding: var(--space-2) 0 var(--space-2);
    border: none;
    background: transparent;
    color: var(--text-muted);
    font: inherit;
    font-size: var(--text-xs);
    cursor: pointer;
    touch-action: manipulation;
  }
  .tab.on {
    color: var(--accent);
    font-weight: var(--weight-semibold);
  }
  .tab:active {
    background: var(--pressed);
  }
  .ti {
    position: relative;
    display: grid;
    place-items: center;
    width: 52px;
    height: 28px;
    border-radius: var(--radius-lg);
  }
  .tab.on .ti {
    background: var(--accent-soft);
  }
  .badge {
    position: absolute;
    top: -3px;
    right: 6px;
    min-width: 17px;
    height: 17px;
    padding: 0 var(--space-1);
    border-radius: 9px;
    background: var(--danger);
    color: #fff;
    font-size: 10.5px;
    font-weight: var(--weight-semibold);
    display: grid;
    place-items: center;
  }
  .dot {
    position: absolute;
    top: 1px;
    right: 12px;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--success);
  }
  .dropzone {
    position: fixed;
    inset: 0;
    display: grid;
    place-items: center;
    background: var(--backdrop);
    z-index: 50;
    pointer-events: none;
  }
  .dropzone div {
    padding: 28px 40px;
    border: 2px dashed var(--accent);
    border-radius: var(--radius-lg);
    background: var(--surface);
    font-size: var(--text-lg);
    font-weight: var(--weight-semibold);
    color: var(--accent);
  }
  .busy {
    position: fixed;
    left: 50%;
    top: 60px;
    transform: translateX(-50%);
    display: flex;
    gap: var(--space-2);
    align-items: center;
    padding: var(--space-2) var(--space-4);
    background: var(--surface-raised);
    border: 1px solid var(--border);
    border-radius: var(--radius-full);
    box-shadow: var(--shadow-lg);
    z-index: 40;
    animation: fade-in var(--dur) var(--ease);
  }
  :global(.spinner) {
    width: 14px;
    height: 14px;
    border: 2px solid var(--accent-soft);
    border-top-color: var(--accent);
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
    flex: none;
  }
  @keyframes -global-spin {
    to {
      transform: rotate(360deg);
    }
  }
  @keyframes -global-fade-in {
    from {
      opacity: 0;
    }
  }
  @keyframes -global-slide-in {
    from {
      opacity: 0;
      transform: translateX(-8px);
    }
  }
  @keyframes -global-pop-in {
    from {
      opacity: 0;
      transform: translateY(6px) scale(0.98);
    }
  }
</style>
