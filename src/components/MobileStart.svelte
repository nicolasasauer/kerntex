<script lang="ts">
  // Start screen of the Android app: the projects stored in the app, and the
  // ways to get one (new, clone, import ZIP, examples).
  import FilePlus from "@lucide/svelte/icons/file-plus";
  import GitBranch from "@lucide/svelte/icons/git-branch";
  import FileArchive from "@lucide/svelte/icons/file-archive";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import FileText from "@lucide/svelte/icons/file-text";
  import Sigma from "@lucide/svelte/icons/sigma";
  import Folder from "@lucide/svelte/icons/folder";
  import EllipsisVertical from "@lucide/svelte/icons/ellipsis-vertical";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import Share2 from "@lucide/svelte/icons/share-2";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import Settings from "@lucide/svelte/icons/settings";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import ContextMenu, { type MenuEntry } from "./ContextMenu.svelte";
  import { onMount } from "svelte";
  import { api, confirmDialog, toAppError } from "../lib/api";
  import { ws } from "../lib/workspace.svelte";
  import { ui } from "../lib/commands.svelte";
  import { platform } from "../lib/platform.svelte";
  import { toast, toastError } from "../lib/toasts.svelte";
  import { shareFile } from "../lib/device";
  import { APP_VERSION } from "../lib/about";
  import type { ProjectEntry } from "../lib/types";
  import logo from "../../assets/logo/logo.svg";

  let projects: ProjectEntry[] | null = $state(null);
  let loading = $state(false);
  let menu: { x: number; y: number; items: MenuEntry[] } | null = $state(null);

  export async function refresh() {
    loading = true;
    try {
      projects = await api.listProjects();
    } catch (e) {
      toastError(toAppError(e));
      projects = [];
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    refresh();
  });

  // Back from a project, or a clone/import finished: show the current list.
  $effect(() => {
    void ws.project;
    void ui.clone;
    if (!ws.project) refresh();
  });

  function ago(sec: number) {
    const s = Date.now() / 1000 - sec;
    if (s < 60) return "just now";
    if (s < 3600) return `${Math.floor(s / 60)} min ago`;
    if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
    const d = Math.floor(s / 86400);
    return d === 1 ? "yesterday" : d < 30 ? `${d} days ago` : new Date(sec * 1000).toLocaleDateString();
  }

  async function remove(p: ProjectEntry) {
    if (!(await confirmDialog(`Delete the project “${p.name}”?\n\nKernTeX keeps it in its trash for 30 days.${p.git ? " Changes you haven't pushed exist only on this device." : ""}`))) return;
    try {
      await api.deleteProject(p.root);
      toast({ kind: "success", source: "KernTeX", title: `Deleted “${p.name}”` });
      await refresh();
    } catch (e) {
      toastError(toAppError(e));
    }
  }

  async function share(p: ProjectEntry) {
    try {
      const path = await api.exportForShare(p.root, null, "zip");
      if (!shareFile(path, `Share ${p.name}`)) throw { source: "app", title: "Couldn't open the share sheet", detail: null, hint: null };
    } catch (e) {
      toastError(toAppError(e));
    }
  }

  function more(e: MouseEvent, p: ProjectEntry) {
    e.stopPropagation();
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = {
      x: Math.max(8, r.right - 220),
      y: r.bottom + 4,
      items: [
        { label: "Share as ZIP…", icon: Share2, run: () => share(p) },
        "separator",
        { label: "Delete project", icon: Trash2, danger: true, run: () => remove(p) },
      ],
    };
  }
</script>

<main class="mstart">
  <header>
    <div class="brand">
      <img src={logo} alt="" width="38" height="38" />
      <div>
        <h1>KernTeX</h1>
        <p class="muted">LaTeX & Typst, on your device</p>
      </div>
    </div>
    <div class="head-actions">
      {#if platform.managesGitLogins}
        <button class="icon-btn big" aria-label="Git sign-ins" title="Git sign-ins" onclick={() => (ui.gitAccounts = true)}><KeyRound size={20} /></button>
      {/if}
      <button class="icon-btn big" aria-label="Settings" title="Settings" onclick={() => (ui.settings = true)}><Settings size={20} /></button>
    </div>
  </header>

  <div class="actions">
    <button class="action primary" onclick={() => (ui.newProject = true)}>
      <FilePlus size={22} /><span>New project</span>
    </button>
    <button class="action" onclick={() => (ui.clone = true)}>
      <GitBranch size={22} /><span>Clone from Git</span>
    </button>
    <button class="action" onclick={() => ws.importZip()}>
      <FileArchive size={22} /><span>Import ZIP</span>
    </button>
  </div>

  <section>
    <div class="sec-head">
      <h2>Projects</h2>
      <button class="icon-btn" aria-label="Refresh" title="Refresh" onclick={refresh}><span class:spin={loading}><RefreshCw size={16} /></span></button>
    </div>
    {#if projects === null}
      <p class="muted pad">Loading…</p>
    {:else if projects.length === 0}
      <div class="empty">
        <p>No projects yet.</p>
        <p class="muted">Create one, clone it from GitHub, GitLab or Overleaf, or import a ZIP (Overleaf: Menu → Download → Source).</p>
      </div>
    {:else}
      <ul>
        {#each projects as p (p.root)}
          <li>
            <button class="proj" onclick={() => ws.openProject(p.root)}>
              <span class="ico {p.kind}">
                {#if p.kind === "typst"}<Sigma size={20} />{:else if p.kind === "latex"}<FileText size={20} />{:else}<Folder size={20} />{/if}
              </span>
              <span class="txt">
                <span class="name" title={p.name}>{p.name}</span>
                <span class="meta muted">
                  {p.kind === "typst" ? "Typst" : p.kind === "latex" ? "LaTeX" : "Folder"}{#if p.git} · <GitBranch size={12} /> Git{/if} · {ago(p.modified)}
                </span>
              </span>
            </button>
            <button class="icon-btn big" aria-label="More for {p.name}" onclick={(e) => more(e, p)}><EllipsisVertical size={20} /></button>
          </li>
        {/each}
      </ul>
    {/if}
  </section>

  <section>
    <h2>Learn</h2>
    <div class="learn">
      <button class="action" onclick={() => ws.openWelcome()}><Sparkles size={20} /><span>LaTeX tour</span></button>
      <button class="action" onclick={() => ws.openWelcome(false, "typst")}><Sigma size={20} /><span>Typst tour</span></button>
    </div>
  </section>

  <footer class="muted">
    KernTeX {APP_VERSION} · <button class="link" onclick={() => (ui.about = true)}>About</button>
  </footer>
</main>

{#if menu}
  <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />
{/if}

<style>
  .mstart {
    flex: 1;
    overflow: auto;
    padding: var(--space-4) var(--space-4) var(--space-8);
    max-width: 820px;
    width: 100%;
    margin: 0 auto;
    animation: pop-in var(--dur-slow) var(--ease);
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: var(--space-4);
  }
  .brand {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }
  h1 {
    margin: 0;
    font-size: var(--text-xl);
    letter-spacing: -0.02em;
  }
  .brand p {
    margin: 0;
    font-size: var(--text-md);
  }
  .head-actions {
    display: flex;
    gap: var(--space-1);
  }
  .actions {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: var(--space-2);
  }
  .action {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-1_5);
    min-height: 76px;
    padding: var(--space-3) var(--space-1_5);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface);
    color: var(--accent);
    font: inherit;
    font-size: var(--text-md);
    cursor: pointer;
    box-shadow: var(--shadow-sm);
    touch-action: manipulation;
  }
  .action span {
    color: var(--text);
    font-weight: var(--weight-semibold);
    text-align: center;
  }
  .action.primary {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--on-accent);
  }
  .action.primary span {
    color: var(--on-accent);
  }
  .action:active {
    background: var(--pressed);
  }
  section {
    margin-top: var(--space-6);
  }
  .sec-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  h2 {
    font-size: var(--text-sm);
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-muted);
    margin: 0 0 var(--space-2);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface);
    overflow: hidden;
  }
  li {
    display: flex;
    align-items: center;
    border-bottom: 1px solid var(--border);
    padding-right: var(--space-1);
  }
  li:last-child {
    border-bottom: none;
  }
  .proj {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-3);
    border: none;
    background: transparent;
    text-align: left;
    font: inherit;
    color: var(--text);
    cursor: pointer;
  }
  .proj:active {
    background: var(--pressed);
  }
  .ico {
    flex: none;
    width: 40px;
    height: 40px;
    border-radius: var(--radius);
    display: grid;
    place-items: center;
    background: var(--accent-soft);
    color: var(--accent);
  }
  .ico.typst {
    background: var(--info-soft);
    color: var(--info);
  }
  .ico.other {
    background: var(--surface-2);
    color: var(--text-muted);
  }
  .txt {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-0_5);
  }
  .name {
    font-weight: var(--weight-semibold);
    font-size: var(--text-lg);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .meta {
    font-size: var(--text-sm);
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    flex-wrap: wrap;
  }
  .empty {
    padding: var(--space-4);
    border: 1px dashed var(--border-strong);
    border-radius: var(--radius-lg);
  }
  .empty p {
    margin: 0 0 var(--space-1_5);
  }
  .pad {
    padding: var(--space-2) var(--space-0_5);
  }
  .learn {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--space-2);
  }
  .learn .action {
    flex-direction: row;
    min-height: 54px;
  }
  .big {
    width: 44px;
    height: 44px;
  }
  .spin {
    display: inline-flex;
    animation: spin 0.8s linear infinite;
  }
  footer {
    margin-top: var(--space-8);
    font-size: var(--text-sm);
    text-align: center;
  }
  .link {
    border: none;
    background: none;
    padding: 0;
    min-height: 24px; /* WCAG 2.5.8 target size */
    color: var(--accent);
    font: inherit;
    cursor: pointer;
  }
</style>
