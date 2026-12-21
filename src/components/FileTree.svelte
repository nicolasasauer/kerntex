<script lang="ts">
  import FilePlus from "@lucide/svelte/icons/file-plus";
  import FolderPlus from "@lucide/svelte/icons/folder-plus";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import Eye from "@lucide/svelte/icons/eye";
  import EyeOff from "@lucide/svelte/icons/eye-off";
  import Star from "@lucide/svelte/icons/star";
  import Pencil from "@lucide/svelte/icons/pencil";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import FolderSearch from "@lucide/svelte/icons/folder-search";
  import FileText from "@lucide/svelte/icons/file-text";
  import Folder from "@lucide/svelte/icons/folder";
  import FileUp from "@lucide/svelte/icons/file-up";
  import Eye2 from "@lucide/svelte/icons/scan-eye";
  import Ellipsis from "@lucide/svelte/icons/ellipsis";
  import FileClock from "@lucide/svelte/icons/file-clock";
  import { SvelteSet } from "svelte/reactivity";
  import TreeNode from "./TreeNode.svelte";
  import SideTabs from "./SideTabs.svelte";
  import InlineInput from "./InlineInput.svelte";
  import ContextMenu, { type MenuEntry } from "./ContextMenu.svelte";
  import { ws, isPreviewable } from "../lib/workspace.svelte";
  import { settings } from "../lib/settings.svelte";
  import { ui, showFileHistory } from "../lib/commands.svelte";
  import { git } from "../lib/git.svelte";
  import { joinPath, revealInFolder } from "../lib/api";
  import { platform, isCompact } from "../lib/platform.svelte";
  import type { FileNode } from "../lib/types";

  const expanded = new SvelteSet<string>();
  let renaming: string | null = $state(null);
  let menu: { x: number; y: number; items: MenuEntry[] } | null = $state(null);
  let spinning = $state(false);

  const nodes = $derived((ws.project?.tree ?? []).filter((n) => settings.showGenerated || !n.generated));

  // Expand the folder that receives a new file.
  $effect(() => {
    if (ui.treeCreate?.dir) expanded.add(ui.treeCreate.dir);
  });

  function toggle(path: string) {
    if (expanded.has(path)) expanded.delete(path);
    else expanded.add(path);
  }

  function openMenu(e: MouseEvent, node: FileNode | null) {
    e.preventDefault();
    e.stopPropagation();
    const dir = node ? (node.isDir ? node.path : node.path.includes("/") ? node.path.slice(0, node.path.lastIndexOf("/")) : "") : "";
    const items: MenuEntry[] = [
      { label: "New file", icon: FilePlus, run: () => (ui.treeCreate = { dir, kind: "file" }) },
      { label: "New folder", icon: FolderPlus, run: () => (ui.treeCreate = { dir, kind: "folder" }) },
      { label: dir ? `Add files to “${dir.split("/").pop()}”…` : "Add files…", icon: FileUp, run: () => ws.addFiles(dir) },
    ];
    if (node) {
      items.push("separator");
      if (!node.isDir && isPreviewable(node.path)) {
        items.push({ label: "Preview", icon: Eye2, run: () => ws.openFile(node.path) });
        if (ws.lastTextTab?.endsWith(".tex")) {
          const target = ws.lastTextTab;
          items.push({ label: `Insert figure into ${target.split("/").pop()}`, icon: FileUp, run: () => ws.insertFigure(node.path, target) });
        }
      }
      if (!node.isDir && /\.tex$/i.test(node.name)) {
        items.push({ label: "Set as main file", icon: Star, disabled: ws.mainFile === node.path, run: () => ws.setMainFile(node.path) });
      }
      if (!node.isDir && git.status?.repo) items.push({ label: "Show file history", icon: FileClock, run: () => showFileHistory(node.path) });
      items.push({ label: "Rename", icon: Pencil, shortcut: "F2", run: () => (renaming = node.path) });
      if (!platform.mobile) items.push({ label: "Show in file manager", icon: FolderSearch, run: () => revealInFolder(joinPath(ws.project!.root, node.path)) });
      items.push("separator");
      items.push({ label: "Move to trash", icon: Trash2, danger: true, run: () => ws.trash(node.path) });
    } else if (!platform.mobile) {
      items.push({ label: "Show in file manager", icon: FolderSearch, run: () => revealInFolder(ws.project!.root) });
    }
    menu = { x: e.clientX, y: e.clientY, items };
  }

  /** Narrow sidebar: the tools that don't fit next to the tabs, as a menu under the "…" button. */
  function moreMenu(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = {
      x: r.left,
      y: r.bottom + 2,
      items: [
        { label: "New folder", icon: FolderPlus, run: () => (ui.treeCreate = { dir: "", kind: "folder" }) },
        { label: "Add files…", icon: FileUp, run: () => ws.addFiles("") },
        { label: "Refresh file tree", icon: RefreshCw, run: refresh },
      ],
    };
  }

  async function refresh() {
    spinning = true;
    await ws.refreshTree();
    setTimeout(() => (spinning = false), 300);
  }

  function treeKey(e: KeyboardEvent) {
    const row = (e.target as HTMLElement).closest<HTMLButtonElement>("button[role=treeitem]");
    if (!row || e.altKey || e.ctrlKey || e.metaKey) return;
    const rows = [...(e.currentTarget as HTMLElement).querySelectorAll<HTMLButtonElement>("button[role=treeitem]")];
    const i = rows.indexOf(row);
    const path = row.dataset.path!;
    const isDir = row.hasAttribute("aria-expanded");
    const open = row.getAttribute("aria-expanded") === "true";
    let to: HTMLButtonElement | undefined;
    if (e.key === "ArrowDown") to = rows[i + 1];
    else if (e.key === "ArrowUp") to = rows[i - 1];
    else if (e.key === "Home") to = rows[0];
    else if (e.key === "End") to = rows[rows.length - 1];
    else if (e.key === "ArrowRight" && isDir) {
      if (!open) toggle(path);
      else to = rows[i + 1];
    } else if (e.key === "ArrowLeft") {
      if (isDir && open) toggle(path);
      else if (path.includes("/")) to = rows.find((r) => r.dataset.path === path.slice(0, path.lastIndexOf("/")));
    } else return;
    e.preventDefault();
    to?.focus();
  }

  function key(e: KeyboardEvent) {
    if (e.key === "F2" && ws.active) {
      renaming = ws.active;
      e.preventDefault();
    }
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="filetree" class:drop-root={ui.dropDir === ""} oncontextmenu={(e) => openMenu(e, null)} onkeydown={key}>
  <div class="head">
    {#if isCompact()}<span class="ptitle">Files</span>{:else}<SideTabs />{/if}
    <div class="tools">
      <button class="icon-btn" title="New file" aria-label="New file" onclick={() => (ui.treeCreate = { dir: "", kind: "file" })}><FilePlus size={16} /></button>
      <button class="icon-btn wide-only" title="New folder" aria-label="New folder" onclick={() => (ui.treeCreate = { dir: "", kind: "folder" })}><FolderPlus size={16} /></button>
      <button class="icon-btn wide-only" title="Add files (images, .bib, …) — or drag them here" aria-label="Add files" onclick={() => ws.addFiles("")}><FileUp size={16} /></button>
      <button
        class="icon-btn"
        aria-pressed={settings.showGenerated}
        title={settings.showGenerated ? "Hide generated files (.aux, .log …)" : "Show generated files (.aux, .log …)"}
        aria-label="Toggle generated files"
        onclick={() => (settings.showGenerated = !settings.showGenerated)}
      >
        {#if settings.showGenerated}<Eye size={16} />{:else}<EyeOff size={16} />{/if}
      </button>
      <button class="icon-btn wide-only" class:spin={spinning} title="Refresh file tree" aria-label="Refresh file tree" onclick={refresh}><RefreshCw size={16} /></button>
      <button class="icon-btn narrow-only" title="More: new folder, add files, refresh" aria-label="More file actions" aria-haspopup="menu" onclick={moreMenu}><Ellipsis size={16} /></button>
    </div>
  </div>
  <div class="list" data-dir="">
    {#if ui.treeCreate && ui.treeCreate.dir === ""}
      {@const kind = ui.treeCreate.kind}
      <div class="row-new">
        {#if kind === "folder"}<Folder size={14} />{:else}<FileText size={14} />{/if}
        <InlineInput
          value={kind === "file" ? ".tex" : ""}
          placeholder={kind === "file" ? "name.tex" : "folder name"}
          cursorStart
          onSubmit={(v) => { ui.treeCreate = null; if (kind === "file") ws.newFile("", v); else ws.newFolder("", v); }}
          onCancel={() => (ui.treeCreate = null)}
        />
      </div>
    {/if}
    <!-- Arrow keys move between rows and open / close folders (WAI-ARIA tree pattern); Tab still visits each row. -->
    <div role="tree" aria-label="Project files" tabindex="-1" onkeydown={treeKey}>
      {#each nodes as node (node.path)}
        <TreeNode {node} depth={0} {expanded} {renaming} onMenu={openMenu} onToggle={toggle} onRenameDone={() => (renaming = null)} />
      {/each}
    </div>
    {#if platform.mobile}
      <button class="drop-hint add" onclick={() => ws.addFiles("")}><FileUp size={14} /> Add images, .bib or other files from your device</button>
    {:else}
      <p class="drop-hint">Drag images or other files here to add them</p>
    {/if}
  </div>
</div>

{#if menu}
  <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />
{/if}

<style>
  .ptitle {
    font-size: var(--text-xs);
    font-weight: var(--weight-semibold);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    padding: 0 var(--space-3);
    color: var(--text-muted);
  }
  .drop-hint.add {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-1_5);
    width: calc(100% - 20px);
    font: inherit;
    color: var(--accent);
    background: transparent;
    cursor: pointer;
  }
  .filetree {
    height: 100%;
    display: flex;
    flex-direction: column;
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    height: var(--panel-head-h);
    padding: 0 var(--space-1_5);
    border-bottom: 1px solid var(--border);
  }
  .tools {
    display: flex;
    flex: none;
    gap: var(--space-0_5);
  }
  .tools .icon-btn {
    width: var(--row-h);
    height: var(--row-h);
  }
  /* Four sidebar tabs and five tools don't fit a narrow sidebar: the rarer
     tools move into the "…" menu (they are in the tree's context menu too). */
  .narrow-only {
    display: none;
  }
  @container sidebar (max-width: 299px) {
    .tools .wide-only {
      display: none;
    }
    .tools .narrow-only {
      display: inline-grid;
    }
  }
  .filetree.drop-root .list {
    background: var(--accent-soft);
    outline: 2px dashed var(--accent);
    outline-offset: -4px;
    border-radius: var(--radius);
  }
  .drop-hint {
    margin: var(--space-3) var(--space-2);
    padding: var(--space-3);
    border: 1px dashed var(--border-strong);
    border-radius: var(--radius);
    color: var(--text-muted);
    font-size: var(--text-sm);
    text-align: center;
  }
  .spin :global(svg) {
    animation: spin 0.6s linear;
  }
  .list {
    flex: 1;
    overflow: auto;
    padding: var(--space-1_5);
  }
  .row-new {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    height: var(--row-h, 26px);
    padding-left: 27px;
    color: var(--text-muted);
  }
</style>
