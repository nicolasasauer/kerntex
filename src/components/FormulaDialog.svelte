<script lang="ts">
  // The formula builder: find building blocks by name (or by everyday words,
  // English or German), put them together with their empty places, and see
  // the formula and its LaTeX side by side, so nobody has to know the
  // commands, but everybody can read them.
  import { onMount, tick } from "svelte";
  import Search from "@lucide/svelte/icons/search";
  import Modal from "./Modal.svelte";
  import { ui, fmt } from "../lib/commands.svelte";
  import { ws } from "../lib/workspace.svelte";
  import { radioKeys } from "../lib/radioKeys";
  import { BLOCKS, CATEGORIES, type Block, type Category } from "../lib/math/catalog";
  import { SLOT, searchBlocks, insertBlock, nextSlot, slots, previewSource, activeSlot, formulaText, suggestLabel, type InsertMode } from "../lib/math/formula";
  import { mathAt } from "../lib/latex/mathRanges";
  import { findMissingPackages } from "../lib/latex/packages";
  import { loadMath, mathNow } from "../lib/math/katex";

  type Mode = Exclude<InsertMode, "raw">;
  const MODES: { id: Mode; label: string; title: string }[] = [
    { id: "inline", label: "In the text", title: "$…$ — inside a sentence" },
    { id: "display", label: "On its own line", title: "\\[ … \\] — centred, without a number" },
    { id: "numbered", label: "Numbered", title: "equation — centred, with a number you can refer to" },
    { id: "lines", label: "Several lines", title: "align — lines aligned at =, each numbered" },
  ];

  const view = ws.editor?.view ?? null;
  const path = ws.active ?? "";
  const docText = view?.state.doc.toString() ?? "";
  const sel = view?.state.selection.main ?? { from: 0, to: 0 };
  /** Inside a formula already: the result goes in as it is, without $ or an environment. */
  const range = mathAt(docText, sel.from);
  const inMath = range != null && sel.from >= range.innerFrom && sel.to <= range.innerTo;

  let query = $state("");
  let category: Category | "All" = $state("All");
  /** A selection in the editor is the start of the formula (and is replaced by it). */
  const initial = sel.to > sel.from ? docText.slice(sel.from, sel.to) : "";
  let code = $state(initial);
  let from = $state(initial.length);
  let to = $state(initial.length);
  let mode: Mode = $state(lastMode);
  let label = $state("");
  let labelEdited = false;
  /** Name of the first block, for the label suggestion. */
  let firstName: string | null = null;
  let math = $state(mathNow());
  let error = $state("");

  let searchInput: HTMLInputElement | undefined = $state();
  let codeInput: HTMLTextAreaElement | undefined = $state();
  let grid: HTMLDivElement | undefined = $state();

  const results = $derived(searchBlocks(query, category === "All" ? BLOCKS : BLOCKS.filter((b) => b.category === category)));
  const shown = $derived(results.slice(0, 120));
  const active = $derived(activeSlot(code, from, to));
  const preview = $derived(math && code.trim() ? math.renderFormula(previewSource(code, active), { display: true, slots: true }) : null);
  const empty = $derived(slots(code).length);
  const finalText = $derived(formulaText(code, inMath ? "raw" : mode, { label }).text);
  const needs = $derived.by(() => {
    if (!/\.(tex|ltx)$/i.test(path) || !code.trim()) return [];
    const preamble = ws.preambleFor(path) ?? docText;
    return [...new Set(findMissingPackages(finalText, preamble).map((m) => m.pkg))];
  });

  /** Rendered tiles, kept while the dialog is open. */
  const tiles = new Map<string, string>();
  function tile(b: Block): string {
    let html = tiles.get(b.id);
    if (html == null && math) {
      html = math.renderFormula(previewSource(b.latex), { display: false, slots: true }).html ?? b.latex;
      tiles.set(b.id, html);
    }
    return html ?? "";
  }

  onMount(() => {
    if (!math) loadMath().then((m) => (math = m));
    const onSel = () => {
      if (document.activeElement !== codeInput || !codeInput) return;
      from = codeInput.selectionStart;
      to = codeInput.selectionEnd;
    };
    document.addEventListener("selectionchange", onSel);
    return () => document.removeEventListener("selectionchange", onSel);
  });

  async function select(a: number, b: number, focus = false) {
    from = a;
    to = b;
    await tick();
    codeInput?.setSelectionRange(a, b);
    if (focus) codeInput?.focus();
  }

  function add(b: Block) {
    error = "";
    const filling = activeSlot(code, from, to) != null;
    const e = insertBlock(code, from, to, b.latex);
    firstName ??= b.name;
    if (b.category === "Templates") firstName = b.name;
    if (!labelEdited) label = suggestLabel(firstName, ws.refs.labels.map((l) => l.name));
    code = e.code;
    // A block without empty places filled one: go on to the next empty place.
    const next = filling && e.from === e.to ? nextSlot(code, e.to) : null;
    if (next != null) select(next, next + 1);
    else select(e.from, e.to);
  }

  function searchKey(e: KeyboardEvent) {
    if (e.key === "Enter" && !e.ctrlKey && !e.metaKey && shown.length) {
      e.preventDefault();
      add(shown[0]);
      query = "";
    } else if (e.key === "ArrowDown" && shown.length) {
      e.preventDefault();
      grid?.querySelector<HTMLElement>(".tile")?.focus();
    }
  }

  /** Arrow keys move through the tiles, row by row as they are laid out. */
  function gridKey(e: KeyboardEvent) {
    const items = [...(grid?.querySelectorAll<HTMLElement>(".tile") ?? [])];
    const i = items.indexOf(document.activeElement as HTMLElement);
    if (i < 0) return;
    const cols = Math.max(1, items.filter((el) => el.offsetTop === items[0].offsetTop).length);
    const step = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: cols, ArrowUp: -cols }[e.key];
    if (step == null) return;
    e.preventDefault();
    const n = i + step;
    if (n < 0) searchInput?.focus();
    else items[Math.min(n, items.length - 1)].focus();
  }

  function codeKey(e: KeyboardEvent) {
    if (e.key !== "Tab" || e.ctrlKey || e.altKey || e.metaKey) return;
    const at = e.shiftKey ? nextSlot(code, from, true) : nextSlot(code, from === to ? to : from + 1);
    // No empty place left that way: Tab leaves the field as usual.
    if (at == null) return;
    e.preventDefault();
    e.stopPropagation();
    select(at, at + 1);
  }

  function previewClick(e: MouseEvent) {
    const box = (e.target as HTMLElement).closest(".kx-slot");
    if (!box) return codeInput?.focus();
    const i = [...(e.currentTarget as HTMLElement).querySelectorAll(".kx-slot")].indexOf(box);
    const at = slots(code)[i];
    if (at != null) select(at, at + 1, true);
  }

  function insert() {
    if (!code.trim()) {
      error = "Choose a block or type a formula first.";
      searchInput?.focus();
      return;
    }
    if (!view) return;
    const line = view.state.doc.lineAt(sel.from);
    const endLine = view.state.doc.lineAt(sel.to);
    const { text, cursor } = formulaText(code, inMath ? "raw" : mode, {
      label,
      before: line.text.slice(0, sel.from - line.from),
      after: endLine.text.slice(sel.to - endLine.from),
    });
    // The text may have changed under the dialog (an AI assistant, a reload): insert at the cursor then.
    const unchanged = view.state.doc.toString() === docText;
    const a = unchanged ? sel.from : view.state.selection.main.from;
    const b = unchanged ? sel.to : view.state.selection.main.to;
    view.dispatch({ changes: { from: a, to: b, insert: text }, selection: { anchor: a + cursor }, scrollIntoView: true, userEvent: "input.formula" });
    if (!inMath) lastMode = mode;
    const pkgs = needs;
    ui.formula = false;
    view.focus();
    for (const p of pkgs) ws.addPackage(p);
  }

  function keydown(e: KeyboardEvent) {
    if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      insert();
    }
  }
</script>

<script module lang="ts">
  /** The form chosen last time, for the next formula. */
  let lastMode: "inline" | "display" | "numbered" | "lines" = "display";
</script>

<Modal title="Insert formula" width={940} onClose={() => (ui.formula = false)}>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="body" onkeydown={keydown}>
    <section class="find" aria-label="Building blocks">
      <label class="search">
        <Search size={15} aria-hidden="true" />
        <input
          class="input"
          bind:this={searchInput}
          bind:value={query}
          onkeydown={searchKey}
          placeholder="Search: fraction, root, sum, approx, arrow, Bruch, Wurzel …"
          aria-label="Search building blocks"
          aria-describedby="fx-search-hint"
          spellcheck="false"
          autocomplete="off"
        />
      </label>
      <p id="fx-search-hint" class="hint">Enter adds the first block · ↓ moves into the list</p>
      <div class="cats" role="radiogroup" aria-label="Category" tabindex="-1" onkeydown={radioKeys}>
        {#each ["All", ...CATEGORIES] as c (c)}
          <button type="button" role="radio" class="chip" aria-checked={category === c} tabindex={category === c ? 0 : -1} onclick={() => (category = c as Category | "All")}>{c}</button>
        {/each}
      </div>
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="grid" bind:this={grid} onkeydown={gridKey}>
        {#each shown as b (b.id)}
          <button type="button" class="tile" title="{b.name} — {b.latex.replaceAll(SLOT, '□')}" onclick={() => add(b)}>
            <span class="tile-math" aria-hidden="true">{@html tile(b)}</span>
            <span class="tile-name">{b.name}</span>
            <code class="tile-cmd" aria-hidden="true">{b.latex.replaceAll(SLOT, "□")}</code>
          </button>
        {:else}
          <p class="none">Nothing found for “{query}”. Try another word, or type the formula on the right.</p>
        {/each}
      </div>
    </section>

    <section class="build" aria-label="Your formula">
      <div class="label-row"><span class="section-label">Your formula</span>{#if empty}<span class="muted small">{empty} empty {empty === 1 ? "box" : "boxes"} · Tab goes to the next</span>{/if}</div>
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="preview" class:placeholder={!code.trim()} onclick={previewClick}>
        {#if !code.trim()}
          Pick a block, or type LaTeX below.
        {:else if preview?.html}
          {@html preview.html}
        {:else if preview?.error}
          <span class="warn">The preview can't show this: {preview.error}</span>
        {:else}
          <span class="spinner"></span>
        {/if}
      </div>
      <label class="code">
        <span class="section-label">LaTeX</span>
        <textarea
          class="input"
          bind:this={codeInput}
          bind:value={code}
          onkeydown={codeKey}
          rows="3"
          spellcheck="false"
          autocomplete="off"
          aria-describedby="fx-code-hint"
          placeholder={"\\frac{a}{b}"}
        ></textarea>
      </label>
      <p id="fx-code-hint" class="hint">Click a box in the preview to fill it. You can also type here.</p>

      {#if inMath}
        <p class="note">The cursor is inside a formula, so this goes in there as it is.</p>
      {:else}
        <div class="seg modes" role="radiogroup" aria-label="Insert as" tabindex="-1" onkeydown={radioKeys}>
          {#each MODES as m (m.id)}
            <button type="button" role="radio" aria-checked={mode === m.id} tabindex={mode === m.id ? 0 : -1} title={m.title} onclick={() => (mode = m.id)}>{m.label}</button>
          {/each}
        </div>
        {#if mode === "numbered" || mode === "lines"}
          <label class="lbl">
            <span>Label</span>
            <input class="input" bind:value={label} oninput={() => (labelEdited = true)} placeholder="eq:energy" spellcheck="false" />
            <span class="muted small">Refer to it with <code>\eqref{"{"}{label || "…"}{"}"}</code></span>
          </label>
        {/if}
      {/if}
      {#if needs.length}
        <p class="note">Needs {#each needs as p, i}{i ? ", " : ""}<code>\usepackage{"{"}{p}{"}"}</code>{/each}{ws.mainFile ? " — added to the preamble when you insert." : ". Add it to your preamble."}</p>
      {/if}
      <details class="result">
        <summary>What goes into the document</summary>
        <pre>{finalText}</pre>
      </details>
      {#if error}<p class="error" role="alert">{error}</p>{/if}
      <div class="foot">
        <button type="button" class="btn ghost" onclick={() => (ui.formula = false)}>Cancel</button>
        <button type="button" class="btn primary" onclick={insert} title="Insert ({fmt('Mod+Enter')})">Insert</button>
      </div>
    </section>
  </div>
</Modal>

<style>
  .body {
    display: grid;
    grid-template-columns: minmax(0, 1.15fr) minmax(0, 1fr);
    gap: var(--space-5);
    padding: var(--space-2) var(--space-5) var(--space-4);
    min-height: 0;
    overflow: auto;
  }
  @media (max-width: 760px) {
    .body {
      grid-template-columns: minmax(0, 1fr);
    }
    .body .grid {
      height: 240px;
    }
  }
  section {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    min-width: 0;
  }
  .search {
    position: relative;
    display: flex;
    align-items: center;
    color: var(--text-muted);
  }
  .search :global(svg) {
    position: absolute;
    left: var(--space-2);
    pointer-events: none;
  }
  .search input {
    flex: 1;
    padding-left: calc(var(--space-2) + 22px);
  }
  .hint {
    margin: calc(-1 * var(--space-1)) 0 0;
    font-size: var(--text-xs);
    color: var(--text-muted);
  }
  .cats {
    display: flex;
    gap: var(--space-1);
    overflow-x: auto;
    padding-bottom: var(--space-1);
    scrollbar-width: thin;
  }
  .chip {
    flex: none;
    padding: 2px var(--space-2_5, 10px);
    border: 1px solid var(--border);
    border-radius: var(--radius-full);
    background: transparent;
    color: var(--text-muted);
    font-size: var(--text-xs);
    cursor: pointer;
    white-space: nowrap;
  }
  .chip:hover {
    color: var(--text);
    border-color: var(--border-strong);
  }
  .chip[aria-checked="true"] {
    background: var(--accent-soft);
    border-color: var(--accent);
    color: var(--text);
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(124px, 1fr));
    gap: var(--space-1_5);
    align-content: start;
    height: 400px;
    overflow-y: auto;
    padding: 2px;
  }
  .tile {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    padding: var(--space-1_5) var(--space-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--surface);
    color: var(--text);
    text-align: left;
    cursor: pointer;
    transition: border-color var(--dur-fast) var(--ease);
  }
  .tile:hover,
  .tile:focus-visible {
    border-color: var(--accent);
  }
  .tile:active {
    background: var(--pressed);
  }
  .tile-math {
    min-height: 30px;
    display: flex;
    align-items: center;
    font-size: 15px;
    overflow: hidden;
    white-space: nowrap;
  }
  .tile-name {
    font-size: var(--text-xs);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .tile-cmd {
    font-family: var(--font-mono);
    font-size: 10.5px;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .none {
    grid-column: 1 / -1;
    color: var(--text-muted);
    font-size: var(--text-sm);
  }
  .label-row {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    gap: var(--space-2);
  }
  .small {
    font-size: var(--text-xs);
  }
  .preview {
    display: flex;
    align-items: center;
    justify-content: center;
    min-height: 110px;
    padding: var(--space-3);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--editor-bg, var(--surface));
    font-size: 21px;
    overflow-x: auto;
    cursor: text;
  }
  .preview.placeholder {
    font-size: var(--text-sm);
    color: var(--text-muted);
  }
  .preview :global(.katex-display) {
    margin: 0;
  }
  .grid :global(.kx-slot),
  .preview :global(.kx-slot) {
    display: inline-block;
    outline: 1.5px dashed var(--text-faint, var(--text-muted));
    outline-offset: -1px;
    border-radius: 2px;
  }
  .preview :global(.kx-slot) {
    cursor: pointer;
  }
  .preview :global(.kx-slot:hover) {
    outline-color: var(--accent);
  }
  .preview :global(.kx-slot-active) {
    outline: 2px solid var(--accent);
    background: var(--accent-soft);
  }
  .warn {
    font-size: var(--text-sm);
    color: var(--warning-text, var(--text-muted));
  }
  .code {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }
  textarea {
    height: auto;
    min-height: 64px;
    padding: var(--space-1_5) var(--space-2);
    font-family: var(--font-mono);
    font-size: var(--text-sm);
    resize: vertical;
  }
  .modes {
    align-self: flex-start;
    flex-wrap: wrap;
  }
  .lbl {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    align-items: center;
    gap: var(--space-1) var(--space-2);
    font-size: var(--text-sm);
  }
  .lbl input {
    font-family: var(--font-mono);
    font-size: var(--text-sm);
  }
  .lbl .small {
    grid-column: 2;
  }
  .note {
    margin: 0;
    font-size: var(--text-sm);
    color: var(--text-muted);
  }
  code {
    font-family: var(--font-mono);
  }
  .result summary {
    font-size: var(--text-xs);
    color: var(--text-muted);
    cursor: pointer;
  }
  .result pre {
    margin: var(--space-1) 0 0;
    padding: var(--space-2);
    border-radius: var(--radius-sm);
    background: var(--surface-2);
    font-family: var(--font-mono);
    font-size: var(--text-xs);
    white-space: pre-wrap;
    user-select: text;
  }
  .error {
    margin: 0;
    font-size: var(--text-sm);
    color: var(--danger);
  }
  .foot {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
    margin-top: auto;
    padding-top: var(--space-2);
  }
</style>
