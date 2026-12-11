<script lang="ts">
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import ChevronsDownUp from "@lucide/svelte/icons/chevrons-down-up";
  import ChevronsUpDown from "@lucide/svelte/icons/chevrons-up-down";
  import ImageIcon from "@lucide/svelte/icons/image";
  import TableIcon from "@lucide/svelte/icons/table-2";
  import ListTree from "@lucide/svelte/icons/list-tree";
  import { SvelteSet } from "svelte/reactivity";
  import { tick } from "svelte";
  import SideTabs from "./SideTabs.svelte";
  import { ws } from "../lib/workspace.svelte";
  import { settings } from "../lib/settings.svelte";
  import { outline, trackOutline } from "../lib/outline.svelte";
  import { FLOAT_LEVEL, nestOutline, type OutlineEntry, type OutlineNode } from "../lib/latex/outline";

  trackOutline(() => settings.layout.side === "outline" && settings.layout.treeOpen);

  const entries = $derived(settings.outlineFloats ? outline.data.entries : outline.data.entries.filter((e) => e.level !== FLOAT_LEVEL));
  /** Index in `outline.data.entries` → index in `entries`. */
  const shownIndex = $derived.by(() => {
    const m = new Map<number, number>();
    let j = 0;
    outline.data.entries.forEach((e, i) => {
      if (settings.outlineFloats || e.level !== FLOAT_LEVEL) m.set(i, j++);
    });
    return m;
  });
  const tree = $derived(nestOutline(entries));
  const typst = $derived(!!outline.root?.endsWith(".typ"));

  /** Collapsed headings, by a key that survives typing elsewhere in the document. */
  const collapsed = new SvelteSet<string>();
  const key = (e: OutlineEntry) => `${e.file}\n${e.kind}\n${e.title}`;

  /** The row to highlight: the cursor's heading, or its nearest visible ancestor when collapsed. */
  const currentShown = $derived.by(() => {
    const cur = shownIndex.get(outline.current);
    if (cur == null) return -1;
    const path: OutlineNode[] = [];
    const find = (nodes: OutlineNode[]): boolean => {
      for (const n of nodes) {
        path.push(n);
        if (n.index === cur || find(n.children)) return true;
        path.pop();
      }
      return false;
    };
    if (!find(tree)) return -1;
    const hidden = path.findIndex((n) => collapsed.has(key(n.entry)));
    return hidden >= 0 ? path[hidden].index : cur;
  });

  const hasChildren = $derived(tree.some((n) => n.children.length > 0));
  const allCollapsed = $derived(hasChildren && tree.every((n) => n.children.length === 0 || collapsed.has(key(n.entry))));

  function toggleAll() {
    if (allCollapsed) collapsed.clear();
    else for (const n of tree) if (n.children.length) collapsed.add(key(n.entry));
  }

  function toggle(e: OutlineEntry) {
    const k = key(e);
    if (collapsed.has(k)) collapsed.delete(k);
    else collapsed.add(k);
  }

  let list: HTMLDivElement | undefined = $state();
  // Keep the current heading in view, scrolling as little as possible.
  $effect(() => {
    const i = currentShown;
    if (i < 0 || !list) return;
    tick().then(() => list?.querySelector<HTMLElement>(`[data-i="${i}"]`)?.scrollIntoView({ block: "nearest" }));
  });

  function jump(e: OutlineEntry) {
    void ws.openFile(e.file, e.line);
  }

  function rowKey(ev: KeyboardEvent, n: OutlineNode) {
    if (n.children.length === 0) return;
    const open = !collapsed.has(key(n.entry));
    if ((ev.key === "ArrowLeft" && open) || (ev.key === "ArrowRight" && !open)) {
      ev.preventDefault();
      toggle(n.entry);
    }
  }

  const KIND_LABEL: Record<string, string> = {
    part: "Part", chapter: "Chapter", section: "Section", subsection: "Subsection", subsubsection: "Subsubsection",
    paragraph: "Paragraph", subparagraph: "Subparagraph", heading: "Heading", figure: "Figure", table: "Table",
  };

  function tooltip(e: OutlineEntry): string {
    const what = e.kind === "heading" ? `Heading level ${e.level}` : KIND_LABEL[e.kind];
    return [`${what}${e.starred ? " (unnumbered)" : ""}`, e.label ? `Label: ${e.label}` : null, `${e.file}:${e.line}`].filter(Boolean).join("\n");
  }
</script>

{#snippet nodes(list: OutlineNode[], depth: number)}
  {#each list as n (n.index)}
    {@const e = n.entry}
    {@const open = !collapsed.has(key(e))}
    <div role="treeitem" aria-selected={n.index === currentShown} aria-expanded={n.children.length ? open : undefined}>
      <div class="row" class:current={n.index === currentShown} style:padding-left="{4 + depth * 12}px">
        {#if n.children.length}
          <button class="chev" class:open tabindex="-1" aria-label={open ? "Collapse" : "Expand"} onclick={() => toggle(e)}><ChevronRight size={13} /></button>
        {:else}
          <span class="chev"></span>
        {/if}
        <button class="entry" class:float={e.level === FLOAT_LEVEL} class:starred={e.starred} class:top={depth === 0 && e.level <= 1 && !typst} data-i={n.index} title={tooltip(e)} onclick={() => jump(e)} onkeydown={(ev) => rowKey(ev, n)}>
          {#if e.kind === "figure"}<ImageIcon size={13} />{:else if e.kind === "table"}<TableIcon size={13} />{/if}
          <span class="title">{e.title || (e.level === FLOAT_LEVEL ? "(no caption)" : "(untitled)")}</span>
        </button>
      </div>
      {#if n.children.length && open}
        <div role="group">{@render nodes(n.children, depth + 1)}</div>
      {/if}
    </div>
  {/each}
{/snippet}

<div class="outline">
  <div class="head">
    <SideTabs />
    <div class="tools">
      <button
        class="icon-btn"
        class:on={settings.outlineFloats}
        aria-pressed={settings.outlineFloats}
        title={settings.outlineFloats ? "Hide figures and tables" : "Show figures and tables (with their captions)"}
        aria-label="Show figures and tables"
        onclick={() => (settings.outlineFloats = !settings.outlineFloats)}><ImageIcon size={15} /></button>
      <button class="icon-btn" disabled={!hasChildren} title={allCollapsed ? "Expand all" : "Collapse all"} aria-label={allCollapsed ? "Expand all" : "Collapse all"} onclick={toggleAll}>
        {#if allCollapsed}<ChevronsUpDown size={15} />{:else}<ChevronsDownUp size={15} />{/if}
      </button>
    </div>
  </div>
  <div class="list" role="tree" aria-label="Document outline" bind:this={list}>
    {#if entries.length}
      {@render nodes(tree, 0)}
    {:else if outline.loading}
      <div class="empty muted"><span class="spinner"></span>Reading included files…</div>
    {:else}
      <div class="empty">
        <ListTree size={22} />
        {#if outline.root}
          <p class="title">No headings yet</p>
          <p class="muted">
            {#if typst}Start a line with <code>=</code>, <code>==</code> … to add headings; they appear here.
            {:else}Add <code>\section&#123;…&#125;</code>, <code>\chapter&#123;…&#125;</code> or <code>\subsection&#123;…&#125;</code>; headings from <code>\input</code> files appear here too.{/if}
          </p>
        {:else}
          <p class="title">No document open</p>
          <p class="muted">Open a .tex or .typ file to see its outline.</p>
        {/if}
      </div>
    {/if}
  </div>
</div>

<style>
  .outline {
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
  .list {
    flex: 1;
    overflow: auto;
    padding: var(--space-1_5);
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--space-0_5);
    border-radius: var(--radius-sm);
  }
  .row:hover {
    background: var(--hover);
  }
  .row.current {
    background: var(--accent-soft);
  }
  .row.current .entry {
    color: var(--accent);
  }
  .chev {
    flex: none;
    /* A 24 px target (WCAG 2.5.8) that takes the room of 16 px, so the rows don't grow. */
    width: 24px;
    height: 24px;
    margin: -4px;
    display: grid;
    place-items: center;
    padding: 0;
    border: none;
    border-radius: var(--radius-xs);
    background: transparent;
    color: var(--text-faint);
    cursor: pointer;
  }
  .chev :global(svg) {
    transition: transform var(--dur) var(--ease);
  }
  .chev.open :global(svg) {
    transform: rotate(90deg);
  }
  button.chev:hover {
    color: var(--text);
    background: var(--hover);
  }
  .entry {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: var(--space-1_5);
    height: var(--row-h);
    padding: 0 var(--space-1_5) 0 var(--space-0_5);
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text);
    font: inherit;
    font-size: var(--text-md);
    text-align: left;
    cursor: pointer;
  }
  .entry:active {
    background: var(--pressed);
  }
  .entry.top {
    font-weight: var(--weight-semibold);
  }
  .entry.starred .title {
    font-style: italic;
  }
  .entry.float {
    color: var(--text-muted);
  }
  .entry :global(svg) {
    flex: none;
    color: var(--text-muted);
  }
  .title {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-1_5);
    padding: var(--space-6) var(--space-3);
    text-align: center;
    color: var(--text-muted);
    font-size: var(--text-md);
  }
  .empty .title {
    margin: 0;
    color: var(--text);
    font-weight: var(--weight-semibold);
  }
  .empty p {
    margin: 0;
  }
  .empty.muted {
    flex-direction: row;
    justify-content: center;
  }
  code {
    font-family: var(--font-mono);
    font-size: var(--text-sm);
  }
  @media (prefers-reduced-motion: reduce) {
    .chev :global(svg) {
      transition: none;
    }
  }
</style>
