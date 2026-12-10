<script lang="ts">
  import FolderSearch from "@lucide/svelte/icons/folder-search";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import { ws } from "../lib/workspace.svelte";
  import { revealInFolder, openUrl } from "../lib/api";
  import { platform } from "../lib/platform.svelte";
  import { loadedPackages, PACKAGE_INFO } from "../lib/latex/packages";
  import type { PackageRef } from "../lib/types";

  let showDeps = $state(false);
  let filter = $state("");

  const result = $derived(ws.status.state === "done" && !ws.status.result.canceled ? ws.status.result : null);
  const d = $derived(result?.details ?? null);

  /** Packages named in the main file's preamble — the ones the author chose. */
  const direct = $derived.by(() => {
    // Typst only reports the packages a document imports itself.
    if (ws.isTypst) return new Set((d?.packages ?? []).map((p) => p.name));
    const main = ws.mainFile;
    const text = main ? ws.editor?.text(main) : null;
    return text ? loadedPackages(text).packages : new Set<string>();
  });

  const engineVersion = $derived(
    ws.engine === "tectonic" ? ws.engines?.tectonicVersion : ws.engines?.latexmkVersion,
  );

  function ctan(p: PackageRef) {
    // Typst packages live on Typst Universe, LaTeX packages on CTAN.
    return p.name.startsWith("@") ? `https://typst.app/universe/package/${p.name.split("/")[1]}` : `https://ctan.org/pkg/${p.name}`;
  }

  function matches(p: PackageRef) {
    const q = filter.trim().toLowerCase();
    return !q || p.name.toLowerCase().includes(q) || (p.description ?? "").toLowerCase().includes(q);
  }

  const chosen = $derived((d?.packages ?? []).filter((p) => direct.has(p.name)));
  const deps = $derived((d?.packages ?? []).filter((p) => !direct.has(p.name)));
  const shown = $derived([...chosen, ...(showDeps || filter ? deps : [])].filter(matches));

  function ver(p: PackageRef) {
    return [p.version, p.date].filter(Boolean).join(" · ") || "—";
  }
</script>

<div class="details">
  {#if !d}
    <p class="muted empty">Compile once to see which engine and packages your document uses.</p>
  {:else}
    <section class="facts">
      <div class="fact">
        <span class="k">Engine</span>
        <span class="v">
          {#if engineVersion && result && engineVersion.toLowerCase().startsWith(result.engineLabel.split(" ")[0].toLowerCase())}
            {engineVersion}{#if result.engineLabel.includes("(")}<span class="muted"> · {result.engineLabel}</span>{/if}
          {:else}
            {result?.engineLabel}{#if engineVersion}<span class="muted"> · {engineVersion}</span>{/if}
          {/if}
        </span>
      </div>
      {#if d.program}<div class="fact"><span class="k">TeX program</span><span class="v mono">{d.program}</span></div>{/if}
      {#if d.format}<div class="fact"><span class="k">LaTeX format</span><span class="v mono">{d.format}</span></div>{/if}
      {#if d.documentClass}
        <div class="fact">
          <span class="k">Document class</span>
          <span class="v"><b class="mono">{d.documentClass.name}</b> <span class="muted">{ver(d.documentClass)}</span></span>
        </div>
      {/if}
      <div class="fact">
        <span class="k">Last build</span>
        <span class="v">{d.passes || 1} TeX pass{(d.passes || 1) === 1 ? "" : "es"} · {((result?.durationMs ?? 0) / 1000).toFixed(1)} s</span>
      </div>
      <div class="fact">
        <span class="k">Files</span>
        <span class="v links">
          {#if platform.mobile}{:else if d.outDir}{@const out = d.outDir}<button class="link" onclick={() => revealInFolder(out)}><FolderSearch size={13} /> Output folder</button>{/if}
          {#if platform.mobile}{:else if d.logPath}{@const lp = d.logPath}<button class="link" onclick={() => revealInFolder(lp)}><FolderSearch size={13} /> Full .log file</button>{/if}
          {#if !platform.mobile && ws.engine === "tectonic" && ws.engines?.tectonicCacheDir}{@const cd = ws.engines.tectonicCacheDir}<button class="link" onclick={() => revealInFolder(cd)} title={cd}><FolderSearch size={13} /> Tectonic package cache</button>{/if}
        </span>
      </div>
      {#if d.enginePath}<div class="fact"><span class="k">Engine binary</span><span class="v mono small">{d.enginePath}</span></div>{/if}
    </section>

    <section class="pkgs">
      <div class="pkg-head">
        <h4>Packages <span class="muted">{chosen.length} loaded by your document · {deps.length} pulled in automatically</span></h4>
        <div class="tools">
          <input class="input search" placeholder="Filter packages…" bind:value={filter} aria-label="Filter packages" />
          <label class="toggle"><input type="checkbox" bind:checked={showDeps} /> Show dependencies</label>
        </div>
      </div>
      {#if shown.length === 0}
        <p class="muted empty">{filter ? "No package matches." : ws.isTypst ? "The document doesn't import any Typst packages." : "The document doesn't load any packages."}</p>
      {:else}
        <table>
          <thead><tr><th>Package</th><th>Version</th><th>What it does</th><th></th></tr></thead>
          <tbody>
            {#each shown as p (p.name)}
              <tr class:dep={!direct.has(p.name)}>
                <td class="mono name">{p.name}{#if !direct.has(p.name)}<span class="tag">dependency</span>{/if}</td>
                <td class="mono muted">{ver(p)}</td>
                <td>{PACKAGE_INFO[p.name] ?? p.description ?? ""}</td>
                <td><button class="icon-btn" title="Documentation on CTAN" aria-label="{p.name} on CTAN" onclick={() => openUrl(ctan(p))}><ExternalLink size={13} /></button></td>
              </tr>
            {/each}
          </tbody>
        </table>
      {/if}
    </section>
  {/if}
</div>

<style>
  .details {
    padding: var(--space-3) var(--space-4) var(--space-4);
    user-select: text;
  }
  .empty {
    margin: var(--space-1) 0;
  }
  .facts {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: var(--space-1) var(--space-4);
    margin-bottom: var(--space-4);
  }
  .fact {
    display: contents;
  }
  .k {
    color: var(--text-muted);
  }
  .v {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .mono {
    font-family: var(--font-mono);
    font-size: var(--text-sm);
  }
  .small {
    color: var(--text-muted);
  }
  .links {
    display: flex;
    gap: var(--space-3);
    flex-wrap: wrap;
  }
  .link {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    border: none;
    background: none;
    padding: 0;
    color: var(--accent);
    cursor: pointer;
  }
  .link:hover {
    text-decoration: underline;
  }
  .pkg-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    flex-wrap: wrap;
    margin-bottom: var(--space-1_5);
  }
  h4 {
    margin: 0;
    font-size: var(--text-md);
  }
  h4 span {
    font-weight: 400;
    margin-left: var(--space-1_5);
  }
  .tools {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }
  .search {
    height: 26px;
    width: 180px;
  }
  .toggle {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    color: var(--text-muted);
    cursor: pointer;
  }
  table {
    width: 100%;
    border-collapse: collapse;
  }
  th {
    text-align: left;
    font-size: var(--text-xs);
    font-weight: var(--weight-semibold);
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-muted);
    padding: var(--space-1) var(--space-2);
    border-bottom: 1px solid var(--border);
  }
  td {
    padding: var(--space-1) var(--space-2);
    border-bottom: 1px solid var(--border);
    vertical-align: middle;
  }
  tr.dep td {
    color: var(--text-muted);
  }
  .name {
    white-space: nowrap;
    color: var(--text);
  }
  .tag {
    margin-left: var(--space-1_5);
    font-family: var(--font-ui);
    font-size: 10px;
    padding: 0 var(--space-1);
    border-radius: var(--radius-xs);
    background: var(--surface-2);
    border: 1px solid var(--border);
  }
  td .icon-btn {
    width: 24px;
    height: 24px;
  }
</style>
