<script lang="ts">
  import Files from "@lucide/svelte/icons/files";
  import ListTree from "@lucide/svelte/icons/list-tree";
  import Search from "@lucide/svelte/icons/search";
  import { settings } from "../lib/settings.svelte";
  import { git } from "../lib/git.svelte";
  import { fmt } from "../lib/commands.svelte";

  const L = settings.layout;

  // Push / pull in progress: dots flow along the branch (up = out, down = in).
  const flow = $derived(git.op?.direction ?? null);
  /** Commits on the remote not pulled yet (known from the last background check). */
  const behind = $derived(git.status?.repo && !git.status.merging ? git.status.behind : 0);

  // More changed files than before: the badge hops once and the branch tip lights up.
  // Not on the first status of a project, and not when the number goes down.
  let pop = $state(0);
  let prev: number | null = null;
  $effect(() => {
    const repo = git.status?.repo ?? false;
    const n = git.changeCount;
    if (!repo) {
      prev = null;
      return;
    }
    if (prev !== null && n > prev) pop++;
    prev = n;
  });
</script>

<div class="tabs" role="tablist" aria-label="Sidebar">
  <button role="tab" class="tab" class:active={L.side === "files"} aria-selected={L.side === "files"} title="Files ({fmt('Mod+Shift+B')} toggles the sidebar)" onclick={() => (L.side = "files")}>
    <Files size={14} aria-hidden="true" />
    <span class="label">Files</span>
  </button>
  <button role="tab" class="tab" class:active={L.side === "outline"} aria-selected={L.side === "outline"} title="Outline: chapters and sections ({fmt('Mod+Shift+O')})" onclick={() => (L.side = "outline")}>
    <ListTree size={14} aria-hidden="true" />
    <span class="label">Outline</span>
  </button>
  <button role="tab" class="tab" class:active={L.side === "search"} aria-selected={L.side === "search"} title="Search in project ({fmt('Mod+Shift+F')})" onclick={() => (L.side = "search")}>
    <Search size={14} aria-hidden="true" />
    <span class="label">Search</span>
  </button>
  <button role="tab" class="tab" class:active={L.side === "git"} aria-selected={L.side === "git"} title="Git: commit, push, pull ({fmt('Mod+Shift+G')})" onclick={() => (L.side = "git")}>
    {#key pop}
      <!-- Lucide's git-branch, inline so the tip and the branch line can be animated. -->
      <svg class="branch" class:pop={pop > 0} class:flow={flow} class:pull={flow === "pull"} viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <path d="M15 6a9 9 0 0 0-9 9V3" />
        <circle class="tip" cx="18" cy="6" r="3" />
        <circle cx="6" cy="18" r="3" />
      </svg>
    {/key}
    <span class="label">Git</span>
    {#if git.changeCount > 0}
      {#key pop}<span class="badge" class:pop={pop > 0} aria-label="{git.changeCount} changes">{git.changeCount > 99 ? "99+" : git.changeCount}</span>{/key}
    {/if}
    {#if behind > 0}
      <span class="badge incoming" title="{behind} new commit{behind === 1 ? '' : 's'} on {git.status?.upstream} — pull to get {behind === 1 ? 'it' : 'them'}" aria-label="{behind} new commit{behind === 1 ? '' : 's'} to pull">↓{behind > 99 ? "99+" : behind}</span>
    {/if}
  </button>
</div>

<style>
  .tabs {
    display: flex;
    gap: var(--space-0_5);
    height: 100%;
    align-items: stretch;
  }
  .tab {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1_5);
    min-width: var(--control-h);
    justify-content: center;
    padding: 0 var(--space-1_5);
    border: none;
    border-top: 2px solid transparent; /* balances the indicator, so the label sits in the middle */
    border-bottom: 2px solid transparent;
    background: transparent;
    color: var(--text-muted);
    font-size: var(--text-xs);
    font-weight: var(--weight-semibold);
    text-transform: uppercase;
    letter-spacing: 0.06em;
    cursor: pointer;
    transition: color var(--dur-fast) var(--ease), border-color var(--dur-fast) var(--ease), background var(--dur-fast) var(--ease);
  }
  .tab:hover {
    color: var(--text);
  }
  .tab:active {
    color: var(--text);
    background: var(--pressed);
  }
  .tab.active {
    color: var(--text);
    border-bottom-color: var(--accent);
  }
  .tab :global(svg) {
    flex: none;
  }
  /* A narrow sidebar: icons only, so the tools next to the tabs aren't cut off.
     Decided by the sidebar's width, not by what the current tab puts beside the
     tabs, so the strip looks the same on every tab. Four labelled tabs take about
     310 px, plus the file tree's tools. The names stay for screen readers. */
  @container sidebar (max-width: 469px) {
    .label {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
    }
  }
  /* Push / pull running */
  .tab:has(.branch.flow) {
    color: var(--accent);
  }
  .branch.flow path {
    stroke-dasharray: 2.5 3.5;
    animation: git-flow 0.7s linear infinite;
  }
  .branch.flow.pull path {
    animation-direction: reverse;
  }
  @keyframes git-flow {
    to {
      stroke-dashoffset: -12;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    /* Only the colour shows that Git is busy. */
    .branch.flow path {
      stroke-dasharray: none;
    }
  }
  /* New changes */
  .branch.pop .tip {
    animation: git-tip 1s ease-out;
  }
  @keyframes git-tip {
    from {
      fill: var(--accent);
      stroke: var(--accent);
    }
    to {
      fill: transparent;
    }
  }
  .badge.pop {
    animation: git-pop 0.45s cubic-bezier(0.3, 1.6, 0.5, 1);
  }
  @keyframes git-pop {
    40% {
      transform: scale(1.35);
    }
  }
  .badge {
    min-width: 16px;
    height: 16px;
    padding: 0 var(--space-1);
    border-radius: var(--radius-full);
    background: var(--accent-soft);
    color: var(--accent);
    font-size: 10px;
    line-height: 16px;
    text-align: center;
    letter-spacing: 0;
    font-variant-numeric: tabular-nums;
  }
  .badge.incoming {
    background: var(--accent);
    color: var(--on-accent);
  }
</style>
