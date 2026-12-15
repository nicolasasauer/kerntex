<script lang="ts">
  import FilePlus from "@lucide/svelte/icons/file-plus";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import FileArchive from "@lucide/svelte/icons/file-archive";
  import FolderGit from "@lucide/svelte/icons/folder-git";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import X from "@lucide/svelte/icons/x";
  import Folder from "@lucide/svelte/icons/folder";
  import Bot from "@lucide/svelte/icons/bot";
  import { mcp } from "../lib/mcp.svelte";
  import { ws } from "../lib/workspace.svelte";
  import { settings, removeRecent } from "../lib/settings.svelte";
  import { ui, fmt } from "../lib/commands.svelte";
  import { openUrl } from "../lib/api";
  import { APP_VERSION, LINKS, reportProblemUrl } from "../lib/about";

  function ago(t: number) {
    const s = (Date.now() - t) / 1000;
    if (s < 60) return "just now";
    if (s < 3600) return `${Math.floor(s / 60)} min ago`;
    if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
    const d = Math.floor(s / 86400);
    return d === 1 ? "yesterday" : `${d} days ago`;
  }
</script>

<main class="start">
  <div class="inner">
    <header>
      <h1>KernTeX</h1>
      <p class="muted">Write LaTeX and Typst locally — with a live PDF, clear errors and nothing else to install.</p>
    </header>

    <div class="actions">
      <button class="action" onclick={() => (ui.newProject = true)}>
        <FilePlus size={22} />
        <span><b>New project</b><small>Blank, article, thesis, slides, letter</small></span>
        <kbd>{fmt("Mod+Shift+N")}</kbd>
      </button>
      <button class="action" onclick={() => ws.openFolderDialog()}>
        <FolderOpen size={22} />
        <span><b>Open folder</b><small>Any folder with .tex or .typ files</small></span>
        <kbd>{fmt("Mod+O")}</kbd>
      </button>
      <button class="action third" onclick={() => (ui.clone = true)}>
        <FolderGit size={22} />
        <span><b>Import from GitHub</b><small>Or any Git repository</small></span>
      </button>
      <button class="action third" onclick={() => ws.importZip()}>
        <FileArchive size={22} />
        <span><b>Import ZIP</b><small>e.g. from Overleaf</small></span>
      </button>
      <button class="action third" onclick={() => ws.openWelcome()}>
        <Sparkles size={22} />
        <span><b>Example project</b><small>A guided tour of LaTeX</small></span>
      </button>
    </div>

    <p class="typst-hint muted">
      New to LaTeX or curious about something simpler?
      <button onclick={() => ws.openWelcome(false, "typst")}>Take the Typst tour</button> — a modern alternative that compiles instantly.
    </p>

    <section class="recent">
      <h2>Recent projects</h2>
      {#if settings.recent.length === 0}
        <p class="muted empty">No projects yet. Create one, open a folder — or drag a folder or ZIP onto this window.</p>
      {:else}
        <ul>
          {#each settings.recent as r (r.root)}
            <li>
              <button class="recent-item" onclick={() => ws.openProject(r.root)} title={r.root}>
                <Folder size={16} />
                <span class="rname">{r.name}</span>
                <span class="rpath muted"><bdi>{r.root}</bdi></span>
                <span class="rtime muted">{ago(r.openedAt)}</span>
              </button>
              <button class="icon-btn remove" title="Remove from list (the folder is not touched)" aria-label="Remove {r.name} from recent projects" onclick={() => removeRecent(r.root)}>
                <X size={14} />
              </button>
            </li>
          {/each}
        </ul>
      {/if}
    </section>

    <p class="hint muted">Tip: drop a project folder or an Overleaf ZIP anywhere on this window. Press <kbd>{fmt("Mod+K")}</kbd> for all commands.</p>
    <p class="hint ai muted">
      <Bot size={14} />
      <span>Working with an AI assistant? Let Claude, Cursor or VS Code read, edit and compile your document —
        <button class="link" onclick={() => (mcp.dialog = true)}>connect one</button>.</span>
    </p>

    <footer class="foot muted">
      <span>KernTeX {APP_VERSION}</span>
      <span aria-hidden="true">·</span>
      <button onclick={() => (ui.about = true)}>About</button>
      <span aria-hidden="true">·</span>
      <button onclick={() => openUrl(LINKS.repo)}>GitHub</button>
      <span aria-hidden="true">·</span>
      <button onclick={() => openUrl(reportProblemUrl())}>Report a problem</button>
    </footer>
  </div>
</main>

<style>
  .start {
    flex: 1;
    overflow: auto;
    display: flex;
    justify-content: center;
    padding: 48px 24px;
  }
  .inner {
    width: 100%;
    max-width: 760px;
    animation: pop-in var(--dur-slow) var(--ease);
  }
  h1 {
    margin: 0;
    font-size: var(--text-2xl);
    letter-spacing: -0.02em;
  }
  header p {
    margin: var(--space-1_5) 0 var(--space-8);
    font-size: var(--text-lg);
  }
  /* Two wide tiles (with shortcuts), then three narrower ones. */
  .actions {
    display: grid;
    grid-template-columns: repeat(6, 1fr);
    gap: var(--space-2);
  }
  .action {
    grid-column: span 3;
  }
  .action.third {
    grid-column: span 2;
  }
  @media (max-width: 640px) {
    .action,
    .action.third {
      grid-column: 1 / -1;
    }
  }
  .action {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-4);
    text-align: left;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface);
    color: var(--accent);
    cursor: pointer;
    box-shadow: var(--shadow-sm);
    transition: border-color var(--dur) var(--ease), background var(--dur) var(--ease);
  }
  .action:hover {
    border-color: var(--accent);
    background: var(--surface-raised);
  }
  .action:active {
    background: var(--pressed);
  }
  .action span {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: var(--space-0_5);
    color: var(--text);
  }
  .action b {
    font-size: 14px;
  }
  .action small {
    color: var(--text-muted);
    font-size: var(--text-sm);
  }
  .typst-hint {
    margin: var(--space-4) var(--space-0_5) 0;
    font-size: var(--text-md);
  }
  .typst-hint button {
    border: none;
    background: none;
    padding: 0;
    color: var(--accent);
    cursor: pointer;
    font: inherit;
    font-weight: var(--weight-semibold);
  }
  .typst-hint button:hover {
    text-decoration: underline;
  }
  .recent {
    margin-top: 34px;
  }
  h2 {
    font-size: var(--text-sm);
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-muted);
    margin: 0 0 var(--space-2);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface);
    overflow: hidden;
  }
  li {
    display: flex;
    align-items: center;
    border-bottom: 1px solid var(--border);
  }
  li:last-child {
    border-bottom: none;
  }
  .recent-item {
    flex: 1;
    min-width: 0;
    display: grid;
    grid-template-columns: auto auto 1fr auto;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-3);
    border: none;
    background: transparent;
    text-align: left;
    cursor: pointer;
    color: var(--text-muted);
  }
  .recent-item:hover {
    background: var(--hover);
  }
  .recent-item:active {
    background: var(--pressed);
  }
  .rname {
    color: var(--text);
    font-weight: var(--weight-semibold);
  }
  .rpath {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    direction: rtl;
    text-align: left;
  }
  .remove {
    margin-right: var(--space-1_5);
    opacity: 0;
  }
  li:hover .remove,
  .remove:focus-visible {
    opacity: 1;
  }
  .empty {
    padding: var(--space-4);
    border: 1px dashed var(--border-strong);
    border-radius: var(--radius-lg);
    margin: 0;
  }
  .foot {
    display: flex;
    gap: var(--space-1);
    align-items: center;
    margin-top: var(--space-8);
    margin-left: calc(-1 * var(--space-1_5));
    font-size: var(--text-sm);
  }
  .foot button {
    height: var(--control-h-sm);
    border: none;
    border-radius: var(--radius-sm);
    background: none;
    padding: 0 var(--space-1_5);
    color: var(--text-muted);
    cursor: pointer;
    font: inherit;
  }
  .foot > span:first-child {
    padding-left: var(--space-1_5);
  }
  .foot button:active {
    background: var(--pressed);
  }
  .foot button:hover {
    color: var(--accent);
    text-decoration: underline;
  }
  .hint {
    margin-top: var(--space-6);
    font-size: var(--text-sm);
  }
  .hint.ai {
    margin-top: var(--space-1_5);
    display: flex;
    align-items: center;
    gap: var(--space-1_5);
  }
  .link {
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
  @media (max-width: 640px) {
    .actions {
      grid-template-columns: 1fr;
    }
  }
</style>
