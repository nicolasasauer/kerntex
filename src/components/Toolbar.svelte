<script lang="ts">
  import Play from "@lucide/svelte/icons/play";
  import Square from "@lucide/svelte/icons/square";
  import PanelLeft from "@lucide/svelte/icons/panel-left";
  import PanelRight from "@lucide/svelte/icons/panel-right";
  import Search from "@lucide/svelte/icons/search";
  import Settings from "@lucide/svelte/icons/settings";
  import Sun from "@lucide/svelte/icons/sun";
  import Moon from "@lucide/svelte/icons/moon";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import CircleX from "@lucide/svelte/icons/circle-x";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import Download from "@lucide/svelte/icons/download";
  import Bot from "@lucide/svelte/icons/bot";
  import FileMenu from "./FileMenu.svelte";
  import { menuBarShown } from "../lib/menu.svelte";
  import Share2 from "@lucide/svelte/icons/share-2";
  import EllipsisVertical from "@lucide/svelte/icons/ellipsis-vertical";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import { platform, isCompact } from "../lib/platform.svelte";
  import { mcp, agentName } from "../lib/mcp.svelte";
  import { ws } from "../lib/workspace.svelte";
  import { settings, effectiveTheme } from "../lib/settings.svelte";
  import { ui, fmt, modKey, isMac } from "../lib/commands.svelte";
  import { downloadSummary } from "../lib/downloads";

  // Elapsed time ticks while compiling.
  let now = $state(performance.now());
  $effect(() => {
    if (ws.status.state !== "running") return;
    now = performance.now();
    const t = setInterval(() => (now = performance.now()), 100);
    return () => clearInterval(t);
  });

  const counts = $derived({
    errors: ws.diagnostics.filter((d) => d.severity === "error").length,
    warnings: ws.diagnostics.filter((d) => d.severity === "warning").length,
  });

  /** No new file for this long while downloading: reassure that it isn't stuck. */
  const STALL_MS = 30_000;

  /** Downloading right now (the stage), and everything downloaded so far in this build. */
  const downloading = $derived(ws.status.state === "running" && ws.status.stage.startsWith("Downloading packages"));
  const downloads = $derived(ws.status.state === "running" ? ws.status.downloads : null);

  function secs(ms: number) {
    return ms < 10000 ? (ms / 1000).toFixed(1) + " s" : Math.round(ms / 1000) + " s";
  }

  /**
   * What screen readers hear when a build ends (a polite live region that is
   * always in the page, so the change is announced). Empty while compiling, so
   * every result is a change, even the same one twice.
   */
  const announcement = $derived.by(() => {
    if (ws.status.state !== "done") return "";
    const r = ws.status.result;
    if (r.canceled) return "Compiling stopped";
    const plural = (n: number, w: string) => `${n} ${w}${n === 1 ? "" : "s"}`;
    if (counts.errors > 0) return `Compile failed: ${plural(counts.errors, "error")}${counts.warnings ? `, ${plural(counts.warnings, "warning")}` : ""}. ${fmt("Mod+J")} shows the problems.`;
    if (counts.warnings > 0) return `Compiled with ${plural(counts.warnings, "warning")}. ${fmt("Mod+J")} shows the problems.`;
    return "Compiled";
  });

  function toggleTheme() {
    settings.theme = effectiveTheme() === "dark" ? "light" : "dark";
  }
</script>

<header class="toolbar" class:compact={isCompact()} class:mobile={platform.mobile}>
  <div class="sr-only" role="status" aria-live="polite" data-testid="compile-announcement">{announcement}</div>
  <div class="left">
    <button
      class="brand"
      title={ws.project ? "Start screen (closes the project)" : "KernTeX"}
      aria-label="Start screen"
      disabled={!ws.project}
      onclick={() => ws.closeProject()}
    >
      {#if platform.mobile && ws.project}
      <ArrowLeft size={20} />
      {:else}
      <svg viewBox="0 0 512 512" width="22" height="22" aria-hidden="true">
        <rect width="512" height="512" rx="112" fill="#1f2a5c"/>
  <g transform="translate(0 6)"><g fill="#fbf7ef"><path transform="translate(64.85 312) scale(0.30000 -0.30000)" d="M852 0V47H823C770 47 767 51 755 67L485 421L725 621C747 639 789 639 819 639H836V686C796 683 739 683 734 683C696 683 624 683 588 686V639C601 639 621 639 646 634C662 630 650 631 659 628L289 319V639H397V686C359 683 261 683 218 683C175 683 77 683 39 686V639H147V47H39V0C77 3 175 3 218 3C261 3 359 3 397 0V47H289V257L389 340L595 69C600 63 600 61 603 55C585 47 565 47 530 47V0C571 3 661 3 706 3C746 3 815 3 852 0Z"/></g><g fill="#ffc94d"><path transform="translate(215.00 394) scale(0.30000 -0.30000)" d="M757 434 736 675H63L42 434H89C98 547 108 628 252 628H329V47H176V0C230 3 341 3 400 3C459 3 570 3 624 0V47H471V628H547C690 628 700 548 710 434Z"/></g></g>
      </svg>
      {/if}
    </button>
    {#if !isCompact() && !menuBarShown()}<FileMenu />{/if}
    {#if ws.project && !isCompact()}
      <button class="icon-btn" aria-pressed={settings.layout.treeOpen} title="Toggle file tree ({fmt('Mod+Shift+B')})" aria-label="Toggle file tree" onclick={() => (settings.layout.treeOpen = !settings.layout.treeOpen)}>
        <PanelLeft size={16} />
      </button>
    {/if}
    {#if ws.project}
      <div class="project" title="{ws.project.name}{ws.mainFile ? ` · ${ws.mainFile}` : ''} — {ws.project.root}">
        <span class="name">{ws.project.name}</span>
        {#if ws.mainFile}<span class="main muted">· {ws.mainFile}</span>{/if}
      </div>
    {:else}
      <span class="title">KernTeX</span>
    {/if}
  </div>

  <!-- Compile sits alone in the middle column, at a fixed width, so it never moves:
       not when it turns into Stop, not when the status next to it grows or shrinks.
       The status lives in its own slot at the start of the right column and truncates. -->
  <div class="center">
    {#if ws.project}
      {#if ws.status.state === "running"}
        <button class="btn danger compile" onclick={() => ws.cancelCompile()} title="Stop compiling (Esc)" aria-label="Stop compiling">
          <Square size={13} fill="currentColor" /> <span class="lbl">Stop</span>
        </button>
      {:else}
        <button class="btn primary compile" onclick={() => ws.compile()} title="Compile ({fmt('Mod+Enter')}, or save with {modKey}+S)" aria-label="Compile">
          <Play size={13} fill="currentColor" /> <span class="lbl">Compile</span>
        </button>
      {/if}
    {/if}
  </div>

  <div class="right">
    <div class="status-slot">
      {#if ws.project && ws.status.state === "running"}
        {@const stalled = ws.status.firstRun && now - ws.status.lastChangeAt > STALL_MS && !ws.status.stage.startsWith("Typesetting")}
        {@const stage = downloading ? (ws.status.firstRun ? "First run: downloading TeX packages" : "Downloading packages") : ws.status.stage}
        {@const detail = stalled ? "Still downloading — this only happens on the first compile" : ws.status.detail ?? (ws.status.firstRun && !ws.status.stage.startsWith("Typesetting") ? "this happens once" : null)}
        <div class="status running" title={[stage, downloads ? downloadSummary(downloads) : null, detail].filter(Boolean).join(" · ")}>
          <span class="glyph"><span class="spinner"></span></span>
          <span class="stage">{stage}</span>
          {#if downloads}
            <!-- Overall progress: files and size only grow; no engine reports a total, so no fake percentage. -->
            <span class="dl">{downloadSummary(downloads)}</span>
            <div
              class="dl-bar"
              role="progressbar"
              aria-label="Package downloads"
              aria-valuetext="{downloadSummary(downloads)} downloaded"
            ><div class="dl-run" class:paused={!downloading}></div></div>
          {/if}
          {#if detail}<span class="detail muted" class:stalled>{detail}</span>{/if}
          <span class="time muted">{secs(Math.max(0, now - ws.status.startedAt))}</span>
        </div>
      {:else if ws.project && ws.status.state === "done"}
        {@const r = ws.status.result}
        <button class="status" onclick={() => (isCompact() ? (ui.mobileView = "problems") : (settings.layout.problemsOpen = true))} title="Show problems ({fmt('Mod+J')})">
          {#if r.canceled}
            <span class="stage muted">Stopped</span>
          {:else}
            <span class="glyph">
              {#if counts.errors > 0}<CircleX size={14} color="var(--danger)" />{:else if counts.warnings > 0}<TriangleAlert size={14} color="var(--warning)" />{:else}<CircleCheck size={14} color="var(--success)" />{/if}
            </span>
            <span class="stage">
              {#if counts.errors > 0}{counts.errors} error{counts.errors === 1 ? "" : "s"}{:else if counts.warnings > 0}{counts.warnings} warning{counts.warnings === 1 ? "" : "s"}{:else}Compiled{/if}
            </span>
            <span class="muted eng">{r.engineLabel} · {secs(r.durationMs)}</span>
          {/if}
        </button>
      {/if}
    </div>

    <div class="actions">
      {#if mcp.clients.length > 0 && !platform.mobile}
        <button class="agent" onclick={() => (mcp.dialog = true)} title="An AI assistant is connected to KernTeX — click to see what it did or to disconnect it">
          <Bot size={14} /> <span>{agentName()}</span>
        </button>
      {/if}
      {#if ws.project && platform.mobile}
        <button class="icon-btn" title="Share PDF" aria-label="Share PDF" onclick={() => ws.exportToDevice("pdf", "share")}><Share2 size={18} /></button>
      {:else if ws.project}
        <button class="icon-btn" title="Export PDF" aria-label="Export PDF" onclick={() => ws.exportPdf()}><Download size={16} /></button>
      {/if}
      {#if isCompact()}
        <button class="icon-btn" title="All commands" aria-label="All commands" onclick={() => (ui.palette = true)}><EllipsisVertical size={20} /></button>
      {:else}
        <button class="palette-btn" onclick={() => (ui.palette = true)} title="Command palette ({fmt('Mod+K')})" aria-label="Commands {platform.mobile ? '' : fmt('Mod+K')}" aria-keyshortcuts={isMac ? "Meta+K" : "Control+K"}>
          <Search size={14} /> <span class="palette-lbl">Commands</span> {#if !platform.mobile}<kbd>{fmt("Mod+K")}</kbd>{/if}
        </button>
      {/if}
      {#if !isCompact()}
        <span class="divider" aria-hidden="true"></span>
        <button class="icon-btn" title="Switch to {effectiveTheme() === 'dark' ? 'light' : 'dark'} mode" aria-label="Toggle theme" onclick={toggleTheme}>
          {#if effectiveTheme() === "dark"}<Sun size={16} />{:else}<Moon size={16} />{/if}
        </button>
        {#if mcp.clients.length === 0 && !platform.mobile}
          <button class="icon-btn" title="AI assistants — let Claude, Cursor or VS Code work on your document" aria-label="AI assistants" onclick={() => (mcp.dialog = true)}><Bot size={16} /></button>
        {/if}
        <button class="icon-btn" title="Settings ({fmt('Mod+,')})" aria-label="Settings" onclick={() => (ui.settings = true)}><Settings size={16} /></button>
      {/if}
      {#if ws.project && !isCompact()}
        <button class="icon-btn" aria-pressed={settings.layout.pdfOpen} title="Toggle PDF preview ({fmt('Mod+Shift+P')})" aria-label="Toggle PDF preview" onclick={() => (settings.layout.pdfOpen = !settings.layout.pdfOpen)}>
          <PanelRight size={16} />
        </button>
      {/if}
    </div>
  </div>
</header>

<style>
  .toolbar {
    flex: none;
    display: grid;
    /* Equal side columns keep Compile exactly centred whatever the sides hold. */
    grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
    align-items: center;
    gap: var(--space-3);
    height: var(--toolbar-h);
    padding: 0 var(--space-2);
    background: var(--surface);
    border-bottom: 1px solid var(--border);
  }
  .left,
  .right,
  .actions {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    min-width: 0;
  }
  .center {
    display: flex;
    justify-content: center;
  }
  .right {
    gap: var(--space-2);
  }
  .actions {
    flex: none;
    margin-left: auto;
  }
  .divider {
    width: 1px;
    height: 18px;
    margin: 0 var(--space-1);
    background: var(--border);
  }
  .brand {
    display: grid;
    place-items: center;
    flex: none;
    width: var(--control-h);
    height: var(--control-h);
    padding: 0;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    cursor: pointer;
    transition: background var(--dur-fast) var(--ease);
  }
  .brand:disabled {
    cursor: default;
  }
  .brand:not(:disabled):hover {
    background: var(--hover);
  }
  .brand:not(:disabled):active {
    background: var(--pressed);
  }
  .title {
    font-weight: var(--weight-semibold);
  }
  .project {
    display: flex;
    gap: var(--space-1_5);
    min-width: 0;
    margin-left: var(--space-1);
    white-space: nowrap;
  }
  .project .name {
    font-weight: var(--weight-semibold);
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .project .main {
    flex: none;
    max-width: 40%;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  /* Same box for Compile and Stop. */
  .compile {
    width: 104px;
    padding: 0;
  }
  /* The status slot: takes the free room of the right column, never more.
     Its contents truncate (stage and detail first), the numbers stay. */
  .status-slot {
    flex: 1 1 auto;
    min-width: 0;
    display: flex;
    overflow: hidden; /* never runs under the icons, however long the text */
  }
  .status {
    position: relative;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
    max-width: 100%;
    min-height: var(--control-h); /* grows with the system font size (Android) */
    padding: 0 var(--space-2);
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text);
    white-space: nowrap;
    cursor: pointer;
    transition: background var(--dur-fast) var(--ease);
  }
  button.status:focus-visible {
    outline-offset: -2px;
  }
  button.status:hover {
    background: var(--hover);
  }
  button.status:active {
    background: var(--pressed);
  }
  .status.running {
    cursor: default;
  }
  .glyph {
    flex: none;
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
  }
  .glyph :global(.spinner) {
    margin: 0;
  }
  /* What gives way when room is short: the detail first, then the download
     count, the stage last. The glyph and the time always stay. */
  .stage {
    flex: 0 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    font-weight: var(--weight-medium);
  }
  /* The detail (engine, file name, "this happens once") is in the tooltip; inline only
     where there is room for it, so it never shows as a one-letter stub. */
  .detail:not(.stalled) {
    display: none;
  }
  @media (min-width: 1600px) {
    .detail:not(.stalled) {
      display: inline;
    }
  }
  .detail {
    flex: 0 100 auto; /* gives way first */
    min-width: 0;
    max-width: 260px;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .eng,
  .dl,
  .time {
    flex: none;
    font-variant-numeric: tabular-nums;
  }
  .dl {
    flex: 0 20 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--text-muted);
  }
  /* 9.9 s → 10 s doesn't change the width. */
  .time {
    min-width: 4.5ch;
    text-align: right;
  }
  /* Indeterminate: a slow, steady sweep along the bottom edge of the status. */
  .dl-bar {
    position: absolute;
    left: var(--space-2);
    right: var(--space-2);
    bottom: 0;
    height: 2px;
    border-radius: 1px;
    background: var(--accent-soft);
    overflow: hidden;
    animation: fade-in var(--dur) var(--ease);
  }
  .dl-run {
    width: 30%;
    height: 100%;
    border-radius: 1px;
    background: var(--accent);
    animation: dl-sweep 1.6s ease-in-out infinite;
    transition: opacity var(--dur) var(--ease);
  }
  /* Typesetting between downloads: keep the count, calm the bar. */
  .dl-run.paused {
    opacity: 0.35;
  }
  @keyframes dl-sweep {
    from {
      transform: translateX(-100%);
    }
    to {
      transform: translateX(340%);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .dl-run {
      width: 100%;
      animation: none;
      opacity: 0.6;
    }
  }
  .palette-btn {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-height: var(--control-h);
    padding: 0 var(--space-1) 0 var(--space-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--surface-2);
    color: var(--text-muted);
    cursor: pointer;
    transition: border-color var(--dur-fast) var(--ease), color var(--dur-fast) var(--ease), background var(--dur-fast) var(--ease);
  }
  .palette-btn:hover {
    border-color: var(--border-strong);
    color: var(--text);
  }
  .palette-btn:active {
    background: var(--pressed);
  }
  .agent {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1_5);
    height: var(--control-h);
    max-width: 200px;
    padding: 0 var(--space-2);
    border: 1px solid var(--success);
    border-radius: var(--radius-full);
    background: var(--success-soft);
    color: var(--success-text);
    font: inherit;
    font-size: var(--text-sm);
    font-weight: var(--weight-semibold);
    cursor: pointer;
    transition: background var(--dur-fast) var(--ease);
  }
  .agent span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .agent:hover {
    background: var(--hover);
  }
  .agent:active {
    background: var(--pressed);
  }
  /* Medium windows: the palette button shrinks to its icon and shortcut, so the status has room. */
  @media (max-width: 1440px) {
    .palette-lbl {
      display: none;
    }
  }
  @media (max-width: 1100px) {
    .project .main {
      display: none;
    }
  }
  /* Narrow windows: the left column gets a fixed width instead of half the room,
     so the status has space; Compile still never moves while building.
     The status keeps its glyph, stage and time; the palette and the agent become icons. */
  @media (max-width: 900px) {
    .toolbar:not(.compact) {
      grid-template-columns: minmax(0, 200px) auto minmax(0, 1fr);
    }
    .eng,
    .detail,
    .dl,
    .palette-btn kbd,
    .agent span,
    .divider {
      display: none;
    }
    .palette-btn {
      width: var(--control-h);
      padding: 0;
      justify-content: center;
      border-color: transparent;
      background: transparent;
    }
    .palette-btn:hover {
      background: var(--hover);
    }
    .agent {
      width: var(--control-h);
      padding: 0;
      justify-content: center;
    }
    .compile {
      width: 92px;
    }
  }
  /* Phone: name on the left, compile in the middle, few icons on the right. */
  .toolbar.compact {
    grid-template-columns: minmax(0, 1fr) auto auto;
    gap: var(--space-1_5);
    height: 52px;
    padding: 0 var(--space-1_5);
  }
  .toolbar.compact .right {
    gap: var(--space-1);
  }
  .toolbar.compact .status-slot {
    flex: 0 1 auto;
    max-width: 34vw;
  }
  .toolbar.compact .status {
    padding: 0 var(--space-1);
    gap: var(--space-1);
  }
  .toolbar.compact .stage {
    font-size: var(--text-sm);
  }
  .toolbar.compact .eng,
  .toolbar.compact .detail,
  .toolbar.compact .dl,
  .toolbar.compact .time {
    display: none;
  }
  .toolbar.compact .compile {
    width: 44px;
    height: 38px;
  }
  .toolbar.compact .lbl,
  .toolbar.compact .project .main {
    display: none;
  }
  .toolbar.compact .brand {
    width: 40px;
    height: 40px;
  }
  .toolbar.mobile .icon-btn {
    width: 40px;
    height: 40px;
  }
</style>
