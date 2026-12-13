<script lang="ts">
  import FileText from "@lucide/svelte/icons/file-text";
  import Undo2 from "@lucide/svelte/icons/undo-2";
  import { git } from "../lib/git.svelte";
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

  /** First line in the current file that the diff shows as changed (for a pure deletion: where it was). */
  const firstChanged = $derived.by(() => {
    if (!lines) return undefined;
    const i = lines.findIndex((l) => l.kind === "add" || l.kind === "del");
    if (i < 0) return undefined;
    // Deleted lines have no number in the current file: the next line that's
    // still there (often the replacement), else the one before.
    const after = lines.slice(i).find((l) => l.new != null);
    const before = lines.slice(0, i).reverse().find((l) => l.new != null);
    return after?.new ?? before?.new ?? undefined;
  });

  function open() {
    // Read everything before closing: closing clears `change` in the parent.
    const path = change.path;
    const line = firstChanged;
    onClose();
    void ws.openFile(path, line);
  }

  async function discard() {
    const c = change;
    if (await git.discard([c])) onClose();
  }
</script>

<Modal title={change.oldPath ? `${change.oldPath} → ${change.path}` : change.path} {onClose} width={900}>
  <div class="bar">
    <span class="muted">Changes since the last commit</span>
    {#if lines}<span class="plus">+{stats.add}</span><span class="minus">−{stats.del}</span>{/if}
    <span class="buttons">
      {#if change.kind !== "conflicted" && !git.status?.merging}
        <button class="btn small" title="Back to the last commit{change.kind === 'untracked' || change.kind === 'added' ? ' (the new file goes to the trash)' : ''}" disabled={!!git.op} onclick={discard}><Undo2 size={14} />Discard changes</button>
      {/if}
      {#if change.kind !== "deleted"}<button class="btn small" title={firstChanged ? `Open at line ${firstChanged}` : "Open the file"} onclick={open}><FileText size={14} />Open file</button>{/if}
    </span>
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
  .buttons {
    margin-left: auto;
    display: flex;
    gap: var(--space-2);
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
