<script lang="ts">
  // Android: get a project from GitHub, GitLab, Overleaf … into the app.
  import GitBranch from "@lucide/svelte/icons/git-branch";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import Modal from "./Modal.svelte";
  import { onMount } from "svelte";
  import { api, toAppError } from "../lib/api";
  import { needGitSignIn, ui } from "../lib/commands.svelte";
  import { ws } from "../lib/workspace.svelte";
  import { platform } from "../lib/platform.svelte";
  import { toastError, toast } from "../lib/toasts.svelte";
  import type { GitLogin } from "../lib/types";

  let url = $state("");
  let running = $state(false);
  let line = $state("");
  let logins: GitLogin[] = $state([]);
  let error: string | null = $state(null);

  const host = $derived(
    (() => {
      const m = url.trim().match(/^https?:\/\/(?:[^@/]+@)?([^/:]+)/i);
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
    running = true;
    line = "Connecting…";
    try {
      const root = await api.gitClone(url.trim());
      ui.clone = false;
      toast({ kind: "success", source: "Git", title: "Repository cloned", body: root.split("/").pop() ?? null });
      await ws.openProject(root);
    } catch (err) {
      const a = toAppError(err);
      if (/canceled/i.test(a.title)) error = null;
      // A private repository: sign in right here, then clone again.
      else if (a.code === "gitSignIn" && platform.managesGitLogins) needGitSignIn(host, () => void clone());
      else toastError(a);
    } finally {
      running = false;
    }
  }

  // Signed in from the dialog opened above: show it.
  $effect(() => {
    if (!ui.gitAccounts && platform.managesGitLogins) api.gitLogins().then((l) => (logins = l)).catch(() => {});
  });

  function close() {
    if (running) api.gitCancel().catch(() => {});
    ui.clone = false;
  }
</script>

<Modal title="Clone a Git repository" width={520} onClose={close}>
  <form
    class="body"
    onsubmit={(e) => {
      e.preventDefault();
      void clone();
    }}
  >
    <label>
      <span>Repository URL</span>
      <input
        class="input"
        bind:value={url}
        placeholder="https://github.com/you/thesis.git"
        inputmode="url"
        autocapitalize="off"
        autocomplete="off"
        spellcheck="false"
        required
        disabled={running}
      />
    </label>
    <p class="muted small">
      Works with GitHub, GitLab, Codeberg, Overleaf (<i>Menu → Git</i>) and any HTTPS Git server.
      {#if platform.managesGitLogins}
        {#if host && signedIn}
          Signed in to <b>{host}</b>.
        {:else}
          Private repository? <button type="button" class="link" onclick={() => (ui.gitAccounts = true)}><KeyRound size={13} /> Sign in{host ? ` to ${host}` : ""}</button> first.
        {/if}
      {/if}
    </p>
    {#if running}
      <div class="progress" role="status"><span class="spinner"></span><span class="line">{line}</span></div>
    {/if}
    {#if error}<p class="err">{error}</p>{/if}
    <div class="foot">
      <button type="button" class="btn ghost" onclick={close}>{running ? "Stop" : "Cancel"}</button>
      <button type="submit" class="btn primary" disabled={running || !url.trim()}>
        <GitBranch size={14} /> Clone
      </button>
    </div>
  </form>
</Modal>

<style>
  .body {
    padding: 8px 20px 18px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  label {
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-weight: 600;
    font-size: 13px;
  }
  .small {
    font-size: 12.5px;
    margin: 0;
    line-height: 1.5;
  }
  .link {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    border: none;
    background: none;
    padding: 0;
    color: var(--accent);
    font: inherit;
    font-weight: 600;
    cursor: pointer;
  }
  .progress {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12.5px;
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--surface-2);
  }
  .line {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-family: var(--font-mono);
  }
  .err {
    color: var(--danger);
    margin: 0;
  }
  .foot {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
