<script lang="ts">
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import CaseSensitive from "@lucide/svelte/icons/case-sensitive";
  import WholeWord from "@lucide/svelte/icons/whole-word";
  import Regex from "@lucide/svelte/icons/regex";
  import Replace from "@lucide/svelte/icons/replace";
  import ReplaceAll from "@lucide/svelte/icons/replace-all";
  import Undo2 from "@lucide/svelte/icons/undo-2";
  import FileText from "@lucide/svelte/icons/file-text";
  import SearchIcon from "@lucide/svelte/icons/search";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import ChevronsDownUp from "@lucide/svelte/icons/chevrons-down-up";
  import ChevronsUpDown from "@lucide/svelte/icons/chevrons-up-down";
  import SideTabs from "./SideTabs.svelte";
  import { settings } from "../lib/settings.svelte";
  import { fmt } from "../lib/commands.svelte";
  import {
    search, trackSearch, runSearch, gotoMatch, replaceOne, replaceInFile, replaceAll, undoReplace,
  } from "../lib/search.svelte";
  import type { FileMatches, SearchMatch } from "../lib/types";

  trackSearch(() => settings.layout.side === "search" && settings.layout.treeOpen);

  let input: HTMLInputElement | undefined = $state();
  // Ctrl+Shift+F (also when the panel is already open) puts the cursor into the field.
  $effect(() => {
    void search.focusRequest;
    queueMicrotask(() => {
      input?.focus();
      input?.select();
    });
  });

  const res = $derived(search.results);
  const collapsed = $derived(new Set(search.collapsed));
  const allCollapsed = $derived(!!res && res.files.length > 0 && res.files.every((f) => collapsed.has(f.path)));
  /** Literal replacement shown in the results (regex replacements may use $1 …, so they're shown as typed). */
  const showReplacement = $derived(search.showReplace && search.replacement !== "");

  function toggleFile(path: string) {
    search.collapsed = collapsed.has(path) ? search.collapsed.filter((p) => p !== path) : [...search.collapsed, path];
  }

  function toggleAll() {
    search.collapsed = allCollapsed ? [] : (res?.files.map((f) => f.path) ?? []);
  }

  function name(path: string) {
    return path.split("/").pop() ?? path;
  }
  function dir(path: string) {
    const i = path.lastIndexOf("/");
    return i < 0 ? "" : path.slice(0, i);
  }

  /** The preview split around the match (offsets are UTF-16, like JavaScript strings). */
  function parts(m: SearchMatch) {
    let before = m.preview.slice(0, m.previewFrom);
    // The sidebar is narrow: keep only a little text before the match, so the match itself is visible.
    const chars = Array.from(before);
    if (chars.length > BEFORE_CHARS) before = "…" + chars.slice(-(BEFORE_CHARS - 2)).join("").trimStart();
    return { before, match: m.preview.slice(m.previewFrom, m.previewTo), after: m.preview.slice(m.previewTo) };
  }

  const BEFORE_CHARS = 16;

  function key(e: KeyboardEvent) {
    if (e.key === "Enter") {
      e.preventDefault();
      if (e.currentTarget === input) void runSearch();
      else if ((e.ctrlKey || e.metaKey) && search.results?.matchCount) void replaceAll();
    }
  }

  function summary(): string {
    if (!res) return "";
    if (res.matchCount === 0) return `No results in ${res.filesSearched} file${res.filesSearched === 1 ? "" : "s"}`;
    const m = `${res.matchCount}${res.truncated ? "+" : ""} result${res.matchCount === 1 ? "" : "s"}`;
    return `${m} in ${res.files.length} file${res.files.length === 1 ? "" : "s"}`;
  }
</script>

<div class="search">
  <div class="head">
    <SideTabs />
    <div class="tools">
      <button class="icon-btn" disabled={!res?.files.length} title={allCollapsed ? "Expand all" : "Collapse all"} aria-label={allCollapsed ? "Expand all" : "Collapse all"} onclick={toggleAll}>
        {#if allCollapsed}<ChevronsUpDown size={15} />{:else}<ChevronsDownUp size={15} />{/if}
      </button>
    </div>
  </div>

  <div class="form">
    <div class="line">
      <button class="icon-btn toggle-replace" class:open={search.showReplace} aria-expanded={search.showReplace} title={search.showReplace ? "Hide replace" : "Replace"} aria-label="Toggle replace" onclick={() => (search.showReplace = !search.showReplace)}>
        <ChevronRight size={14} />
      </button>
      <div class="field" class:invalid={!!search.error}>
        <input
          class="input"
          type="text"
          placeholder="Search in project"
          aria-label="Search in project"
          spellcheck="false"
          autocomplete="off"
          bind:this={input}
          bind:value={search.query}
          onkeydown={key}
        />
        <span class="opts">
          <button class="opt" class:on={settings.searchCase} aria-pressed={settings.searchCase} title="Match case" aria-label="Match case" onclick={() => (settings.searchCase = !settings.searchCase)}><CaseSensitive size={15} /></button>
          <button class="opt" class:on={settings.searchWord} aria-pressed={settings.searchWord} title="Whole word" aria-label="Whole word" onclick={() => (settings.searchWord = !settings.searchWord)}><WholeWord size={15} /></button>
          <button class="opt" class:on={settings.searchRegex} aria-pressed={settings.searchRegex} title="Regular expression" aria-label="Regular expression" onclick={() => (settings.searchRegex = !settings.searchRegex)}><Regex size={15} /></button>
        </span>
      </div>
    </div>
    {#if search.showReplace}
      <div class="line">
        <span class="indent"></span>
        <div class="field">
          <input
            class="input"
            type="text"
            placeholder={settings.searchRegex ? "Replace ($1 = first group)" : "Replace"}
            aria-label="Replace with"
            spellcheck="false"
            autocomplete="off"
            bind:value={search.replacement}
            onkeydown={key}
          />
          <span class="opts">
            <button
              class="opt"
              disabled={!res?.matchCount || search.replacing}
              title="Replace all ({fmt('Mod+Enter')})"
              aria-label="Replace all"
              onclick={() => replaceAll()}><ReplaceAll size={15} /></button>
          </span>
        </div>
      </div>
    {/if}
    <div class="status" role="status" aria-live="polite">
      {#if search.running}<span class="spinner small"></span>{/if}
      <span>{summary()}</span>
      {#if search.undo}
        <button class="link" onclick={() => undoReplace()} title="Restore the files the last replace changed"><Undo2 size={12} />Undo replace</button>
      {/if}
    </div>
  </div>

  <div class="results">
    {#if search.error}
      <div class="error" role="alert">
        <TriangleAlert size={15} />
        <div>
          <p class="title">{search.error.title}</p>
          {#if search.error.detail}<pre>{search.error.detail}</pre>{/if}
          {#if search.error.hint}<p class="muted">{search.error.hint}</p>{/if}
        </div>
      </div>
    {:else if res}
      {#each res.files as f (f.path)}
        {@render file(f)}
      {/each}
      {#if res.truncated}
        <p class="note">Only the first {res.matchCount} results are shown. Make the search more specific to see the rest.</p>
      {/if}
      {#if res.skippedLarge.length}
        <p class="note" title={res.skippedLarge.join("\n")}>{res.skippedLarge.length} large file{res.skippedLarge.length === 1 ? " was" : "s were"} not searched (over 4 MB).</p>
      {/if}
    {:else if !search.query}
      <div class="empty">
        <SearchIcon size={22} />
        <p class="muted">Search all text files of the project, including unsaved changes. Files ignored by <code>.gitignore</code> and build output are skipped.</p>
        <p class="muted small">{fmt("Mod+Shift+F")} opens this from anywhere.</p>
      </div>
    {/if}
  </div>
</div>

{#snippet file(f: FileMatches)}
  {@const open = !collapsed.has(f.path)}
  <div class="file">
    <div class="file-row">
      <button class="file-head" aria-expanded={open} title={f.path} onclick={() => toggleFile(f.path)}>
        <span class="chev" class:open><ChevronRight size={13} /></span>
        <FileText size={14} />
        <span class="fname">{name(f.path)}</span>
        {#if dir(f.path)}<span class="fdir">{dir(f.path)}</span>{/if}
        {#if f.buffer}<span class="dot" title="Unsaved changes were searched"></span>{/if}
        <span class="count">{f.matches.length}</span>
      </button>
      {#if search.showReplace}
        <button class="icon-btn row-action" disabled={search.replacing} title="Replace all in {name(f.path)}" aria-label="Replace all in {name(f.path)}" onclick={() => replaceInFile(f)}><ReplaceAll size={14} /></button>
      {/if}
    </div>
    {#if open}
      {#each f.matches as m, i (`${m.line}:${m.column}`)}
        {@const p = parts(m)}
        <div class="match-row">
          <button class="match" title="{f.path}:{m.line}" onclick={() => gotoMatch(f, i)}>
            <span class="ln">{m.line}</span>
            <span class="text">{p.before}{#if showReplacement}<del>{p.match}</del><ins>{search.replacement}</ins>{:else}<mark>{p.match}</mark>{/if}{p.after}</span>
          </button>
          {#if search.showReplace}
            <button class="icon-btn row-action" disabled={search.replacing} title="Replace" aria-label="Replace this match" onclick={() => replaceOne(f, i)}><Replace size={14} /></button>
          {/if}
        </div>
      {/each}
    {/if}
  </div>
{/snippet}

<style>
  .search {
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
  .form {
    display: flex;
    flex-direction: column;
    gap: var(--space-1_5);
    padding: var(--space-2) var(--space-2) var(--space-1_5) var(--space-1);
    border-bottom: 1px solid var(--border);
  }
  .line {
    display: flex;
    align-items: center;
    gap: var(--space-0_5);
  }
  .toggle-replace,
  .indent {
    flex: none;
    width: 24px; /* WCAG 2.5.8 target size */
    height: 30px;
  }
  .toggle-replace :global(svg) {
    transition: transform var(--dur) var(--ease);
  }
  .toggle-replace.open :global(svg) {
    transform: rotate(90deg);
  }
  .field {
    position: relative;
    flex: 1;
    min-width: 0;
  }
  .field .input {
    width: 100%;
    padding-right: 82px;
  }
  .field.invalid .input {
    border-color: var(--danger);
  }
  .field.invalid .input:focus {
    box-shadow: 0 0 0 3px var(--danger-soft);
  }
  .opts {
    position: absolute;
    top: 3px;
    right: 3px;
    display: flex;
    gap: 1px;
  }
  .opt {
    width: 24px;
    height: 24px;
    display: grid;
    place-items: center;
    padding: 0;
    border: 1px solid transparent;
    border-radius: var(--radius-xs);
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
  }
  .opt:hover:not(:disabled) {
    background: var(--hover);
    color: var(--text);
  }
  .opt:active:not(:disabled) {
    background: var(--pressed);
  }
  .opt.on {
    background: var(--accent-soft);
    border-color: var(--accent);
    color: var(--accent);
  }
  .opt:disabled {
    opacity: 0.4;
    cursor: default;
  }
  .status {
    display: flex;
    align-items: center;
    gap: var(--space-1_5);
    min-height: 18px;
    padding-left: 22px;
    font-size: var(--text-sm);
    color: var(--text-muted);
  }
  .spinner.small {
    width: 11px;
    height: 11px;
  }
  .link {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    margin-left: auto;
    padding: 0;
    border: none;
    background: none;
    color: var(--accent);
    font: inherit;
    cursor: pointer;
  }
  .link:hover {
    text-decoration: underline;
  }
  .results {
    flex: 1;
    overflow: auto;
    padding: var(--space-1) var(--space-1_5) var(--space-2);
  }
  .file-row,
  .match-row {
    display: flex;
    align-items: center;
    border-radius: var(--radius-sm);
  }
  .file-row:hover,
  .match-row:hover {
    background: var(--hover);
  }
  .file-head,
  .match {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: var(--space-1_5);
    height: var(--row-h);
    padding: 0 var(--space-1);
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text);
    font: inherit;
    font-size: var(--text-md);
    text-align: left;
    cursor: pointer;
    white-space: nowrap;
  }
  .file-head:active,
  .match:active {
    background: var(--pressed);
  }
  .file-head :global(svg) {
    flex: none;
    color: var(--text-muted);
  }
  .chev {
    display: grid;
    flex: none;
  }
  .chev :global(svg) {
    color: var(--text-faint);
    transition: transform var(--dur) var(--ease);
  }
  .chev.open :global(svg) {
    transform: rotate(90deg);
  }
  .fname {
    flex: none;
    max-width: 60%;
    overflow: hidden;
    text-overflow: ellipsis;
    font-weight: var(--weight-semibold);
  }
  .fdir {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--text-faint);
    font-size: var(--text-sm);
  }
  .dot {
    flex: none;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--warning);
  }
  .count {
    flex: none;
    margin-left: auto;
    min-width: 18px;
    height: 16px;
    padding: 0 5px;
    border-radius: var(--radius-full);
    background: var(--surface-2);
    color: var(--text-muted);
    font-size: var(--text-xs);
    line-height: 16px;
    text-align: center;
  }
  .match {
    padding-left: 22px;
    font-family: var(--font-mono);
    font-size: var(--text-sm);
  }
  .ln {
    flex: none;
    min-width: 2.5em;
    color: var(--text-faint);
    text-align: right;
  }
  .text {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  mark {
    background: var(--search-match);
    color: inherit;
    border-radius: var(--radius-xs);
  }
  del {
    background: var(--danger-soft);
    color: var(--text-muted);
  }
  ins {
    background: var(--success-soft);
    color: inherit;
    text-decoration: none;
  }
  .row-action {
    flex: none;
    width: 24px;
    height: 22px;
    opacity: 0;
  }
  .file-row:hover .row-action,
  .match-row:hover .row-action,
  .row-action:focus-visible {
    opacity: 1;
  }
  .note {
    margin: var(--space-2) var(--space-1_5);
    font-size: var(--text-sm);
    color: var(--text-muted);
  }
  .error {
    display: flex;
    gap: var(--space-2);
    margin: var(--space-1_5) var(--space-1);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-sm);
    background: var(--danger-soft);
    color: var(--text);
    font-size: var(--text-md);
  }
  .error :global(svg) {
    flex: none;
    margin-top: 1px;
    color: var(--danger);
  }
  .error p {
    margin: 0 0 var(--space-1);
  }
  .error .title {
    font-weight: var(--weight-semibold);
  }
  .error pre {
    margin: 0 0 var(--space-1);
    font-family: var(--font-mono);
    font-size: var(--text-xs);
    white-space: pre-wrap;
    word-break: break-word;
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
  .empty p {
    margin: 0;
  }
  .small {
    font-size: var(--text-sm);
  }
  code {
    font-family: var(--font-mono);
    font-size: var(--text-sm);
  }
  @media (prefers-reduced-motion: reduce) {
    .chev :global(svg),
    .toggle-replace :global(svg) {
      transition: none;
    }
  }
</style>
