<script lang="ts">
  import { untrack } from "svelte";
  import Modal from "./Modal.svelte";
  import DiffTable from "./DiffTable.svelte";
  import { diffLines } from "../lib/diff";
  import { ws } from "../lib/workspace.svelte";

  let { path, onClose }: { path: string; onClose: () => void } = $props();

  const tab = $derived(ws.tabs.find((t) => t.path === path));
  // Read once: the editor text isn't reactive, and the dialog is modal.
  const mine = untrack(() => ws.editor?.text(path) ?? "");
  const lines = $derived(tab?.conflict?.disk != null ? diffLines(tab.conflict.disk, mine) : []);
  const stats = $derived({ add: lines.filter((l) => l.kind === "add").length, del: lines.filter((l) => l.kind === "del").length });

  // Resolved elsewhere (or the tab closed): nothing left to compare.
  $effect(() => {
    if (!tab?.conflict) onClose();
  });

  // `path` follows ws.comparing, which closing clears: take it first.
  async function keep() {
    const p = path;
    onClose();
    await ws.keepMine(p);
  }
  async function theirs() {
    const p = path;
    onClose();
    await ws.loadTheirs(p);
  }
</script>

<Modal title="Compare “{path}”" {onClose} width={900}>
  <div class="bar">
    <span class="muted"><span class="minus">−</span> on disk (changed outside KernTeX) · <span class="plus">+</span> your unsaved version</span>
    <span class="plus">+{stats.add}</span><span class="minus">−{stats.del}</span>
  </div>
  <div class="diff">
    {#if lines.length === 0}
      <p class="msg muted">The texts only differ in line endings.</p>
    {:else}
      <DiffTable {lines} />
    {/if}
  </div>
  <div class="actions">
    <button class="btn" onclick={theirs} title="Discard your unsaved edits">Load version on disk</button>
    <button class="btn primary" onclick={keep} title="Save your version over the one on disk">Keep mine</button>
  </div>
</Modal>

<style>
  .bar {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-1) var(--space-5) var(--space-3);
    font-size: var(--text-sm);
  }
  .plus {
    color: var(--success);
    font-weight: var(--weight-semibold);
  }
  .minus {
    color: var(--danger);
    font-weight: var(--weight-semibold);
  }
  .diff {
    flex: 1;
    min-height: 120px;
    max-height: 62vh;
    overflow: auto;
    border-top: 1px solid var(--border);
    border-bottom: 1px solid var(--border);
    background: var(--editor-bg);
    font-family: var(--font-mono);
    font-size: var(--text-sm);
    user-select: text;
  }
  .msg {
    margin: 0;
    padding: var(--space-4) var(--space-5);
    font-family: var(--font-ui);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-5);
  }
</style>
