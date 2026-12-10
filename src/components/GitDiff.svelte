<script lang="ts">
  import FileText from "@lucide/svelte/icons/file-text";
  import Modal from "./Modal.svelte";
  import DiffTable from "./DiffTable.svelte";
  import type { DiffLine } from "../lib/diff";
  import { api, toAppError } from "../lib/api";
  import { ws } from "../lib/workspace.svelte";
  import type { AppError, GitChange } from "../lib/types";

  let { change, onClose }: { change: GitChange; onClose: () => void } = $props();

  type Line = DiffLine;

  let lines = $state<Line[] | null>(null);
  let binary = $state(false);
  let error = $state<AppError | null>(null);

  $effect(() => {
    const root = ws.project?.root;
    if (!root) return;
    lines = null;
    error = null;
    api
      .gitDiff(root, change.path, change.oldPath)
      .then((text) => {
        binary = /^Binary files .* differ$/m.test(text);
        lines = parse(text);
      })
      .catch((e) => (error = toAppError(e)));
  });

  /** Unified diff → display lines with old/new line numbers; file headers dropped. */
  function parse(text: string): Line[] {
    const out: Line[] = [];
    let o = 0;
    let n = 0;
    let inHunk = false;
    for (const l of text.split("\n")) {
      const m = l.match(/^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@(.*)$/);
      if (m) {
        o = +m[1];
        n = +m[2];
        inHunk = true;
        out.push({ kind: "hunk", text: m[3].trim(), old: null, new: null });
      } else if (!inHunk) {
        continue;
      } else if (l.startsWith("+")) {
        out.push({ kind: "add", text: l.slice(1), old: null, new: n++ });
      } else if (l.startsWith("-")) {
        out.push({ kind: "del", text: l.slice(1), old: o++, new: null });
      } else if (l.startsWith(" ")) {
        out.push({ kind: "ctx", text: l.slice(1), old: o++, new: n++ });
      } else if (l.startsWith("\\")) {
        out.push({ kind: "hunk", text: l.slice(2), old: null, new: null });
      } else if (l.startsWith("diff --git")) {
        inHunk = false;
      }
    }
    return out;
  }

  const stats = $derived({
    add: lines?.filter((l) => l.kind === "add").length ?? 0,
    del: lines?.filter((l) => l.kind === "del").length ?? 0,
  });

  function open() {
    onClose();
    ws.openFile(change.path);
  }
</script>

<Modal title={change.oldPath ? `${change.oldPath} → ${change.path}` : change.path} {onClose} width={900}>
  <div class="bar">
    <span class="muted">Changes since the last commit</span>
    {#if lines}<span class="plus">+{stats.add}</span><span class="minus">−{stats.del}</span>{/if}
    {#if change.kind !== "deleted"}<button class="btn small" onclick={open}><FileText size={14} />Open file</button>{/if}
  </div>
  <div class="diff">
    {#if error}
      <p class="msg"><strong>{error.title}</strong>{#if error.hint}<br /><span class="muted">{error.hint}</span>{/if}</p>
    {:else if !lines}
      <p class="msg muted"><span class="spinner"></span>Loading…</p>
    {:else if binary}
      <p class="msg muted">Binary file (image, PDF …) — no text changes to show.</p>
    {:else if lines.length === 0}
      <p class="msg muted">No text changes (only the file mode or line endings changed).</p>
    {:else}
      <DiffTable {lines} />
    {/if}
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
  .bar .btn {
    margin-left: auto;
  }
  .btn.small {
    height: 26px;
    padding: 0 var(--space-2);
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
    max-height: 70vh;
    overflow: auto;
    border-top: 1px solid var(--border);
    background: var(--editor-bg);
    font-family: var(--font-mono);
    font-size: var(--text-sm);
    user-select: text;
  }
  .msg {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    margin: 0;
    padding: var(--space-4) var(--space-5);
    font-family: var(--font-ui);
    flex-wrap: wrap;
  }
</style>
