<script lang="ts">
  import { radioKeys } from "../lib/radioKeys";
  import ChevronUp from "@lucide/svelte/icons/chevron-up";
  import CircleX from "@lucide/svelte/icons/circle-x";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import Info from "@lucide/svelte/icons/info";
  import Package from "@lucide/svelte/icons/package";
  import Copy from "@lucide/svelte/icons/copy";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import Wrench from "@lucide/svelte/icons/wrench";
  import { ws } from "../lib/workspace.svelte";
  import { settings } from "../lib/settings.svelte";
  import { ui, fmt } from "../lib/commands.svelte";
  import { openUrl } from "../lib/api";
  import { toast } from "../lib/toasts.svelte";
  import { PACKAGE_INFO } from "../lib/latex/packages";
  import BuildDetails from "./BuildDetails.svelte";
  import type { Diagnostic, Fix, Severity } from "../lib/types";

  /** Fixes that only work with latexmk from a TeX distribution. */
  const needsLatexmk = (fix: Fix) => (fix.kind === "useEngine" && fix.engine === "latexmk") || fix.kind === "allowShellEscape";

  /** fill: the phone layout's full-screen view (always open, takes all the room). */
  let { fill = false }: { fill?: boolean } = $props();
  let filter: Severity | "all" = $state("all");
  const L = settings.layout;
  const open = $derived(fill || L.problemsOpen);

  const groups = $derived(
    (["error", "warning", "info"] as Severity[]).map((s) => ({ severity: s, items: ws.diagnostics.filter((d) => d.severity === s) })),
  );
  const counts = $derived(Object.fromEntries(groups.map((g) => [g.severity, g.items.length])) as Record<Severity, number>);
  const shown = $derived(groups.filter((g) => g.items.length > 0 && (filter === "all" || filter === g.severity)));

  /** `File 'foo.sty' not found` → foo (only for packages/classes). */
  function missingPackage(d: Diagnostic): { file: string; pkg: string } | null {
    const m = d.message.match(/File [`'"]([^'`"]+\.(sty|cls))['`"] not found/);
    return m ? { file: m[1], pkg: m[1].replace(/\.(sty|cls)$/, "") } : null;
  }

  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      toast({ kind: "success", source: "KernTeX", title: "Copied to clipboard", body: text }, 2000);
    } catch {
      toast({ kind: "error", source: "KernTeX", title: "Couldn't copy", body: text });
    }
  }

  async function switchToTectonic() {
    await ws.updateProjectSettings({ engine: "tectonic" });
    toast({ kind: "success", source: "KernTeX", title: "This project now uses Tectonic", body: "Missing packages are downloaded automatically." });
    ws.compile();
  }

  async function switchToLatexmk() {
    await ws.updateProjectSettings({ engine: "latexmk" });
    ws.compile();
  }

  function toggle() {
    if (!fill) L.problemsOpen = !L.problemsOpen;
  }

  /** A view tab: selects the view and opens the panel if it was closed. */
  function show(tab: typeof ui.bottomTab) {
    ui.bottomTab = tab;
    if (tab === "details") L.problems = Math.max(L.problems, 320);
    if (!fill) L.problemsOpen = true;
  }
</script>

<section class="problems" class:open class:fill aria-label="Build output">
  <!-- One row: collapse button, the panel's views as tabs (Problems carries the counts),
       and on the right the severity filter. The views never move: the filter only
       appears to their right, and selecting changes colour, not width. -->
  <div class="head">
    {#if !fill}
      <button class="icon-btn collapse" onclick={toggle} aria-expanded={open} aria-label={open ? "Hide panel" : "Show panel"} title="{open ? 'Hide' : 'Show'} the problems panel ({fmt('Mod+J')})">
        <span class="chev" class:open><ChevronUp size={16} /></span>
      </button>
    {/if}
    <div class="views" role="tablist" aria-label="Build output">
      <button role="tab" class="view" aria-selected={open && ui.bottomTab === "problems"} onclick={() => show("problems")}>
        <span>Problems</span>
        <span class="counts">
          <span class="count err" class:zero={counts.error === 0} aria-label="{counts.error} errors"><CircleX size={13} /> {counts.error}</span>
          <span class="count warn" class:zero={counts.warning === 0} aria-label="{counts.warning} warnings"><TriangleAlert size={13} /> {counts.warning}</span>
          <span class="count inf" class:zero={counts.info === 0} aria-label="{counts.info} notes"><Info size={13} /> {counts.info}</span>
        </span>
      </button>
      <button role="tab" class="view" aria-selected={open && ui.bottomTab === "details"} onclick={() => show("details")} title="Engine, versions and the packages your document uses">Build details</button>
      <button role="tab" class="view" aria-selected={open && ui.bottomTab === "log"} onclick={() => show("log")}>Raw log</button>
    </div>
    {#if open && ui.bottomTab === "problems"}
      <div class="seg filter" role="radiogroup" aria-label="Show" tabindex="-1" onkeydown={radioKeys}>
        {#each [["all", "All"], ["error", "Errors"], ["warning", "Warnings"], ["info", "Info"]] as [v, label]}
          <button role="radio" aria-checked={filter === v} tabindex={filter === v ? 0 : -1} aria-label={label} title={label} onclick={() => (filter = v as Severity | "all")}>
            {#if v === "error"}<CircleX size={13} />{:else if v === "warning"}<TriangleAlert size={13} />{:else if v === "info"}<Info size={13} />{/if}
            <span class="flabel" class:always={v === "all"}>{label}</span>
          </button>
        {/each}
      </div>
    {/if}
  </div>

  {#if open}
    <div class="body" style:height={fill ? null : `${L.problems}px`}>
      {#if ui.bottomTab === "details"}
        <BuildDetails />
      {:else if ui.bottomTab === "log"}
        <pre class="log">{ws.log || "No log yet — compile first."}</pre>
      {:else if ws.diagnostics.length === 0}
        <p class="empty muted">
          {#if ws.status.state === "done"}No problems. Nice!{:else}Compile to check your document for problems.{/if}
        </p>
      {:else}
        {#each shown as g (g.severity)}
          <ul>
            {#each g.items as d, i (i)}
              {@const pkg = missingPackage(d)}
              <li class={d.severity}>
                <button class="item" onclick={() => ws.gotoDiagnostic(d)} disabled={!d.file} title={d.file ? `Go to ${d.file}${d.line ? `:${d.line}` : ""}` : undefined}>
                  <span class="sev">
                    {#if d.severity === "error"}<CircleX size={14} />{:else if d.severity === "warning"}<TriangleAlert size={14} />{:else}<Info size={14} />{/if}
                  </span>
                  <span class="main">
                    <span class="msg">{d.message}</span>
                    {#if d.hint && !pkg}<span class="hint">{d.hint}</span>{:else if !pkg && !d.fixes?.length}<span class="hint">No explanation for this message yet — the raw log shows it in context.</span>{/if}
                  </span>
                  <span class="src">{d.source}</span>
                  {#if d.file}<span class="loc">{d.file}{#if d.line}:{d.line}{/if}</span>{/if}
                </button>
                {#if d.fixes?.length}
                  <div class="fix-actions">
                    {#each d.fixes as fix, k (k)}
                      <button
                        class="btn"
                        class:primary={k === 0}
                        onclick={() => ws.applyFix(fix)}
                        disabled={needsLatexmk(fix) && ws.engines != null && !ws.engines.latexmk}
                        title={needsLatexmk(fix) && ws.engines != null && !ws.engines.latexmk ? "Needs TeX Live or MiKTeX" : undefined}
                      ><Wrench size={13} /> {fix.label}</button>
                    {/each}
                  </div>
                {/if}
                {#if d.message.startsWith("Tectonic wasn't found") && ws.engines?.latexmk}
                  <div class="pkg-card">
                    <p>latexmk from your TeX distribution is available.</p>
                    <div class="pkg-actions">
                      <button class="btn primary" onclick={switchToLatexmk}>Use latexmk for this project</button>
                      <button class="btn" onclick={() => { settings.engine = "latexmk"; ws.compile(); }}>Use latexmk for all projects</button>
                    </div>
                  </div>
                {/if}
                {#if pkg}
                  <div class="pkg-card">
                    <div class="pkg-head"><Package size={14} /> <b>{pkg.file}</b> is missing</div>
                    {#if PACKAGE_INFO[pkg.pkg]}<p class="muted">{PACKAGE_INFO[pkg.pkg]}</p>{/if}
                    {#if ws.engine === "latexmk"}
                      <p>Your TeX distribution doesn't have this package yet. Fix it one of these ways:</p>
                      <div class="pkg-actions">
                        <button class="btn primary" onclick={switchToTectonic}>Switch this project to Tectonic</button>
                        <button class="btn" onclick={() => copy(`tlmgr install ${pkg.pkg}`)} title="For TeX Live (run in a terminal, may need sudo)">
                          <Copy size={13} /> <code>tlmgr install {pkg.pkg}</code>
                        </button>
                        <button class="btn ghost" onclick={() => openUrl(`https://ctan.org/pkg/${pkg.pkg}`)}><ExternalLink size={13} /> CTAN</button>
                      </div>
                      <p class="muted small">MiKTeX: open the MiKTeX Console → Packages, search “{pkg.pkg}” and install it — or enable “install missing packages on the fly”.</p>
                    {:else}
                      <p>Tectonic couldn't download it. Check the package name for typos{#if d.hint?.includes("internet")} and your internet connection{/if}.</p>
                      <div class="pkg-actions">
                        <button class="btn ghost" onclick={() => openUrl(`https://ctan.org/pkg/${pkg.pkg}`)}><ExternalLink size={13} /> Look up on CTAN</button>
                      </div>
                    {/if}
                  </div>
                {/if}
              </li>
            {/each}
          </ul>
        {/each}
        {#if ws.diagnostics.some((d) => d.hint?.startsWith("KernTeX couldn't find"))}
          <button class="btn link" onclick={() => (ui.bottomTab = "log")}>Open raw log</button>
        {/if}
      {/if}
    </div>
  {/if}
</section>

<style>
  .problems {
    flex: none;
    display: flex;
    flex-direction: column;
    background: var(--surface);
    border-top: 1px solid var(--border);
    container: problems / inline-size;
  }
  .head {
    display: flex;
    /* Too narrow for views and filter on one row (small window, 200 % zoom): the filter
       moves to a row of its own; the views stay where they are. */
    flex-wrap: wrap;
    align-items: stretch;
    gap: 0 var(--space-1);
    min-height: var(--panel-head-h);
    padding: 0 var(--space-1_5);
  }
  .collapse {
    align-self: center;
  }
  .chev {
    display: grid;
    transition: transform var(--dur) var(--ease);
  }
  .chev.open {
    transform: rotate(180deg);
  }
  /* Underline tabs, the same pattern as the sidebar tabs. */
  .views {
    display: flex;
    align-items: stretch;
    min-width: 0;
    height: var(--panel-head-h);
    /* Even the views alone may not fit: they scroll sideways rather than hide a tab. */
    overflow-x: auto;
    scrollbar-width: none;
  }
  .view {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    padding: 0 var(--space-2);
    border: none;
    border-top: 2px solid transparent;
    border-bottom: 2px solid transparent;
    background: transparent;
    color: var(--text-muted);
    font-size: var(--text-sm);
    font-weight: var(--weight-medium);
    white-space: nowrap;
    cursor: pointer;
    transition: color var(--dur-fast) var(--ease), border-color var(--dur-fast) var(--ease), background var(--dur-fast) var(--ease);
  }
  .view:hover {
    color: var(--text);
  }
  .view:active {
    background: var(--pressed);
  }
  .view[aria-selected="true"] {
    color: var(--text);
    border-bottom-color: var(--accent);
  }
  .counts {
    display: inline-flex;
    gap: var(--space-2);
  }
  .count {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    font-variant-numeric: tabular-nums;
  }
  .count.err {
    color: var(--danger-text);
  }
  .count.warn {
    color: var(--warning-text);
  }
  .count.inf {
    color: var(--info-text);
  }
  .count.zero {
    color: var(--text-muted);
  }
  .filter {
    align-self: center;
    /* Same height as the views' row, also when it wraps onto a row of its own. */
    margin-block: calc((var(--panel-head-h) - var(--control-h)) / 2);
    margin-left: auto;
    flex: none;
  }
  .filter > button {
    padding: 0 var(--space-2);
  }
  /* Too narrow for the words: the filter keeps its icons (names stay as tooltips and for screen readers). */
  @container problems (max-width: 620px) {
    .flabel:not(.always) {
      display: none;
    }
  }
  .problems.fill {
    flex: 1;
    min-height: 0;
    border-top: none;
  }
  .problems.fill .head {
    flex: none;
    flex-wrap: wrap;
    height: auto;
    padding: var(--space-1_5);
    gap: var(--space-1_5);
  }
  .problems.fill .views {
    width: 100%;
    height: auto;
    min-height: var(--control-h-lg);
    overflow-x: auto;
    scrollbar-width: none;
  }
  .problems.fill .filter {
    margin: 0;
  }
  .problems.fill .body {
    max-height: none;
    flex: 1;
    min-height: 0;
  }
  .body {
    /* A short window (200 % zoom, a laptop with the panel dragged high) keeps room for the editor and the PDF. */
    max-height: calc(100vh - var(--toolbar-h) - var(--panel-head-h) - 160px);
    overflow: auto;
    border-top: 1px solid var(--border);
    animation: fade-in var(--dur) var(--ease);
    user-select: text;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: var(--space-1);
  }
  .item {
    display: grid;
    grid-template-columns: auto 1fr auto auto;
    align-items: start;
    gap: var(--space-2);
    width: 100%;
    padding: var(--space-1_5) var(--space-2);
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    text-align: left;
    cursor: pointer;
    user-select: text;
  }
  .item:hover:not(:disabled) {
    background: var(--hover);
  }
  .item:active:not(:disabled) {
    background: var(--pressed);
  }
  .item:disabled {
    cursor: default;
  }
  .sev {
    display: grid;
    padding-top: 1px;
  }
  .error .sev {
    color: var(--danger);
  }
  .warning .sev {
    color: var(--warning);
  }
  .info .sev {
    color: var(--info);
  }
  .main {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    min-width: 0;
  }
  .msg {
    font-family: var(--font-mono);
    font-size: var(--text-sm);
    word-break: break-word;
  }
  .hint {
    color: var(--text-muted);
    line-height: 1.45;
  }
  .src {
    font-size: var(--text-xs);
    padding: 1px var(--space-1_5);
    border-radius: var(--radius-xs);
    background: var(--surface-2);
    border: 1px solid var(--border);
    color: var(--text-muted);
    white-space: nowrap;
  }
  .loc {
    font-family: var(--font-mono);
    font-size: var(--text-sm);
    color: var(--accent);
    white-space: nowrap;
  }
  .fix-actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1_5);
    margin: 0 8px 8px 33px;
  }
  .fix-actions .btn {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
  }
  .pkg-card {
    margin: 0 8px 8px 33px;
    padding: var(--space-3) var(--space-3);
    border: 1px solid var(--border);
    border-left: 3px solid var(--danger);
    border-radius: var(--radius);
    background: var(--surface-2);
  }
  .pkg-head {
    display: flex;
    align-items: center;
    gap: var(--space-1_5);
  }
  .pkg-card p {
    margin: var(--space-1_5) 0;
    line-height: 1.45;
  }
  .pkg-actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1_5);
    margin: var(--space-2) 0;
  }
  code {
    font-family: var(--font-mono);
    font-size: var(--text-sm);
  }
  .small {
    font-size: var(--text-sm);
  }
  .log {
    margin: 0;
    padding: var(--space-3) var(--space-4);
    font-family: var(--font-mono);
    font-size: var(--text-sm);
    line-height: 1.5;
    white-space: pre-wrap;
    word-break: break-all;
    color: var(--text-muted);
  }
  .empty {
    padding: var(--space-4) var(--space-4);
    margin: 0;
  }
  .btn.link {
    margin: 0 0 var(--space-3) var(--space-3);
  }
</style>
