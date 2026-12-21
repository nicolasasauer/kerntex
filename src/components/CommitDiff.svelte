<script lang="ts">
  import FileText from "@lucide/svelte/icons/file-text";
  import FileClock from "@lucide/svelte/icons/file-clock";
  import Modal from "./Modal.svelte";
  import DiffTable from "./DiffTable.svelte";
  import PictureDiff from "./PictureDiff.svelte";
  import { parseUnified, pictureExt, type DiffLine } from "../lib/diff";
  import { api, toAppError } from "../lib/api";
  import { ws } from "../lib/workspace.svelte";
  import { timeAgo } from "../lib/git.svelte";
  import { history, type CommitDiffTarget } from "../lib/history.svelte";
  import type { AppError, FileNode } from "../lib/types";

  /** One file as a commit changed it (against the commit's first parent). */
  let { target, onClose }: { target: CommitDiffTarget; onClose: () => void } = $props();

  let lines = $state<DiffLine[] | null>(null);
  let binary = $state(false);
  let error = $state<AppError | null>(null);

  const ext = $derived(pictureExt(target.file.path));
  const root = $derived(ws.project?.root);
  /** The file as the commit's parent had it, and as the commit left it. */
  const readBefore = $derived.by(() => {
    const { commit, file } = target;
    const r = root;
    return r && file.kind !== "added" ? () => api.gitFileBytes(r, commit.hash, true, file.oldPath ?? file.path) : null;
  });
  const readAfter = $derived.by(() => {
    const { commit, file } = target;
    const r = root;
    return r && file.kind !== "deleted" ? () => api.gitFileBytes(r, commit.hash, false, file.path) : null;
  });

  $effect(() => {
    const root = ws.project?.root;
    const { commit, file } = target;
    if (!root || ext) return;
    lines = null;
    error = null;
    api
      .gitCommitDiff(root, commit.hash, file.path, file.oldPath)
      .then((text) => {
        binary = /^Binary files .* differ$/m.test(text);
        lines = parseUnified(text);
      })
      .catch((e) => (error = toAppError(e)));
  });

  const stats = $derived({
    add: lines?.filter((l) => l.kind === "add").length ?? 0,
    del: lines?.filter((l) => l.kind === "del").length ?? 0,
  });
  const c = $derived(target.commit);
  const f = $derived(target.file);

  /** The file is still in the project, so it can be opened. */
  const exists = $derived.by(() => {
    const has = (nodes: FileNode[]): boolean => nodes.some((n) => (n.isDir ? has(n.children) : n.path === f.path));
    return has(ws.project?.tree ?? []);
  });

  function open() {
    const path = f.path;
    onClose();
    void ws.openFile(path);
  }

  function fileHistory() {
    const path = f.path;
    onClose();
    history.showFile(path);
  }
</script>

<Modal title={f.oldPath ? `${f.oldPath} → ${f.path}` : f.path} {onClose} width={900}>
  <div class="bar">
    <span class="hash">{c.short}</span>
    <span class="subject" title={c.subject}>{c.subject}</span>
    <span class="muted who" title="{c.author} <{c.email}> · {new Date(c.time * 1000).toLocaleString()}">{c.author} · {timeAgo(c.time)}</span>
    {#if lines && !ext}<span class="plus">+{stats.add}</span><span class="minus">−{stats.del}</span>{/if}
    <span class="buttons">
      {#if history.file !== f.path}<button class="btn small" title="Only the commits that changed {f.path}" onclick={fileHistory}><FileClock size={14} />File history</button>{/if}
      {#if exists}<button class="btn small" title="Open the current version of {f.path}" onclick={open}><FileText size={14} />Open file</button>{/if}
    </span>
  </div>
  <div class="diff">
    {#if ext}
      <PictureDiff {ext} before={readBefore} after={readAfter} beforeLabel={f.kind === "deleted" ? "Deleted (before this commit)" : "Before this commit"} afterLabel={readBefore ? "After this commit" : "Added in this commit"} />
    {:else if error}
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
    min-width: 0;
  }
  .hash {
    flex: none;
    font-family: var(--font-mono);
    font-size: var(--text-xs);
    color: var(--text-muted);
  }
  .subject {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: var(--weight-semibold);
  }
  .who {
    flex: none;
    margin-left: auto;
  }
  .buttons {
    flex: none;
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
