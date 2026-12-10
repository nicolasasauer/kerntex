<script lang="ts">
  // Git asks for a sign-in that no credential helper could give
  // (GIT_ASKPASS, see src-tauri/src/core/askpass.rs). The answer goes
  // straight back to Git; KernTeX doesn't store it.
  import Modal from "./Modal.svelte";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import Eye from "@lucide/svelte/icons/eye";
  import EyeOff from "@lucide/svelte/icons/eye-off";
  import { untrack } from "svelte";
  import { openUrl } from "../lib/api";
  import { git } from "../lib/git.svelte";
  import type { GitPrompt } from "../lib/types";

  let { prompt }: { prompt: GitPrompt } = $props();

  const p = untrack(() => prompt);
  const host = p.host ?? "the remote";
  const secret = p.kind !== "username";
  // Overleaf always wants "git" as the username: fill it in.
  let value = $state(p.kind === "username" ? (p.help?.username ?? "") : "");
  let show = $state(false);
  // A configured helper saves by default (that's how Git behaves anyway);
  // setting one up, or a plain-text store, needs an explicit yes.
  let remember = $state(!!p.remember?.configured && !p.remember.plainText);

  const title = p.kind === "other" ? "Git needs an answer" : `Sign in to ${host}`;
  const label = p.kind === "username" ? "Username" : p.kind === "password" ? "Password or access token" : p.text;

  function submit(e: SubmitEvent) {
    e.preventDefault();
    git.answerPrompt({ value, remember: secret && remember });
  }
</script>

<Modal {title} onClose={() => git.answerPrompt(null)} width={460}>
  <form class="body" onsubmit={submit}>
    <p class="lead">
      <KeyRound size={16} />
      <span>
        {#if p.kind === "username"}
          Git needs your username for <b>{p.url ?? host}</b>.
        {:else if p.kind === "password"}
          Git needs the password or access token {#if p.username}for <b>{p.username}</b>{" "}{/if}on <b>{p.url ?? host}</b>.
        {:else}
          Git asks:
        {/if}
      </span>
    </p>
    {#if p.help}
      <p class="muted hint">{p.help.hint}</p>
    {/if}
    <label class="field">
      <span>{label}</span>
      <span class="row">
        <input class="input" type={secret && !show ? "password" : "text"} bind:value autocomplete="off" autocapitalize="off" spellcheck="false" />
        {#if secret}
          <button type="button" class="icon-btn" title={show ? "Hide" : "Show"} aria-label={show ? "Hide" : "Show"} onclick={() => (show = !show)}>
            {#if show}<EyeOff size={14} />{:else}<Eye size={14} />{/if}
          </button>
        {/if}
      </span>
    </label>
    {#if p.help}
      <button type="button" class="link" onclick={() => openUrl(p.help!.url)}><ExternalLink size={13} /> {p.help.label}</button>
    {/if}
    {#if secret}
      {#if p.remember}
        <label class="check">
          <input type="checkbox" bind:checked={remember} />
          <span>
            Remember in {p.remember.label}
            {#if !p.remember.configured}<span class="muted">(sets it up as Git's credential helper)</span>{/if}
          </span>
        </label>
        {#if p.remember.plainText}
          <p class="warn">Your Git setup saves sign-ins unencrypted in a file. Leave this off to keep the token out of it.</p>
        {/if}
      {:else}
        <p class="muted small">No secure credential store is set up for Git, so you'll be asked again next time.</p>
      {/if}
    {/if}
    <div class="actions">
      <button type="button" class="btn" onclick={() => git.answerPrompt(null)}>Cancel</button>
      <button type="submit" class="btn primary" disabled={!value}>Continue</button>
    </div>
  </form>
</Modal>

<style>
  .body {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-1) var(--space-5) var(--space-4);
    font-size: var(--text-md);
  }
  .lead {
    display: flex;
    gap: var(--space-2);
    align-items: flex-start;
    margin: 0;
    line-height: 1.45;
    word-break: break-word;
  }
  .lead :global(svg) {
    flex: none;
    margin-top: var(--space-0_5);
    color: var(--accent);
  }
  .hint,
  .small,
  .warn {
    margin: 0;
    font-size: var(--text-sm);
    line-height: 1.45;
  }
  .warn {
    color: var(--warning);
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }
  .row {
    display: flex;
    gap: var(--space-1_5);
    align-items: center;
  }
  .row .input {
    flex: 1;
  }
  .link {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    align-self: flex-start;
    border: none;
    background: none;
    padding: 0;
    color: var(--accent);
    cursor: pointer;
    font: inherit;
  }
  .link:hover {
    text-decoration: underline;
  }
  .check {
    display: flex;
    gap: var(--space-2);
    align-items: flex-start;
    cursor: pointer;
  }
  .check input {
    margin-top: var(--space-0_5);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
    margin-top: var(--space-1);
  }
</style>
