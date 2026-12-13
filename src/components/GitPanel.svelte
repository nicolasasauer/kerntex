<script lang="ts">
  import GitBranch from "@lucide/svelte/icons/git-branch";
  import GitMerge from "@lucide/svelte/icons/git-merge";
  import GitCommit from "@lucide/svelte/icons/git-commit-horizontal";
  import ArrowDownToLine from "@lucide/svelte/icons/arrow-down-to-line";
  import ArrowUpFromLine from "@lucide/svelte/icons/arrow-up-from-line";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import WandSparkles from "@lucide/svelte/icons/wand-sparkles";
  import CloudUpload from "@lucide/svelte/icons/cloud-upload";
  import Link from "@lucide/svelte/icons/link";
  import Download from "@lucide/svelte/icons/download";
  import FilePen from "@lucide/svelte/icons/file-pen";
  import Undo2 from "@lucide/svelte/icons/undo-2";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import SideTabs from "./SideTabs.svelte";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import CloudOff from "@lucide/svelte/icons/cloud-off";
  import { settings } from "../lib/settings.svelte";
  import { platform, isCompact } from "../lib/platform.svelte";
  import { ui } from "../lib/commands.svelte";
  import GitDiff from "./GitDiff.svelte";
  import { git, remoteLabel, timeAgo } from "../lib/git.svelte";
  import { ws } from "../lib/workspace.svelte";
  import { openUrl } from "../lib/api";
  import type { ChangeKind, GitChange } from "../lib/types";

  const st = $derived(git.status);
  let spinning = $state(false);
  let editingRemote = $state(false);
  let remoteUrl = $state("");
  let name = $state("");
  let email = $state("");

  // Elapsed time of the running operation.
  let now = $state(performance.now());
  $effect(() => {
    if (!git.op) return;
    now = performance.now();
    const t = setInterval(() => (now = performance.now()), 250);
    return () => clearInterval(t);
  });

  const BADGE: Record<ChangeKind, { letter: string; label: string; cls: string }> = {
    modified: { letter: "M", label: "Modified", cls: "mod" },
    added: { letter: "A", label: "Added", cls: "add" },
    untracked: { letter: "U", label: "New file", cls: "add" },
    deleted: { letter: "D", label: "Deleted", cls: "del" },
    renamed: { letter: "R", label: "Renamed", cls: "ren" },
    conflicted: { letter: "!", label: "Conflict", cls: "del" },
  };

  function split(path: string) {
    const i = path.lastIndexOf("/");
    return i < 0 ? { name: path, dir: "" } : { name: path.slice(i + 1), dir: path.slice(0, i) };
  }

  async function refresh() {
    spinning = true;
    await git.refresh();
    setTimeout(() => (spinning = false), 300);
    void git.checkRemote({ force: true });
  }

  // "checked 3 min ago" stays current.
  let tick = $state(Date.now());
  $effect(() => {
    const t = setInterval(() => (tick = Date.now()), 30_000);
    return () => clearInterval(t);
  });
  const host = $derived(remoteLabel(st?.remoteUrl ?? null).split("/")[0] || "the remote");

  function openChange(c: GitChange) {
    if (c.kind === "conflicted") git.resolving = c.path;
    else if (c.kind === "deleted") git.diffFor = c;
    else ws.openFile(c.path);
  }

  async function saveRemote(e: SubmitEvent) {
    e.preventDefault();
    // Connecting for the first time: upload the existing commits right away,
    // so "connected" also means "online".
    const pushNow = !st?.remote && !!st?.hasCommits;
    if (await git.setRemote(remoteUrl, pushNow)) editingRemote = false;
  }

  async function saveIdentity(e: SubmitEvent) {
    e.preventDefault();
    await git.setIdentity(name, email);
  }

  function messageKey(e: KeyboardEvent) {
    // Ctrl+Enter = the primary button.
    if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      e.stopPropagation();
      if (git.canCommit) git.commit(!!st?.remote);
      else if (git.canPush) git.push();
    }
  }

  function secs(ms: number) {
    return Math.max(0, Math.round(ms / 1000)) + " s";
  }
</script>

<div class="git">
  <div class="head">
    {#if isCompact()}<span class="ptitle">Git</span>{:else}<SideTabs />{/if}
    <div class="tools">
      {#if platform.managesGitLogins}
        <button class="icon-btn" title="Git sign-ins (access tokens)" aria-label="Git sign-ins" onclick={() => (ui.gitAccounts = true)}><KeyRound size={16} /></button>
      {/if}
      {#if st?.repo}
        <button class="icon-btn" title={st.upstream ? `Pull: get changes from ${st.upstream}` : "Pull (available after the first push)"} aria-label="Pull" disabled={!st.upstream || !!git.op} onclick={() => git.pull()}><ArrowDownToLine size={16} /></button>
        <button class="icon-btn" title={st.remote ? `Push to ${st.remote}` : "Push (add a remote first)"} aria-label="Push" disabled={!st.remote || !st.hasCommits || !!git.op} onclick={() => git.push()}><ArrowUpFromLine size={16} /></button>
      {/if}
      <button class="icon-btn" class:spin={spinning || git.loading} title="Refresh the Git status and check the remote for new commits" aria-label="Refresh Git status" onclick={refresh}><RefreshCw size={16} /></button>
    </div>
  </div>

  <div class="body">
    {#if !st}
      {#if git.error}
        <div class="empty">
          <TriangleAlert size={22} />
          <p class="title">{git.error.title}</p>
          {#if git.error.hint}<p class="muted">{git.error.hint}</p>{/if}
          <button class="btn" onclick={refresh}>Try again</button>
        </div>
      {:else}
        <div class="loading muted"><span class="spinner"></span>Reading Git status…</div>
      {/if}
    {:else if !st.gitVersion}
      <div class="empty">
        <GitBranch size={24} />
        <p class="title">Git isn't installed</p>
        <p class="muted">KernTeX uses the Git on your computer. On Windows, install “Git for Windows” — it also signs you in to GitHub through your browser.</p>
        <button class="btn primary" onclick={() => openUrl("https://git-scm.com/downloads")}><Download size={14} />Download Git</button>
        <button class="btn ghost" onclick={refresh}>I installed it — check again</button>
      </div>
    {:else if !st.repo}
      <div class="empty">
        <GitBranch size={24} />
        <p class="title">Keep every version of your project</p>
        <p class="muted">Git saves snapshots (commits) of your project and syncs them with GitHub, GitLab or Overleaf.</p>
        <button class="btn primary" disabled={!!git.op} onclick={() => git.setUp()}><GitBranch size={14} />Set up Git for this project</button>
      </div>
    {:else}
      <div class="branch" title={st.remoteUrl ?? "No remote"}>
        <GitBranch size={14} />
        <span class="name">{st.branch ?? "detached HEAD"}</span>
        {#if st.remote && st.hasCommits && st.branch && !st.upstream}<span class="sync warn" title="This branch isn't on {st.remote} yet — push to upload it">↑ not pushed</span>
        {:else if st.ahead > 0}<span class="sync" title="{st.ahead} commit(s) not pushed yet">↑{st.ahead}</span>{/if}
        {#if st.behind > 0}<span class="sync" title="{st.behind} commit(s) on the remote you don't have yet">↓{st.behind}</span>{/if}
        {#if st.remoteUrl && !editingRemote}
          <button class="remote" title="{st.remoteUrl} — click to change" onclick={() => { remoteUrl = st.remoteUrl ?? ""; editingRemote = true; }}>{remoteLabel(st.remoteUrl)}</button>
        {/if}
      </div>

      {#if st.upstream && settings.autoFetch}
        {@const check = git.remoteCheck}
        <div class="check" role="status">
          {#if git.checking}
            <span class="spinner"></span><span>Checking {st.upstream} for new commits…</span>
          {:else if check?.error?.code === "gitSignIn"}
            <KeyRound size={13} /><span>Not signed in to {host}, so new commits can't be checked.</span>
            <button class="link" disabled={!!git.op} onclick={() => git.signInToRemote()}>Sign in</button>
          {:else if check?.error}
            <CloudOff size={13} /><span title={[check.error.hint, check.error.detail].filter(Boolean).join(" — ")}>Couldn't check {st.upstream}: {check.error.title.toLowerCase()}.</span>
            <button class="link" disabled={!!git.op} onclick={() => git.checkRemote({ force: true })}>Try again</button>
          {:else if check && st.behind === 0}
            <span>Up to date with {st.upstream} · checked {timeAgo(Math.floor(Math.min(check.at, tick) / 1000))}</span>
          {/if}
        </div>
      {/if}

      {#if st.upstream && st.behind > 0 && !st.merging}
        <div class="card incoming">
          <p class="card-title"><ArrowDownToLine size={14} />{st.behind} new commit{st.behind === 1 ? "" : "s"} on {st.upstream}</p>
          <p class="muted small">
            {#if st.changes.length}Pull to get {st.behind === 1 ? "it" : "them"}. Your uncommitted changes stay; if Git can't combine them, it stops before changing anything.
            {:else}Pull to get {st.behind === 1 ? "it" : "them"} into your files.{/if}
          </p>
          <div class="row"><button class="btn primary" disabled={!!git.op} onclick={() => git.pull()}><ArrowDownToLine size={14} />Pull</button></div>
        </div>
      {/if}

      {#if !st.remote || editingRemote}
        <form class="card" onsubmit={saveRemote}>
          <p class="card-title"><Link size={14} />{st.remote ? "Change remote" : "Connect to GitHub, GitLab or Overleaf"}</p>
          <p class="muted small">Paste the repository URL, e.g. of a new, empty GitHub repository or your Overleaf Git URL (Overleaf: Menu → Git).{#if !st.remote && st.hasCommits}{" "}Your commits are uploaded right after saving.{/if}</p>
          <!-- svelte-ignore a11y_autofocus -->
          <input class="input" placeholder="https://github.com/you/thesis.git" bind:value={remoteUrl} autofocus={editingRemote} spellcheck="false" aria-label="Remote URL" />
          <div class="row">
            <button class="btn primary" type="submit" disabled={!remoteUrl.trim() || !!git.op}>
              {#if !st.remote && st.hasCommits}<CloudUpload size={14} />Save & Push{:else}Save{/if}
            </button>
            {#if editingRemote}<button class="btn ghost" type="button" onclick={() => (editingRemote = false)}>Cancel</button>{/if}
          </div>
        </form>
      {/if}

      {#if !st.identity}
        <form class="card" onsubmit={saveIdentity}>
          <p class="card-title">Who's committing?</p>
          <p class="muted small">Git writes your name and email into every commit. They're saved in your Git settings for all projects.</p>
          <input class="input" placeholder="Your name" bind:value={name} aria-label="Name" />
          <input class="input" placeholder="you@example.com" type="email" bind:value={email} aria-label="Email" />
          <div class="row"><button class="btn primary" type="submit" disabled={!name.trim() || !email.includes("@")}>Save</button></div>
        </form>
      {/if}

      {#if st.merging}
        <div class="card warn">
          <p class="card-title"><GitMerge size={14} />{git.conflicts.length ? "Merge conflict" : "Merge ready to commit"}</p>
          {#if git.conflicts.length}
            <p class="small">You and {st.upstream ?? "the remote"} changed the same lines. For each file, choose which version to keep.</p>
            {#each git.conflicts as c (c.path)}
              <button class="conflict" title="Choose which version to keep" onclick={() => (git.resolving = c.path)}><FilePen size={13} />{c.path}<span class="go">Resolve…</span></button>
            {/each}
          {:else}
            <p class="small">All conflicts are resolved. Commit to finish the merge.</p>
          {/if}
          <div class="row"><button class="btn" disabled={!!git.op} onclick={() => git.abortMerge()}>Abort merge</button></div>
        </div>
      {/if}

      <div class="compose">
        <div class="msg">
          <textarea
            class="input"
            rows="3"
            placeholder={st.changes.length || st.merging ? "Commit message — what did you change?" : "No changes to commit"}
            value={git.message}
            oninput={(e) => git.setMessage(e.currentTarget.value)}
            onkeydown={messageKey}
            disabled={!st.identity}
            aria-label="Commit message"
            spellcheck="true"
          ></textarea>
          <button
            class="icon-btn suggest"
            class:busy={git.suggesting}
            title="Suggest a message from the changes"
            aria-label="Suggest a commit message"
            disabled={!st.changes.length || !!git.op}
            onclick={() => git.suggest(true)}
          ><WandSparkles size={14} /></button>
        </div>
        <div class="actions">
          {#if git.canPush}
            <button class="btn primary grow" title="Upload your commits to {st.remote} (Ctrl+Enter)" onclick={() => git.push()}>
              <CloudUpload size={14} />{st.upstream ? `Push ${st.ahead} commit${st.ahead === 1 ? "" : "s"}` : `Push to ${st.remote}`}
            </button>
          {:else if st.remote}
            <button class="btn primary grow" disabled={!git.canCommit} title="Commit all changes, get the latest from {st.remote}, then push (Ctrl+Enter)" onclick={() => git.commit(true)}>
              <CloudUpload size={14} />Commit & Push
            </button>
            <button class="btn small" disabled={!git.canCommit} title="Commit locally without pushing" onclick={() => git.commit(false)}>Commit</button>
          {:else}
            <button class="btn primary grow" disabled={!git.canCommit} title="Commit all changes (Ctrl+Enter)" onclick={() => git.commit(false)}>
              <GitCommit size={14} />Commit
            </button>
          {/if}
        </div>
        {#if git.op}
          <div class="op" role="status">
            <span class="spinner"></span>
            <div class="op-text">
              <span>{git.op.label} <span class="muted">{secs(now - git.op.startedAt)}</span></span>
              {#if git.op.line}<span class="op-line muted">{git.op.line}</span>{/if}
            </div>
            {#if git.op.cancelable}<button class="btn ghost small" onclick={() => git.cancel()}>Cancel</button>{/if}
          </div>
        {/if}
      </div>

      <div class="section">
        <span>Changes</span>
        {#if st.changes.length}<span class="count">{st.changes.length}</span>{/if}
        {#if st.changes.some((c) => c.kind !== "conflicted") && !st.merging}
          <button class="discard-all" title="Discard all changes: back to the last commit (new files go to the trash)" disabled={!!git.op} onclick={() => git.discard(st.changes)}><Undo2 size={12} />Discard all</button>
        {/if}
      </div>
      {#if st.changes.length}
        <ul class="changes">
          {#each st.changes as c (c.path)}
            {@const b = BADGE[c.kind]}
            {@const f = split(c.path)}
            <li class="row-change">
              <button class="change" title="{b.label}: {c.oldPath ? `${c.oldPath} → ` : ''}{c.path} — {c.kind === 'conflicted' ? 'click to choose which version to keep' : 'click to see the changes, double-click to open'}" onclick={() => (c.kind === "conflicted" ? (git.resolving = c.path) : (git.diffFor = c))} ondblclick={() => openChange(c)}>
                <span class="file" class:deleted={c.kind === "deleted"}>{f.name}</span>
                {#if f.dir}<span class="dir">{f.dir}</span>{/if}
                <span class="kind {b.cls}" aria-label={b.label}>{b.letter}</span>
              </button>
              {#if c.kind !== "conflicted" && !st.merging}
                <button class="icon-btn discard" title="Discard changes to {c.path}" aria-label="Discard changes to {c.path}" disabled={!!git.op} onclick={() => git.discard([c])}><Undo2 size={13} /></button>
              {/if}
            </li>
          {/each}
        </ul>
      {:else}
        <p class="none muted">No changes since the last commit.</p>
      {/if}

      {#if st.lastCommit}
        <div class="last muted" title="{st.lastCommit.hash} · {new Date(st.lastCommit.time * 1000).toLocaleString()}">
          <GitCommit size={13} /><span class="subj">{st.lastCommit.subject}</span><span class="when">{timeAgo(st.lastCommit.time)}</span>
        </div>
      {/if}
    {/if}
  </div>
</div>

{#if git.diffFor}
  <GitDiff change={git.diffFor} onClose={() => (git.diffFor = null)} />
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
  .git {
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
    width: 26px;
    height: 26px;
  }
  .icon-btn:disabled {
    opacity: 0.4;
    cursor: default;
    transform: none;
    background: transparent;
  }
  .spin :global(svg) {
    animation: spin 0.6s linear infinite;
  }
  .body {
    flex: 1;
    overflow: auto;
    padding: var(--space-2);
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }
  .loading {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    padding: var(--space-3) var(--space-1_5);
  }
  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-6) var(--space-3);
    text-align: center;
    color: var(--text-muted);
  }
  .empty p {
    margin: 0;
    font-size: var(--text-sm);
  }
  .empty .title {
    color: var(--text);
    font-weight: var(--weight-semibold);
    font-size: var(--text-md);
  }
  .branch {
    display: flex;
    align-items: center;
    gap: var(--space-1_5);
    padding: var(--space-0_5) var(--space-1);
    color: var(--text-muted);
    min-width: 0;
  }
  .branch .name {
    color: var(--text);
    font-weight: var(--weight-semibold);
  }
  .sync {
    font-size: var(--text-xs);
    padding: 0 var(--space-1);
    border-radius: var(--radius-full);
    background: var(--accent-soft);
    color: var(--accent);
    white-space: nowrap;
  }
  .sync.warn {
    background: var(--warning-soft);
    color: var(--warning);
  }
  .remote {
    margin-left: auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    border: none;
    background: transparent;
    color: var(--text-faint);
    font-size: var(--text-xs);
    padding: var(--space-0_5) var(--space-1);
    min-height: 24px; /* WCAG 2.5.8 target size */
    border-radius: var(--radius-sm);
    cursor: pointer;
  }
  .remote:hover {
    color: var(--text);
    background: var(--hover);
  }
  .card {
    display: flex;
    flex-direction: column;
    gap: var(--space-1_5);
    padding: var(--space-3);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface-2);
  }
  .card.warn {
    border-color: var(--warning);
    background: var(--warning-soft);
  }
  .card p {
    margin: 0;
  }
  .card-title {
    display: flex;
    align-items: center;
    gap: var(--space-1_5);
    font-weight: var(--weight-semibold);
  }
  .small {
    font-size: var(--text-sm);
  }
  .row {
    display: flex;
    gap: var(--space-1_5);
  }
  .conflict {
    display: flex;
    align-items: center;
    gap: var(--space-1_5);
    border: none;
    background: transparent;
    color: var(--text);
    padding: var(--space-1) var(--space-1);
    border-radius: var(--radius-sm);
    text-align: left;
    cursor: pointer;
    font-family: var(--font-mono);
    font-size: var(--text-sm);
  }
  .conflict:hover {
    background: var(--hover);
  }
  .conflict .go {
    margin-left: auto;
    font-family: var(--font-ui);
    color: var(--accent);
  }
  .check {
    display: flex;
    align-items: center;
    gap: var(--space-1_5);
    padding: 0 var(--space-1);
    font-size: var(--text-xs);
    color: var(--text-muted);
    min-height: 18px;
  }
  .check :global(svg) {
    flex: none;
  }
  .check .spinner {
    width: 11px;
    height: 11px;
  }
  .link {
    flex: none;
    border: none;
    background: transparent;
    color: var(--accent);
    font: inherit;
    font-weight: var(--weight-semibold);
    padding: 0 var(--space-0_5);
    cursor: pointer;
  }
  .link:hover {
    text-decoration: underline;
  }
  .link:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .card.incoming {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .compose {
    display: flex;
    flex-direction: column;
    gap: var(--space-1_5);
  }
  .msg {
    position: relative;
  }
  textarea.input {
    width: 100%;
    height: auto;
    min-height: 62px;
    padding: 7px 30px 7px 9px;
    resize: vertical;
    font: inherit;
    line-height: 1.4;
  }
  .suggest {
    position: absolute;
    top: 4px;
    right: 4px;
    width: 24px;
    height: 24px;
  }
  .suggest.busy :global(svg) {
    animation: pulse 0.9s ease-in-out infinite;
  }
  @keyframes pulse {
    50% {
      opacity: 0.3;
    }
  }
  .actions {
    display: flex;
    gap: var(--space-1_5);
  }
  .grow {
    flex: 1;
    justify-content: center;
  }
  .btn.small {
    padding: 0 var(--space-2);
    font-size: var(--text-sm);
  }
  .op {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-1_5) var(--space-2);
    border-radius: var(--radius-sm);
    background: var(--accent-soft);
    animation: fade-in var(--dur) var(--ease);
  }
  .op-text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    font-size: var(--text-sm);
  }
  .op-line {
    font-size: var(--text-xs);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .section {
    display: flex;
    align-items: center;
    gap: var(--space-1_5);
    margin-top: var(--space-1);
    padding: 0 var(--space-1);
    font-size: var(--text-xs);
    font-weight: var(--weight-semibold);
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-muted);
  }
  .count {
    padding: 0 var(--space-1);
    border-radius: var(--radius-full);
    background: var(--surface-2);
    letter-spacing: 0;
  }
  .changes {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .row-change {
    position: relative;
  }
  /* Shown on hover / keyboard focus, over the status letter. */
  .discard {
    position: absolute;
    right: 22px;
    top: 50%;
    transform: translateY(-50%);
    width: 24px; /* WCAG 2.5.8 target size */
    height: 24px;
    opacity: 0;
  }
  .row-change:hover .discard,
  .discard:focus-visible {
    opacity: 1;
  }
  @media (hover: none) {
    .discard {
      opacity: 1;
    }
  }
  .discard-all {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 3px;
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
    cursor: pointer;
  }
  .discard-all:hover:not(:disabled) {
    background: var(--hover);
    color: var(--text);
  }
  .change {
    display: flex;
    align-items: center;
    gap: var(--space-1_5);
    width: 100%;
    min-height: 26px; /* grows with the system font size (Android) */
    padding: 0 var(--space-1_5);
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text);
    text-align: left;
    cursor: pointer;
  }
  .change:hover {
    background: var(--hover);
  }
  .change:active {
    background: var(--pressed);
  }
  .file {
    white-space: nowrap;
  }
  .file.deleted {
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
  .kind {
    margin-left: auto;
    width: 16px;
    text-align: center;
    font-family: var(--font-mono);
    font-size: var(--text-xs);
    font-weight: var(--weight-semibold);
  }
  /* The text variants: 4.5:1 (the plain status colours are for icons and fills). */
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
  .none {
    margin: 0;
    padding: var(--space-0_5) var(--space-1_5);
    font-size: var(--text-sm);
  }
  .last {
    display: flex;
    align-items: center;
    gap: var(--space-1_5);
    margin-top: auto;
    padding: var(--space-1_5) var(--space-1) 0;
    border-top: 1px solid var(--border);
    font-size: var(--text-xs);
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
  }
</style>
