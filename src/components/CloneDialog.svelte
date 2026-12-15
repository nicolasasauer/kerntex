<script lang="ts">
  // “Import from GitHub”: clone a project from GitHub, GitLab, Overleaf …
  // On Android into the app's projects, on the desktop into a folder of the user's choice.
  import GitBranch from "@lucide/svelte/icons/git-branch";
  import Folder from "@lucide/svelte/icons/folder";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import Modal from "./Modal.svelte";
  import { onMount } from "svelte";
  import { api, copyText, joinPath, pickFolder, toAppError } from "../lib/api";
  import { cloneTarget } from "../lib/gitUrl";
  import { settings } from "../lib/settings.svelte";
  import { needGitSignIn, ui } from "../lib/commands.svelte";
  import { ws } from "../lib/workspace.svelte";
  import { platform } from "../lib/platform.svelte";
  import { toast } from "../lib/toasts.svelte";
  import type { AppError, GitLogin } from "../lib/types";

  let url = $state("");
  let running = $state(false);
  let copied = $state(false);
  let line = $state("");
  let logins: GitLogin[] = $state([]);
  /** Why the last try failed; stays until the next one (a toast is gone too soon to read Git's message on a phone). */
  let error: AppError | null = $state(null);

  /** What `git clone` gets: `owner/repo` and links into a GitHub repository are expanded. */
  const target = $derived(cloneTarget(url));
  /** Desktop: the folder the project folder is created in. */
  let parent = $state(settings.cloneParent || platform.projectsDir);
  const folderName = $derived(
    target?.url
      .replace(/[/\\]+$/, "")
      .split(/[/:\\]/)
      .pop()
      ?.replace(/\.git$/i, "") || null,
  );
  const host = $derived(
    (() => {
      const m = (target?.url ?? "").match(/^https?:\/\/(?:[^@/]+@)?([^/:]+)/i);
      return m ? m[1].toLowerCase() : null;
    })(),
  );
  const signedIn = $derived(host != null && logins.some((l) => l.host === host));

  onMount(() => {
    let off: (() => void) | undefined;
    api.onGitProgress((p) => {
      if (p.op === "clone") line = p.line;
    }).then((u) => (off = u));
    return () => off?.();
  });

  async function clone() {
    error = null;
    copied = false;
    running = true;
    line = "Connecting…";
    try {
      const root = platform.mobile ? await api.gitClone(target!.url) : await api.gitClone(target!.url, parent);
      if (!platform.mobile) settings.cloneParent = parent;
      ui.clone = false;
      toast({ kind: "success", source: "Git", title: "Repository cloned", body: root.split("/").pop() ?? null });
      await ws.openProject(root);
    } catch (err) {
      const a = toAppError(err);
      if (/canceled/i.test(a.title)) error = null;
      // A private repository: sign in right here, then clone again.
      else if (a.code === "gitSignIn" && platform.managesGitLogins) needGitSignIn(host, () => void clone());
      else error = a;
    } finally {
      running = false;
    }
  }

  // Signed in from the dialog opened above: show it.
  $effect(() => {
    if (!ui.gitAccounts && platform.managesGitLogins) api.gitLogins().then((l) => (logins = l)).catch(() => {});
  });

  async function chooseFolder() {
    const dir = await pickFolder("Where should the project folder be created?");
    if (dir) parent = dir;
  }

  function close() {
    if (running) api.gitCancel().catch(() => {});
    ui.clone = false;
  }
</script>

<Modal title="Import from GitHub" width={560} onClose={close}>
  <form
    class="body"
    onsubmit={(e) => {
      e.preventDefault();
      void clone();
    }}
  >
    <label>
      <span>Repository</span>
      <!-- svelte-ignore a11y_autofocus -->
      <input
        class="input"
        bind:value={url}
        placeholder="owner/repo or https://github.com/owner/repo"
        autofocus={!platform.mobile}
        inputmode="url"
        autocapitalize="off"
        autocomplete="off"
        spellcheck="false"
        required
        disabled={running}
      />
    </label>
    {#if target?.expanded}
      <p class="small resolved" aria-live="polite">Clones <code>{target.url}</code></p>
    {/if}
    <p class="muted small">
      Paste the address from your browser or <i>Code → HTTPS</i> on GitHub. GitLab, Codeberg, Overleaf (<i>Menu → Git</i>) and any other Git server work too.
      {#if platform.managesGitLogins}
        {#if host && signedIn}
          Signed in to <b>{host}</b>.
        {:else}
          Private repository? <button type="button" class="link" onclick={() => (ui.gitAccounts = true)}><KeyRound size={13} /> Sign in{host ? ` to ${host}` : ""}</button> first.
        {/if}
      {/if}
    </p>
    {#if !platform.mobile}
      <div class="dest">
        <span class="dest-label">Save in</span>
        <span class="dest-path" title={parent}><Folder size={14} /><bdi>{folderName ? joinPath(parent, folderName) : parent}</bdi></span>
        <button type="button" class="btn ghost small-btn" onclick={chooseFolder} disabled={running}>Change…</button>
      </div>
    {/if}
    {#if running}
      <div class="progress" role="status"><span class="spinner"></span><span class="line">{line}</span></div>
    {/if}
    {#if error}
      {@const e = error}
      <div class="err" role="alert">
        <p><b>{e.title}.</b> {e.hint ?? ""}</p>
        {#if e.detail}
          <pre>{e.detail}</pre>
          <button type="button" class="link" onclick={async () => (copied = await copyText(`${e.title}\n${e.detail}`))}>
            {copied ? "Copied" : "Copy the details"}
          </button>
        {/if}
      </div>
    {/if}
    <div class="foot">
      <button type="button" class="btn ghost" onclick={close}>{running ? "Stop" : "Cancel"}</button>
      <button type="submit" class="btn primary" disabled={running || !target || (!platform.mobile && !parent)}>
        <GitBranch size={14} /> Clone
      </button>
    </div>
  </form>
</Modal>

<style>
  .body {
    padding: var(--space-2) var(--space-5) var(--space-4);
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }
  label {
    display: flex;
    flex-direction: column;
    gap: var(--space-1_5);
    font-weight: var(--weight-semibold);
    font-size: var(--text-md);
  }
  .small {
    font-size: var(--text-sm);
    margin: 0;
    line-height: 1.5;
  }
  .link {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    border: none;
    background: none;
    padding: 0;
    color: var(--accent);
    font: inherit;
    font-weight: var(--weight-semibold);
    cursor: pointer;
  }
  .resolved {
    margin-top: calc(-1 * var(--space-1_5));
    color: var(--text-muted);
    overflow-wrap: anywhere;
  }
  .resolved code {
    font-family: var(--font-mono);
    font-size: var(--text-xs);
    color: var(--text);
  }
  .dest {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    font-size: var(--text-sm);
  }
  .dest-label {
    flex: none;
    font-weight: var(--weight-semibold);
    font-size: var(--text-md);
  }
  .dest-path {
    flex: 1;
    min-width: 0;
    display: inline-flex;
    align-items: center;
    gap: var(--space-1_5);
    padding: var(--space-1_5) var(--space-2);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface-2);
    color: var(--text-muted);
    font-family: var(--font-mono);
    font-size: var(--text-xs);
    overflow: hidden;
  }
  .dest-path bdi {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .small-btn {
    flex: none;
  }
  .progress {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    font-size: var(--text-sm);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius);
    background: var(--surface-2);
  }
  .line {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-family: var(--font-mono);
  }
  .err {
    display: flex;
    flex-direction: column;
    gap: var(--space-1_5);
    font-size: var(--text-sm);
  }
  .err p {
    margin: 0;
    color: var(--danger);
    line-height: 1.45;
  }
  .err pre {
    margin: 0;
    max-height: 180px;
    overflow: auto;
    padding: var(--space-2) var(--space-3);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    font-family: var(--font-mono);
    font-size: var(--text-xs);
    white-space: pre-wrap;
    word-break: break-word;
    user-select: text;
    -webkit-user-select: text;
  }
  .err .link {
    align-self: flex-start;
  }
  .foot {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
  }
</style>
