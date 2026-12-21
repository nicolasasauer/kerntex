<script lang="ts">
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import FileClock from "@lucide/svelte/icons/file-clock";
  import X from "@lucide/svelte/icons/x";
  import { git, timeAgo } from "../lib/git.svelte";
  import { history } from "../lib/history.svelte";
  import { ws } from "../lib/workspace.svelte";
  import type { ChangeKind, CommitFile, LogEntry } from "../lib/types";

  // Reload whenever HEAD, the branch or the upstream moved (commit, pull, push).
  $effect(() => {
    void [git.status, ws.project?.root, history.file];
    history.sync();
  });

  const BADGE: Record<ChangeKind, { letter: string; label: string; cls: string }> = {
    modified: { letter: "M", label: "Modified", cls: "mod" },
    added: { letter: "A", label: "Added", cls: "add" },
    untracked: { letter: "A", label: "Added", cls: "add" },
    deleted: { letter: "D", label: "Deleted", cls: "del" },
    renamed: { letter: "R", label: "Renamed", cls: "ren" },
    conflicted: { letter: "!", label: "Conflict", cls: "del" },
  };

  function split(path: string) {
    const i = path.lastIndexOf("/");
    return i < 0 ? { name: path, dir: "" } : { name: path.slice(i + 1), dir: path.slice(0, i) };
  }

  /** The file in the editor, if it's one the history can be filtered by. */
  const activeFile = $derived(ws.active && ws.tabs.some((t) => t.path === ws.active) ? ws.active : null);

  function refLabel(r: string) {
    return r.startsWith("tag: ") ? r.slice(5) : r;
  }

  function fileTitle(c: LogEntry, f: CommitFile) {
    const b = BADGE[f.kind];
    const counts = f.additions == null ? "binary" : `+${f.additions} −${f.deletions}`;
    return `${b.label}: ${f.oldPath ? `${f.oldPath} → ` : ""}${f.path} (${counts}) — click to see what ${c.short} changed`;
  }
</script>

<div class="section">
  <span>History</span>
  {#if history.file}
    <span class="filter" title="Only commits that changed {history.file}">
      <FileClock size={11} /><span class="fname">{split(history.file).name}</span>
      <button class="clear" title="Show the history of the whole project" aria-label="Show the history of the whole project" onclick={() => history.showFile(null)}><X size={11} /></button>
    </span>
  {:else if activeFile}
    <button class="tool" title="Only the commits that changed {activeFile}" onclick={() => history.showFile(activeFile)}><FileClock size={12} />{split(activeFile).name}</button>
  {/if}
</div>

{#if history.error}
  <p class="none muted" title={history.error.detail ?? ""}>{history.error.title}</p>
{:else if history.commits.length === 0}
  <p class="none muted">{history.loading ? "Loading…" : history.file ? "No commits changed this file yet." : "No commits yet."}</p>
{:else}
  <ul class="commits">
    {#each history.commits as c (c.hash)}
      {@const open = history.open === c.hash}
      {@const files = history.files[c.hash]}
      <li class:open>
        <button class="commit" aria-expanded={open} title="{c.subject}{c.body ? `\n\n${c.body}` : ''}\n\n{c.author} <{c.email}>\n{new Date(c.time * 1000).toLocaleString()} · {c.short}" onclick={() => history.toggle(c)}>
          <span class="chev"><ChevronRight size={12} /></span>
          <span class="dot" class:unpushed={c.unpushed} class:merge={c.merge}></span>
          <span class="text">
            <span class="line1">
              <span class="subj">{c.subject}</span>
              <span class="when">{timeAgo(c.time)}</span>
            </span>
            <span class="line2">
              <span class="author">{c.author}</span>
              <span class="hash">{c.short}</span>
              {#each c.refs as r (r)}<span class="ref" class:tag={r.startsWith("tag: ")} class:remote={r.includes("/")}>{refLabel(r)}</span>{/each}
              {#if c.unpushed}<span class="ref out" title="Not pushed yet">↑</span>{/if}
            </span>
          </span>
        </button>
        {#if open}
          <div class="details">
            {#if c.body}<p class="body">{c.body}</p>{/if}
            {#if !files}
              <p class="none muted">Loading…</p>
            {:else if !Array.isArray(files)}
              <p class="none muted">{files.title}</p>
            {:else if files.length === 0}
              <p class="none muted">No files changed in this project folder.</p>
            {:else}
              <ul class="files">
                {#each files as f (f.path)}
                  {@const b = BADGE[f.kind]}
                  {@const n = split(f.path)}
                  <li>
                    <button class="file" class:hit={history.file === f.path} title={fileTitle(c, f)} onclick={() => (history.diffFor = { commit: c, file: f })}>
                      <span class="fname" class:deleted={f.kind === "deleted"}>{n.name}</span>
                      {#if n.dir}<span class="dir">{n.dir}</span>{/if}
                      <span class="counts">
                        {#if f.additions == null}<span class="muted">bin</span>
                        {:else}{#if f.additions}<span class="plus">+{f.additions}</span>{/if}{#if f.deletions}<span class="minus">−{f.deletions}</span>{/if}{/if}
                      </span>
                      <span class="kind {b.cls}" aria-label={b.label}>{b.letter}</span>
                    </button>
                  </li>
                {/each}
              </ul>
            {/if}
          </div>
        {/if}
      </li>
    {/each}
  </ul>
  {#if history.more}
    <button class="btn ghost small more" disabled={history.loading} onclick={() => history.load(true)}>{history.loading ? "Loading…" : "Show older commits"}</button>
  {/if}
{/if}

<style>
  .section {
    display: flex;
    align-items: center;
    gap: var(--space-1_5);
    margin-top: var(--space-1);
    padding: 0 var(--space-1);
    min-height: 24px;
    font-size: var(--text-xs);
    font-weight: var(--weight-semibold);
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-muted);
  }
  .tool,
  .filter {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 3px;
    min-width: 0;
    min-height: 24px; /* WCAG 2.5.8 target size */
    padding: 0 var(--space-1_5);
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    font: inherit;
    text-transform: none;
    letter-spacing: 0;
    font-weight: var(--weight-normal);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .tool {
    cursor: pointer;
  }
  .tool:hover {
    background: var(--hover);
    color: var(--text);
  }
  .tool :global(svg),
  .filter :global(svg) {
    flex: none;
  }
  .filter {
    padding-right: 0;
    background: var(--accent-soft);
    color: var(--accent);
    border-radius: var(--radius-full);
  }
  .filter .fname {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .clear {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    border: none;
    background: transparent;
    color: inherit;
    border-radius: var(--radius-full);
    cursor: pointer;
  }
  .clear:hover {
    background: var(--hover);
  }
  .none {
    margin: 0;
    padding: var(--space-0_5) var(--space-1_5);
    font-size: var(--text-sm);
  }
  .commits,
  .files {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .commit {
    display: flex;
    align-items: flex-start;
    gap: var(--space-1);
    width: 100%;
    padding: 3px var(--space-1_5) 3px var(--space-0_5);
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text);
    text-align: left;
    cursor: pointer;
  }
  .commit:hover {
    background: var(--hover);
  }
  .commit:active {
    background: var(--pressed);
  }
  .chev {
    flex: none;
    display: inline-flex;
    margin-top: 2px;
    color: var(--text-faint);
    transition: transform var(--dur) var(--ease);
  }
  .open .chev {
    transform: rotate(90deg);
  }
  /* One dot per commit: filled = merge, orange ring = not pushed yet. */
  .dot {
    flex: none;
    position: relative;
    width: 8px;
    height: 8px;
    margin-top: 5px;
    border-radius: 50%;
    border: 2px solid var(--accent);
    background: var(--surface);
  }
  .dot.merge {
    background: var(--accent);
  }
  .dot.unpushed {
    border-color: var(--warning);
  }
  .text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .line1,
  .line2 {
    display: flex;
    align-items: baseline;
    gap: var(--space-1_5);
    min-width: 0;
  }
  .subj {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .when {
    flex: none;
    font-size: var(--text-xs);
    color: var(--text-faint);
  }
  .line2 {
    font-size: var(--text-xs);
    color: var(--text-muted);
    overflow: hidden;
    white-space: nowrap;
  }
  .author {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .hash {
    flex: none;
    font-family: var(--font-mono);
    color: var(--text-faint);
  }
  .ref {
    flex: none;
    padding: 0 var(--space-1);
    border-radius: var(--radius-full);
    background: var(--accent-soft);
    color: var(--accent);
  }
  .ref.remote {
    background: var(--surface-2);
    color: var(--text-muted);
  }
  .ref.tag {
    background: var(--success-soft);
    color: var(--success-text);
  }
  .ref.out {
    background: var(--warning-soft);
    color: var(--warning);
  }
  .details {
    padding: 0 0 var(--space-1) 26px;
  }
  .body {
    margin: 0 0 var(--space-1);
    padding: 0 var(--space-1_5);
    font-size: var(--text-xs);
    color: var(--text-muted);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .file {
    display: flex;
    align-items: center;
    gap: var(--space-1_5);
    width: 100%;
    min-height: 24px;
    padding: 0 var(--space-1_5);
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text);
    text-align: left;
    cursor: pointer;
    font-size: var(--text-sm);
  }
  .file:hover {
    background: var(--hover);
  }
  .file.hit .fname {
    font-weight: var(--weight-semibold);
  }
  .fname {
    white-space: nowrap;
  }
  .fname.deleted {
    text-decoration: line-through;
    color: var(--text-muted);
  }
  .dir {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-faint);
    font-size: var(--text-xs);
  }
  .counts {
    margin-left: auto;
    display: inline-flex;
    gap: 3px;
    font-family: var(--font-mono);
    font-size: var(--text-xs);
  }
  .plus {
    color: var(--success-text);
  }
  .minus {
    color: var(--danger-text);
  }
  .kind {
    width: 16px;
    text-align: center;
    font-family: var(--font-mono);
    font-size: var(--text-xs);
    font-weight: var(--weight-semibold);
  }
  .kind.mod {
    color: var(--warning-text);
  }
  .kind.add {
    color: var(--success-text);
  }
  .kind.del {
    color: var(--danger-text);
  }
  .kind.ren {
    color: var(--info);
  }
  .more {
    align-self: flex-start;
    margin-left: var(--space-1);
  }
</style>
