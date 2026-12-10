<script lang="ts">
  import { radioKeys } from "../lib/radioKeys";
  import Modal from "./Modal.svelte";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import { ui } from "../lib/commands.svelte";
  import { ws } from "../lib/workspace.svelte";
  import { settings } from "../lib/settings.svelte";
  import { pickFolder } from "../lib/api";
  import { platform } from "../lib/platform.svelte";
  import type { Template } from "../lib/types";

  type Format = "latex" | "typst";
  const TEMPLATES: Record<Format, { id: Template; name: string; desc: string }[]> = {
    latex: [
      { id: "article", name: "Article", desc: "Paper or short report with abstract" },
      { id: "report", name: "Thesis / report", desc: "Chapters, table of contents" },
      { id: "beamer", name: "Presentation", desc: "Beamer slides" },
      { id: "letter", name: "Letter", desc: "Formal letter" },
      { id: "blank", name: "Blank", desc: "Just the essentials" },
    ],
    typst: [
      { id: "typstArticle", name: "Article", desc: "Paper or short report with abstract" },
      { id: "typstReport", name: "Thesis / report", desc: "Chapters, table of contents" },
      { id: "typstSlides", name: "Presentation", desc: "16:9 slides" },
      { id: "typstLetter", name: "Letter", desc: "Formal letter" },
      { id: "typstBlank", name: "Blank", desc: "Just the essentials" },
    ],
  };

  let format: Format = $state("latex");
  let template: Template = $state("article");
  const templates = $derived(TEMPLATES[format]);

  function setFormat(f: Format) {
    if (f === format) return;
    // Keep the same kind of document when switching format.
    const i = TEMPLATES[format].findIndex((t) => t.id === template);
    format = f;
    template = TEMPLATES[f][Math.max(0, i)].id;
  }
  let name = $state("My document");
  // Android: projects always live in the app's projects folder.
  // Desktop without a recent project: ask, rather than guess a folder.
  let parent = $state(platform.mobile || settings.recent[0] ? ws.defaultProjectsDir() : "");
  let creating = $state(false);

  async function choose() {
    const dir = await pickFolder("Where should the project folder be created?");
    if (dir) parent = dir;
  }

  async function create() {
    if (!parent) {
      await choose();
      if (!parent) return;
    }
    creating = true;
    const ok = await ws.createProject(parent, name, template);
    creating = false;
    if (ok) ui.newProject = false;
  }
</script>

<Modal title="New project" width={560} onClose={() => (ui.newProject = false)}>
  <form class="body" onsubmit={(e) => { e.preventDefault(); create(); }}>
    <div class="format" role="radiogroup" aria-label="Document format" tabindex="-1" onkeydown={radioKeys}>
      <button type="button" role="radio" aria-checked={format === "latex"} tabindex={format === "latex" ? 0 : -1} class:on={format === "latex"} onclick={() => setFormat("latex")}>
        <b>LaTeX</b><small>The classic. Works with Overleaf, journals and arXiv.</small>
      </button>
      <button type="button" role="radio" aria-checked={format === "typst"} tabindex={format === "typst" ? 0 : -1} class:on={format === "typst"} onclick={() => setFormat("typst")}>
        <b>Typst</b><small>Modern and simpler, compiles instantly.</small>
      </button>
    </div>
    <div class="grid" role="radiogroup" aria-label="Template" tabindex="-1" onkeydown={radioKeys}>
      {#each templates as t}
        <button type="button" role="radio" aria-checked={template === t.id} tabindex={template === t.id ? 0 : -1} class="tpl" class:on={template === t.id} onclick={() => (template = t.id)}>
          <b>{t.name}</b>
          <small>{t.desc}</small>
        </button>
      {/each}
    </div>
    <label>
      <span>Project name</span>
      <input class="input" bind:value={name} required spellcheck="false" />
    </label>
    {#if !platform.mobile}
    <div class="loc">
      <span>Location</span>
      <div class="pick">
        <span class="path" title={parent}>{parent || "Choose a folder…"}{#if parent}<span class="muted">/{name}</span>{/if}</span>
        <button type="button" class="btn" onclick={choose}><FolderOpen size={14} /> Choose…</button>
      </div>
    </div>
    {/if}
    <div class="foot">
      <button type="button" class="btn ghost" onclick={() => (ui.newProject = false)}>Cancel</button>
      <button type="submit" class="btn primary" disabled={creating || !name.trim()}>
        {#if creating}<span class="spinner"></span>{/if} Create project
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
  .format {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--space-0_5);
    padding: var(--space-1);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface-2);
  }
  .format button {
    display: flex;
    flex-direction: column;
    gap: var(--space-0_5);
    padding: var(--space-2) var(--space-3);
    border: none;
    border-radius: var(--radius);
    background: transparent;
    text-align: left;
    cursor: pointer;
    color: var(--text-muted);
    transition: background var(--dur) var(--ease);
  }
  .format button:active {
    background: var(--pressed);
  }
  .format button.on {
    background: var(--surface-raised);
    color: var(--text);
    box-shadow: var(--shadow-sm);
  }
  .format small {
    font-size: var(--text-sm);
    color: var(--text-muted);
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: var(--space-2);
  }
  .tpl {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    padding: var(--space-3) var(--space-3);
    text-align: left;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
    cursor: pointer;
    transition: border-color var(--dur) var(--ease);
  }
  .tpl:hover {
    border-color: var(--border-strong);
  }
  .tpl:active {
    background: var(--pressed);
  }
  .tpl.on {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }
  .tpl small {
    color: var(--text-muted);
  }
  label,
  .loc {
    display: flex;
    flex-direction: column;
    gap: var(--space-1_5);
  }
  label > span,
  .loc > span {
    font-weight: var(--weight-semibold);
    font-size: var(--text-sm);
  }
  .pick {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  .path {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    padding: var(--space-1_5) var(--space-3);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--surface-2);
    font-family: var(--font-mono);
    font-size: var(--text-sm);
  }
  .foot {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
    margin-top: var(--space-1);
  }
</style>
