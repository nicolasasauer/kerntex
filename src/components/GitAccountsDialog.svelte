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
  import { github } from "../lib/github.svelte";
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
      signedIn(l);
    } catch (err) {
      toastError(toAppError(err));
    } finally {
      saving = false;
    }
  }

  // Sign in with GitHub: the waiting lives in lib/github.svelte.ts, so it
  // goes on while this dialog is closed or the app is in the background.
  let copied = $state(false);

  /** One tap: the code is on the clipboard, GitHub's page opens with it. */
  async function openGithub(code: GithubUserCode) {
    copied = await copyText(code.userCode);
    openUrl(code.verificationUri);
  }

  // Opened because Git needed a sign-in (clone, pull, push): go on there once it exists.
  const wanted = ui.gitSignInFor;
  const wantsGithub = wanted?.host === "github.com" && platform.githubSignIn;
  let tokenForm = $state(!platform.githubSignIn || (wanted?.host != null && !wantsGithub));

  function signedIn(l: GitLogin) {
    if (!wanted || (wanted.host && wanted.host !== l.host)) return;
    ui.gitSignInFor = null;
    ui.gitAccounts = false;
    wanted.retry();
  }

  let seen = github.login;
  $effect(() => {
    const l = github.login;
    if (!l || l === seen) return;
    seen = l;
    void load();
    signedIn(l);
  });

  onMount(async () => {
    if (wanted?.host && !wantsGithub) host = wanted.host;
    await load();
    // Nothing saved for GitHub yet: get the code right away.
    if (wantsGithub && !github.code && !logins.some((l) => l.host === "github.com")) void github.start();
  });
  onDestroy(() => (ui.gitSignInFor = null));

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
    {#if wanted}
      <p class="small note" role="status">
        {#if wanted.host && logins.some((l) => l.host === wanted.host)}
          <b>{wanted.host}</b> didn't accept the saved sign-in. Sign in again, or check that the account may access the repository.
        {:else}
          {wanted.host ? `${wanted.host} needs` : "The server needs"} a sign-in for this repository. It continues by itself afterwards.
        {/if}
      </p>
    {/if}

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
    {:else if !wanted}
      <p class="muted small">No sign-ins yet. Public repositories can be cloned without one; pushing needs one.</p>
    {/if}

    {#if platform.githubSignIn}
      <section class="github">
        {#if github.code}
          {@const code = github.code}
          <p class="small">Confirm this code on GitHub to let KernTeX read and write your repositories:</p>
          <output class="code" aria-label="Code for GitHub">{code.userCode}</output>
          <div class="foot">
            <button type="button" class="btn" onclick={() => github.cancel()}>Cancel</button>
            <button type="button" class="btn primary" onclick={() => openGithub(code)}><Copy size={14} /> Copy code and open GitHub</button>
          </div>
          <p class="muted small waiting" role="status">
            <span class="spinner"></span>
            {#if github.offline}
              Can't reach GitHub right now. Trying again…
            {:else if copied}
              Code copied. Confirm it on GitHub, then come back here.
            {:else}
              Waiting for you to confirm on GitHub…
            {/if}
          </p>
        {:else}
          {#if github.error}
            <p class="small err" role="alert">
              <b>{github.error.title}.</b>
              {github.error.hint ?? ""}
              {#if github.error.detail}<span class="muted">({github.error.detail})</span>{/if}
            </p>
          {/if}
          <button type="button" class="btn primary wide" disabled={github.starting} onclick={() => ((copied = false), github.start())}>
            {#if github.starting}<span class="spinner"></span>{:else}<KeyRound size={14} />{/if} Sign in with GitHub
          </button>
          <p class="muted small">No access token needed: you confirm a code on github.com.</p>
        {/if}
      </section>
      {#if !tokenForm}
        <button type="button" class="link other" onclick={() => (tokenForm = true)}>Use an access token instead (also for GitLab, Overleaf and other servers)</button>
      {/if}
    {/if}

    {#if tokenForm}
      <form onsubmit={save}>
        <h3>{platform.githubSignIn ? "Sign in with an access token" : "Add a sign-in"}</h3>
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
    {/if}
  </div>
</Modal>

<style>
  .body {
    padding: var(--space-2) var(--space-5) var(--space-4);
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  li {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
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
    gap: var(--space-2);
  }
  h3 {
    margin: 0;
    font-size: var(--text-md);
  }
  label {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    font-size: var(--text-sm);
    font-weight: var(--weight-semibold);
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
    cursor: pointer;
  }
  .foot {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
    flex-wrap: wrap;
  }
  .github {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }
  .note {
    padding: var(--space-2) var(--space-3);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface-raised);
  }
  .err {
    color: var(--danger);
  }
  .other {
    align-self: flex-start;
    font-size: var(--text-sm);
    text-align: left;
  }
  form {
    padding-top: var(--space-4);
    border-top: 1px solid var(--border);
  }
  .wide {
    justify-content: center;
  }
  .code {
    align-self: center;
    padding: var(--space-2) var(--space-4);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    font-family: var(--font-mono);
    font-size: var(--text-xl);
    font-weight: var(--weight-semibold);
    letter-spacing: 0.12em;
    user-select: all;
    -webkit-user-select: all;
  }
  .waiting {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
</style>
