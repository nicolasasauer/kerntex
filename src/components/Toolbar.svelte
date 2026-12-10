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
  import { ui, fmt, modKey } from "../lib/commands.svelte";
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

  function toggleTheme() {
    settings.theme = effectiveTheme() === "dark" ? "light" : "dark";
  }
</script>

<header class="toolbar" class:compact={isCompact()} class:mobile={platform.mobile}>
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
      <button class="icon-btn" class:on={settings.layout.treeOpen} title="Toggle file tree ({fmt('Mod+B')})" aria-label="Toggle file tree" onclick={() => (settings.layout.treeOpen = !settings.layout.treeOpen)}>
        <PanelLeft size={17} />
      </button>
    {/if}
    {#if ws.project}
      <div class="project" title={ws.project.root}>
        <span class="name">{ws.project.name}</span>
        {#if ws.mainFile}<span class="main muted">· {ws.mainFile}</span>{/if}
      </div>
    {:else}
      <span class="title">KernTeX</span>
    {/if}
  </div>

  {#if ws.project}
    <div class="center">
      {#if ws.status.state === "running"}
        {@const stalled = ws.status.firstRun && now - ws.status.lastChangeAt > STALL_MS && !ws.status.stage.startsWith("Typesetting")}
        <button class="btn danger compile" onclick={() => ws.cancelCompile()} title="Stop compiling (Esc)" aria-label="Stop compiling">
          <Square size={14} fill="currentColor" /> <span class="lbl">Stop</span>
        </button>
        <div class="status running" role="status" aria-live="polite">
          <span class="spinner"></span>
          <span class="stage">
            {#if downloading}
              {ws.status.firstRun ? "First run: downloading TeX packages" : "Downloading packages"}
            {:else}
              {ws.status.stage}
            {/if}
          </span>
          {#if downloads}
            <!-- Overall progress: files and size only grow; no engine reports a total, so no fake percentage. -->
            <span class="dl" title="Downloaded so far in this build: {downloadSummary(downloads)}">{downloadSummary(downloads)}</span>
            <div
              class="dl-bar"
              role="progressbar"
              aria-label="Package downloads"
              aria-valuetext="{downloadSummary(downloads)} downloaded"
            ><div class="dl-run" class:paused={!downloading}></div></div>
          {/if}
          {#if stalled}
            <span class="detail wide muted">Still downloading — this only happens on the first compile</span>
          {:else if ws.status.detail}
            <span class="detail muted">{ws.status.detail}</span>
          {:else if ws.status.firstRun && !ws.status.stage.startsWith("Typesetting")}
            <span class="detail muted">this happens once</span>
          {/if}
          <span class="time muted">{secs(Math.max(0, now - ws.status.startedAt))}</span>
        </div>
      {:else}
        <button class="btn primary compile" onclick={() => ws.compile()} title="Compile ({fmt('Mod+Enter')}, or save with {modKey}+S)" aria-label="Compile">
          <Play size={14} fill="currentColor" /> <span class="lbl">Compile</span>
        </button>
        {#if ws.status.state === "done"}
          {@const r = ws.status.result}
          <button class="status" onclick={() => (isCompact() ? (ui.mobileView = "problems") : (settings.layout.problemsOpen = true))} title="Show problems ({fmt('Mod+J')})">
            {#if r.canceled}
              <span class="muted">Stopped</span>
            {:else if counts.errors > 0}
              <CircleX size={15} color="var(--danger)" />
              <span>{counts.errors} error{counts.errors === 1 ? "" : "s"}</span>
            {:else if counts.warnings > 0}
              <TriangleAlert size={15} color="var(--warning)" />
              <span>{counts.warnings} warning{counts.warnings === 1 ? "" : "s"}</span>
            {:else}
              <CircleCheck size={15} color="var(--success)" />
              <span>Compiled</span>
            {/if}
            {#if !r.canceled}<span class="muted eng">{r.engineLabel} · {secs(r.durationMs)}</span>{/if}
          </button>
        {/if}
      {/if}
    </div>
  {:else}
    <div class="center"></div>
  {/if}

  <div class="right">
    {#if mcp.clients.length > 0 && !platform.mobile}
      <button class="agent" onclick={() => (mcp.dialog = true)} title="An AI assistant is connected to KernTeX — click to see what it did or to disconnect it">
        <Bot size={15} /> <span>{agentName()}</span>
      </button>
    {/if}
    {#if ws.project && platform.mobile}
      <button class="icon-btn" title="Share PDF" aria-label="Share PDF" onclick={() => ws.exportToDevice("pdf", "share")}><Share2 size={18} /></button>
    {:else if ws.project}
      <button class="icon-btn" title="Export PDF" aria-label="Export PDF" onclick={() => ws.exportPdf()}><Download size={17} /></button>
    {/if}
    {#if isCompact()}
      <button class="icon-btn" title="All commands" aria-label="All commands" onclick={() => (ui.palette = true)}><EllipsisVertical size={20} /></button>
    {:else}
    <button class="palette-btn" onclick={() => (ui.palette = true)} title="Command palette">
      <Search size={14} /> <span>Commands</span> {#if !platform.mobile}<kbd>{fmt("Mod+K")}</kbd>{/if}
    </button>
    {/if}
    {#if !isCompact()}
    <button class="icon-btn" title="Switch to {effectiveTheme() === 'dark' ? 'light' : 'dark'} mode" aria-label="Toggle theme" onclick={toggleTheme}>
      {#if effectiveTheme() === "dark"}<Sun size={17} />{:else}<Moon size={17} />{/if}
    </button>
    {#if mcp.clients.length === 0 && !platform.mobile}
      <button class="icon-btn" title="AI assistants — let Claude, Cursor or VS Code work on your document" aria-label="AI assistants" onclick={() => (mcp.dialog = true)}><Bot size={17} /></button>
    {/if}
    <button class="icon-btn" title="Settings ({fmt('Mod+,')})" aria-label="Settings" onclick={() => (ui.settings = true)}><Settings size={17} /></button>
    {/if}
    {#if ws.project && !isCompact()}
      <button class="icon-btn" class:on={settings.layout.pdfOpen} title="Toggle PDF preview ({fmt('Mod+Shift+P')})" aria-label="Toggle PDF preview" onclick={() => (settings.layout.pdfOpen = !settings.layout.pdfOpen)}>
        <PanelRight size={17} />
      </button>
    {/if}
  </div>
</header>

<style>
  .agent {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 28px;
    max-width: 200px;
    padding: 0 10px;
    border: 1px solid var(--success);
    border-radius: 999px;
    background: var(--success-soft);
    color: var(--success);
    font: inherit;
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
    transition: background var(--dur) var(--ease);
  }
  .agent span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .agent:hover {
    filter: brightness(0.97);
  }
  .agent:active {
    transform: scale(0.97);
  }
  .toolbar {
    flex: none;
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    gap: 12px;
    height: 46px;
    padding: 0 10px;
    background: var(--surface);
    border-bottom: 1px solid var(--border);
  }
  .left,
  .right,
  .center {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .right {
    justify-content: flex-end;
  }
  .brand {
    display: grid;
    place-items: center;
    flex: none;
    width: 28px;
    height: 28px;
    padding: 0;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    cursor: pointer;
  }
  .brand:disabled {
    cursor: default;
  }
  .brand:not(:disabled):hover {
    background: var(--hover);
  }
  .brand:not(:disabled):active {
    transform: scale(0.94);
  }
  .title {
    font-weight: 600;
  }
  .project {
    display: flex;
    gap: 6px;
    min-width: 0;
    white-space: nowrap;
  }
  .project .name {
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .project .main {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .compile {
    min-width: 98px;
    justify-content: center;
  }
  .status {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 30px;
    padding: 0 10px;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    white-space: nowrap;
    cursor: pointer;
    animation: fade-in var(--dur) var(--ease);
  }
  .status:hover {
    background: var(--hover);
  }
  .status.running {
    position: relative;
    cursor: default;
    min-width: 280px;
  }
  .dl {
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }
  /* Indeterminate: a slow, steady sweep along the bottom edge of the status. */
  .dl-bar {
    position: absolute;
    left: 10px;
    right: 10px;
    bottom: 1px;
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
  .status.running:hover {
    background: transparent;
  }
  .stage {
    font-weight: 500;
  }
  .detail {
    max-width: 220px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .detail.wide {
    max-width: 380px;
  }
  .time {
    font-variant-numeric: tabular-nums;
  }
  .palette-btn {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 30px;
    padding: 0 6px 0 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--surface-2);
    color: var(--text-muted);
    cursor: pointer;
    transition: border-color var(--dur) var(--ease), transform 80ms ease;
  }
  .palette-btn:hover {
    border-color: var(--border-strong);
    color: var(--text);
  }
  .palette-btn:active {
    transform: scale(0.97);
  }
  /* Phone: name on the left, compile in the middle, few icons on the right. */
  .toolbar.compact {
    grid-template-columns: minmax(0, 1fr) auto auto;
    gap: 6px;
    height: 52px;
    padding: 0 6px;
  }
  .toolbar.compact .compile {
    min-width: 0;
    width: 44px;
    height: 38px;
    padding: 0;
  }
  .toolbar.compact .lbl,
  .toolbar.compact .eng,
  .toolbar.compact .detail,
  .toolbar.compact .time,
  .toolbar.compact .project .main {
    display: none;
  }
  .toolbar.compact .status {
    padding: 0 4px;
    gap: 4px;
  }
  .toolbar.compact .status > span:not(.spinner):not(.stage) {
    display: none;
  }
  .toolbar.compact .status.running {
    min-width: 0;
    max-width: 34vw;
  }
  .toolbar.compact .stage {
    overflow: hidden;
    text-overflow: ellipsis;
    font-size: 12px;
  }
  .toolbar.compact .brand {
    width: 40px;
    height: 40px;
  }
  .toolbar.mobile .icon-btn {
    width: 40px;
    height: 40px;
  }
  @media (max-width: 980px) {
    .palette-btn span,
    .project .main,
    .detail {
      display: none;
    }
  }
  /* Narrow window: keep the status from running under the icons on the right. */
  @media (max-width: 820px) {
    .eng,
    .dl,
    .palette-btn kbd {
      display: none;
    }
    .status.running {
      min-width: 0;
      max-width: 34vw;
    }
    .status.running .stage {
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }
    .compile {
      min-width: 0;
    }
  }
</style>
