<script lang="ts">
  // Android has no Git credential manager: sign-ins (user name + access
  // token per server) are stored in the app's private folder and used for
  // clone, pull and push. The token never comes back to the UI.
  // GitHub also works without making a token by hand: the app shows a code,
  // the user confirms it on github.com (src-tauri/src/core/github.rs).
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import Copy from "@lucide/svelte/icons/copy";
  import Modal from "./Modal.svelte";
  import { onDestroy, onMount } from "svelte";
  import { api, copyText, openUrl, toAppError } from "../lib/api";
  import { ui } from "../lib/commands.svelte";
  import { platform } from "../lib/platform.svelte";
  import { toast, toastError } from "../lib/toasts.svelte";
  import type { GitLogin, GithubUserCode } from "../lib/types";

  let logins: GitLogin[] = $state([]);
  let host = $state("github.com");
  let username = $state("");
  let token = $state("");
  let saving = $state(false);

  const HELP: Record<string, { user: string; token: string; url?: string }> = {
    "github.com": { user: "Your GitHub user name", token: "A personal access token with access to the repository's contents", url: "https://github.com/settings/personal-access-tokens/new" },
    "gitlab.com": { user: "Your GitLab user name", token: "A personal access token with read_repository and write_repository", url: "https://gitlab.com/-/user_settings/personal_access_tokens" },
    "git.overleaf.com": { user: "git", token: "Your Overleaf Git authentication token (Account settings → Git integration)", url: "https://www.overleaf.com/user/settings" },
    "codeberg.org": { user: "Your Codeberg user name", token: "An access token with repository read/write", url: "https://codeberg.org/user/settings/applications" },
  };
  const help = $derived(HELP[host.trim().toLowerCase()] ?? { user: "Your user name on the server", token: "An access token (or password, if the server still allows it)" });

  async function load() {
    try {
      logins = await api.gitLogins();
    } catch (e) {
      toastError(toAppError(e));
    }
  }
  onMount(load);

  $effect(() => {
    if (host.trim().toLowerCase() === "git.overleaf.com" && !username) username = "git";
  });

  async function save(e: SubmitEvent) {
    e.preventDefault();
    saving = true;
    try {
      const l = await api.gitSaveLogin(host, username, token);
      token = "";
      toast({ kind: "success", source: "Git", title: `Signed in to ${l.host}`, body: `as ${l.username}` });
      await load();
    } catch (err) {
      toastError(toAppError(err));
    } finally {
      saving = false;
    }
  }

  // Sign in with GitHub. `attempt` tells a canceled wait from the current one.
  let github: "idle" | "starting" | GithubUserCode = $state("idle");
  let copied = $state(false);
  let attempt = 0;

  async function githubSignIn() {
    const mine = ++attempt;
    github = "starting";
    copied = false;
    try {
      const code = await api.githubSignInStart();
      if (mine !== attempt) return;
      github = code;
      const l = await api.githubSignInWait();
      if (mine !== attempt) return;
      toast({ kind: "success", source: "Git", title: `Signed in to ${l.host}`, body: `as ${l.username}` });
      await load();
    } catch (err) {
      if (mine === attempt) toastError(toAppError(err));
    } finally {
      if (mine === attempt) github = "idle";
    }
  }

  function cancelGithub() {
    if (github === "idle") return;
    attempt++;
    github = "idle";
    api.githubSignInCancel().catch(() => {});
  }
  onDestroy(cancelGithub);

  /** One tap: the code is on the clipboard, GitHub's page opens to paste it. */
  async function openGithub(code: GithubUserCode) {
    copied = await copyText(code.userCode);
    openUrl(code.verificationUri);
  }

  async function remove(l: GitLogin) {
    try {
      await api.gitRemoveLogin(l.host);
      await load();
    } catch (err) {
      toastError(toAppError(err));
    }
  }
</script>

<Modal title="Git sign-ins" width={520} onClose={() => (ui.gitAccounts = false)}>
  <div class="body">
    {#if logins.length > 0}
      <ul>
        {#each logins as l (l.host)}
          <li>
            <KeyRound size={16} />
            <span class="h"><b>{l.host}</b><span class="muted">{l.username}</span></span>
            <button class="icon-btn" aria-label="Sign out of {l.host}" title="Sign out" onclick={() => remove(l)}><Trash2 size={16} /></button>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="muted small">No sign-ins yet. Public repositories can be cloned without one; pushing needs one.</p>
    {/if}

    {#if platform.githubSignIn}
      <section class="github">
        {#if typeof github === "object"}
          {@const code = github}
          <p class="small">Enter this code on GitHub to let KernTeX read and write your repositories:</p>
          <output class="code" aria-label="Code for GitHub">{code.userCode}</output>
          <div class="foot">
            <button type="button" class="btn" onclick={cancelGithub}>Cancel</button>
            <button type="button" class="btn primary" onclick={() => openGithub(code)}><Copy size={14} /> Copy code and open GitHub</button>
          </div>
          <p class="muted small waiting" role="status">
            <span class="spinner"></span>
            {copied ? "Code copied. Paste it on GitHub, confirm, then come back here." : "Waiting for you to confirm on GitHub…"}
          </p>
        {:else}
          <button type="button" class="btn primary wide" disabled={github === "starting"} onclick={githubSignIn}>
            {#if github === "starting"}<span class="spinner"></span>{:else}<KeyRound size={15} />{/if} Sign in with GitHub
          </button>
          <p class="muted small">No access token needed: you confirm a code on github.com.</p>
        {/if}
      </section>
    {/if}

    <form onsubmit={save}>
      <h3>{platform.githubSignIn ? "Or add a sign-in with an access token" : "Add a sign-in"}</h3>
      <label>
        <span>Server</span>
        <input class="input" bind:value={host} list="git-hosts" autocapitalize="off" spellcheck="false" required />
        <datalist id="git-hosts">
          {#each Object.keys(HELP) as h}<option value={h}></option>{/each}
        </datalist>
      </label>
      <label>
        <span>User name</span>
        <input class="input" bind:value={username} placeholder={help.user} autocapitalize="off" autocomplete="username" spellcheck="false" required />
      </label>
      <label>
        <span>Access token</span>
        <input class="input" type="password" bind:value={token} placeholder={help.token} autocomplete="off" required />
      </label>
      <p class="muted small">
        {help.token}.
        {#if help.url}{@const u = help.url}<button type="button" class="link" onclick={() => openUrl(u)}>Create one <ExternalLink size={12} /></button>{/if}
        Stored only on this device, in KernTeX's private storage.
      </p>
      <div class="foot">
        <button type="submit" class="btn primary" disabled={saving || !host.trim() || !username.trim() || !token.trim()}>
          {#if saving}<span class="spinner"></span>{/if} Save sign-in
        </button>
      </div>
    </form>
  </div>
</Modal>

<style>
  .body {
    padding: 8px 20px 18px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: 10px;
  }
  li {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 10px;
    border-bottom: 1px solid var(--border);
  }
  li:last-child {
    border-bottom: none;
  }
  .h {
    flex: 1;
    display: flex;
    flex-direction: column;
  }
  form {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  h3 {
    margin: 0;
    font-size: 13px;
  }
  label {
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 12.5px;
    font-weight: 600;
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
    cursor: pointer;
  }
  .foot {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    flex-wrap: wrap;
  }
  .github {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding-bottom: 14px;
    border-bottom: 1px solid var(--border);
  }
  .wide {
    justify-content: center;
  }
  .code {
    align-self: center;
    padding: 8px 16px;
    border: 1px solid var(--border);
    border-radius: 10px;
    font-family: var(--font-mono);
    font-size: 24px;
    font-weight: 600;
    letter-spacing: 0.12em;
    user-select: all;
    -webkit-user-select: all;
  }
  .waiting {
    display: flex;
    align-items: center;
    gap: 8px;
  }
</style>
