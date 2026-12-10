<script lang="ts">
  // Resolves a file a pull left with conflicts: for every spot where both
  // sides changed the same lines, the user picks one version (or both) and
  // sees right away which lines the file will contain.
  import { untrack } from "svelte";
  import Modal from "./Modal.svelte";
  import Check from "@lucide/svelte/icons/check";
  import FilePen from "@lucide/svelte/icons/file-pen";
  import { api, toAppError } from "../lib/api";
  import { git } from "../lib/git.svelte";
  import { ws } from "../lib/workspace.svelte";
  import { parseConflicts, resolveText, chosenLines, type Choice, type Conflict, type Parsed } from "../lib/conflicts";
  import type { Resolution } from "../lib/types";

  let { path, onClose }: { path: string; onClose: () => void } = $props();

  const change = $derived(git.status?.changes.find((c) => c.path === path));
  const theirsName = $derived(git.status?.upstream ?? git.remoteName);
  const left = $derived(git.conflicts.length);

  let parsed = $state<Parsed | null>(null);
  /** The file as it is on disk; null until read (or when it can't be read). */
  let raw = $state<string | null>(null);
  let reading = $state(true);
  let loadError = $state<string | null>(null);
  /** Unsaved edits to this file couldn't be saved: resolving would lose them. */
  let unsaved = $state(false);
  let choices: (Choice | null)[] = $state([]);
  let saving = $state(false);

  /** Lines of plain text shown around a conflict. */
  const CONTEXT = 2;

  $effect(() => {
    const p = path;
    const root = ws.project?.root;
    if (!root) return;
    // Only the path and project start a read: saving the tab must not re-run it.
    untrack(() => void load(root, p));
  });

  async function load(root: string, p: string) {
    parsed = null;
    raw = null;
    loadError = null;
    unsaved = false;
    reading = true;
    // Edits in the editor that aren't saved yet belong in what's resolved:
    // save them first, or the dialog would work on an older text.
    if (ws.tabs.some((t) => t.path === p && (t.dirty || t.conflict)) && !(await ws.saveFile(p))) {
      if (p !== path) return;
      unsaved = true;
      reading = false;
      return;
    }
    try {
      const text = await api.readFile(root, p);
      if (p !== path) return;
      const next = parseConflicts(text);
      raw = text;
      parsed = next;
      choices = next.conflicts.map(() => null);
    } catch (e) {
      if (p === path) loadError = toAppError(e).title;
    } finally {
      if (p === path) reading = false;
    }
  }

  const decided = $derived(choices.filter((c) => c !== null).length);
  const total = $derived(parsed?.conflicts.length ?? 0);

  /** Plain text right before and after conflict `k`. */
  function around(k: number): { before: string[]; after: string[] } {
    if (!parsed) return { before: [], after: [] };
    let n = -1;
    const parts = parsed.parts;
    for (let i = 0; i < parts.length; i++) {
      if (parts[i].kind !== "conflict" || ++n !== k) continue;
      const prev = parts[i - 1];
      const next = parts[i + 1];
      return {
        before: prev?.kind === "text" ? prev.lines.slice(-CONTEXT) : [],
        after: next?.kind === "text" ? trimEnd(next.lines).slice(0, CONTEXT) : [],
      };
    }
    return { before: [], after: [] };
  }

  /** The empty line after a file's last newline isn't a line anyone wrote. */
  function trimEnd(lines: string[]) {
    return lines.length && lines[lines.length - 1] === "" ? lines.slice(0, -1) : lines;
  }

  /** Lines only one side has: highlighted, so the difference jumps out. */
  function only(lines: string[], other: string[]) {
    const set = new Set(other.map((l) => l.trim()));
    return lines.map((l) => ({ text: l, differs: !set.has(l.trim()) }));
  }

  function all(c: Choice) {
    choices = choices.map(() => c);
  }

  async function apply() {
    if (!parsed || decided < total) return;
    saving = true;
    // Moves on to the next conflicted file, or closes when none is left.
    await git.resolve(path, { kind: "text", content: resolveText(parsed, choices as Choice[]) });
    saving = false;
  }

  function sides(c: Conflict) {
    return [
      { key: "mine" as Choice, title: "Your version", lines: only(c.mine, c.theirs) },
      { key: "theirs" as Choice, title: `From ${theirsName}`, lines: only(c.theirs, c.mine) },
    ];
  }

  /** Settles the file without sending its text: as it is on disk, one side's whole file, or deleted. */
  async function settle(how: Resolution) {
    saving = true;
    await git.resolve(path, how);
    saving = false;
  }

  function byHand() {
    const p = path;
    onClose();
    void ws.openFile(p);
  }
</script>

<Modal title="Resolve “{path}”" {onClose} width={980}>
  <div class="intro">
    {#if change?.deletedBy === "remote"}
      You changed this file, and {theirsName} deleted it.
    {:else if change?.deletedBy === "you"}
      You deleted this file, and {theirsName} changed it.
    {:else if change?.deletedBy === "both"}
      Both sides deleted or renamed this file.
    {:else}
      You and {theirsName} changed the same lines. For each spot, choose the version to keep; the preview shows what the file will contain.
    {/if}
    {#if left > 1}<span class="more">{left} files with conflicts</span>{/if}
  </div>

  <div class="body">
    {#if unsaved}
      <p class="msg">This file has edits that couldn't be saved. Save them or choose a version in its tab first, then resolve the conflict.</p>
    {:else if change?.deletedBy}
      {#if change.deletedBy !== "both"}
        <p class="label">The file as it is now ({change.deletedBy === "remote" ? "your version" : `the version from ${theirsName}`}):</p>
        {#if raw !== null}<pre class="whole">{raw}</pre>{:else if reading}<p class="msg muted"><span class="spinner"></span> Reading the file…</p>{:else}<p class="msg muted">{loadError ?? "No preview for this file."}</p>{/if}
      {/if}
    {:else if loadError}
      <p class="msg">{loadError}. KernTeX can't show this file line by line, so keep one version of it whole.</p>
    {:else if !parsed}
      <p class="msg muted"><span class="spinner"></span> Reading the file…</p>
    {:else if total === 0}
      <p class="msg">No conflict markers are left in this file. Mark it as resolved to keep it as it is.</p>
    {:else}
      {#each parsed.conflicts as c, k (k)}
        {@const ctx = around(k)}
        {@const choice = choices[k]}
        <section class="spot" class:done={choice !== null}>
          <div class="spot-head">
            <span class="num">Spot {k + 1} of {total}</span>
            {#if choice}<span class="chosen"><Check size={13} />{choice === "mine" ? "Your version" : choice === "theirs" ? `Version from ${theirsName}` : "Both, yours first"}</span>{/if}
          </div>
          <div class="sides">
            {#each sides(c) as side (side.key)}
              <button class="side {side.key}" class:picked={choice === side.key} aria-pressed={choice === side.key} onclick={() => (choices[k] = side.key)}>
                <span class="side-title">{side.title}<span class="use">{choice === side.key ? "Kept" : "Keep this"}</span></span>
                <span class="lines">
                  {#each side.lines as l, i (i)}<span class="line" class:differs={l.differs}>{l.text || " "}</span>{:else}<span class="line none">(nothing: these lines are removed)</span>{/each}
                </span>
              </button>
            {/each}
          </div>
          <div class="spot-foot">
            <button class="btn ghost small" class:on={choice === "both"} aria-pressed={choice === "both"} onclick={() => (choices[k] = "both")}>Keep both (yours first)</button>
          </div>
          <div class="preview" aria-label="Result">
            <span class="preview-title">The file will contain</span>
            {#each ctx.before as l, i (i)}<span class="line ctx">{l || " "}</span>{/each}
            {#if choice}
              {#each chosenLines(c, choice) as l, i (i)}<span class="line kept">{l || " "}</span>{:else}<span class="line ctx none">(no lines here)</span>{/each}
            {:else}
              <span class="line pending">Choose a version above</span>
            {/if}
            {#each ctx.after as l, i (i)}<span class="line ctx">{l || " "}</span>{/each}
          </div>
        </section>
      {/each}
    {/if}
  </div>

  <div class="actions">
    <button class="btn ghost" onclick={byHand} title="Open the file and edit the conflict markers yourself"><FilePen size={14} />Edit by hand</button>
    <span class="grow"></span>
    {#if unsaved}
      <!-- Nothing to choose until the edits are saved. -->
    {:else if change?.deletedBy === "both"}
      <button class="btn primary" disabled={saving} onclick={() => settle({ kind: "delete" })}>Delete the file</button>
    {:else if change?.deletedBy}
      <button class="btn" disabled={saving || reading} onclick={() => settle({ kind: "delete" })}>Delete the file</button>
      <button class="btn primary" disabled={saving || reading} onclick={() => settle({ kind: "asIs" })}>Keep the file</button>
    {:else if loadError}
      <button class="btn" disabled={saving} onclick={() => settle({ kind: "mine" })}>Keep your version</button>
      <button class="btn primary" disabled={saving} onclick={() => settle({ kind: "theirs" })}>Keep the version from {theirsName}</button>
    {:else if parsed && total === 0}
      <button class="btn primary" disabled={saving} onclick={() => settle({ kind: "asIs" })}>Mark as resolved</button>
    {:else if parsed}
      <button class="btn small" onclick={() => all("mine")}>All mine</button>
      <button class="btn small" onclick={() => all("theirs")}>All from {theirsName}</button>
      <button class="btn primary" disabled={decided < total || saving} onclick={apply} title={decided < total ? `Choose a version for every spot (${decided} of ${total} done)` : undefined}>
        {decided < total ? `${decided} of ${total} chosen` : "Use these versions"}
      </button>
    {/if}
  </div>
</Modal>

<style>
  .intro {
    display: flex;
    align-items: baseline;
    gap: var(--space-2);
    padding: 0 var(--space-5) var(--space-3);
    font-size: var(--text-md);
    color: var(--text-muted);
  }
  .more {
    margin-left: auto;
    flex: none;
    font-size: var(--text-sm);
    color: var(--warning);
  }
  .body {
    flex: 1;
    min-height: 120px;
    max-height: 66vh;
    overflow: auto;
    padding: var(--space-3) var(--space-5);
    border-top: 1px solid var(--border);
    border-bottom: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }
  .msg {
    margin: 0;
    display: flex;
    gap: var(--space-2);
    align-items: center;
  }
  .label {
    margin: 0;
    font-size: var(--text-sm);
    color: var(--text-muted);
  }
  .whole {
    margin: 0;
    padding: var(--space-3) var(--space-3);
    max-height: 40vh;
    overflow: auto;
    background: var(--editor-bg);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    font-family: var(--font-mono);
    font-size: var(--text-sm);
    white-space: pre-wrap;
  }
  .spot {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding-bottom: var(--space-4);
    border-bottom: 1px dashed var(--border);
  }
  .spot:last-child {
    border-bottom: none;
    padding-bottom: 0;
  }
  .spot-head {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    font-size: var(--text-sm);
  }
  .num {
    font-weight: var(--weight-semibold);
    color: var(--text-muted);
    text-transform: uppercase;
    letter-spacing: 0.05em;
    font-size: var(--text-xs);
  }
  .chosen {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    color: var(--success);
    font-weight: var(--weight-semibold);
  }
  .sides {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--space-2);
  }
  .side {
    display: flex;
    flex-direction: column;
    gap: var(--space-1_5);
    min-width: 0;
    padding: var(--space-2) var(--space-3);
    border: 1.5px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface-2);
    color: var(--text);
    text-align: left;
    cursor: pointer;
    transition: border-color var(--dur) var(--ease), background var(--dur) var(--ease);
  }
  .side:hover {
    border-color: var(--accent);
  }
  .side.picked {
    border-color: var(--success);
    background: var(--success-soft);
  }
  .side-title {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    font-size: var(--text-sm);
    font-weight: var(--weight-semibold);
  }
  .use {
    margin-left: auto;
    font-weight: var(--weight-semibold);
    color: var(--accent);
  }
  .picked .use {
    color: var(--success);
  }
  .lines,
  .preview {
    display: flex;
    flex-direction: column;
    font-family: var(--font-mono);
    font-size: var(--text-sm);
    line-height: 1.5;
  }
  .line {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    padding: 0 var(--space-1);
    border-radius: 3px;
  }
  .line.differs {
    background: var(--warning-soft);
  }
  .picked .line.differs {
    background: transparent;
  }
  .line.none,
  .line.pending {
    font-family: var(--font-ui);
    font-style: italic;
    color: var(--text-faint);
  }
  .spot-foot {
    display: flex;
    justify-content: center;
  }
  .btn.small {
    padding: 0 var(--space-2);
    font-size: var(--text-sm);
  }
  .btn.on {
    color: var(--success);
    background: var(--success-soft);
  }
  .preview {
    padding: var(--space-1_5) var(--space-2);
    border-radius: var(--radius);
    background: var(--editor-bg);
    border: 1px solid var(--border);
  }
  .preview-title {
    font-family: var(--font-ui);
    font-size: var(--text-xs);
    font-weight: var(--weight-semibold);
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-faint);
    margin-bottom: var(--space-0_5);
  }
  .line.ctx {
    color: var(--text-faint);
  }
  .line.kept {
    background: var(--success-soft);
    box-shadow: inset 3px 0 0 var(--success);
  }
  .actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-5);
  }
  .grow {
    flex: 1;
  }
  @media (max-width: 640px) {
    .sides {
      grid-template-columns: 1fr;
    }
  }
</style>
