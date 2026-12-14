<script lang="ts">
  // The formula builder: find building blocks by name (or by everyday words,
  // English or German), put them together with their empty places, and see
  // the formula and its LaTeX side by side, so nobody has to know the
  // commands, but everybody can read them. With the cursor in a formula of a
  // LaTeX file it edits that formula; in a Typst file the result is written
  // in Typst.
  import { onMount, tick } from "svelte";
  import { closeHoverTooltips } from "@codemirror/view";
  import Search from "@lucide/svelte/icons/search";
  import Star from "@lucide/svelte/icons/star";
  import ZoomIn from "@lucide/svelte/icons/zoom-in";
  import ZoomOut from "@lucide/svelte/icons/zoom-out";
  import Shrink from "@lucide/svelte/icons/shrink";
  import Modal from "./Modal.svelte";
  import { ui, fmt } from "../lib/commands.svelte";
  import { ws } from "../lib/workspace.svelte";
  import { settings } from "../lib/settings.svelte";
  import { radioKeys } from "../lib/radioKeys";
  import { BLOCKS, CATEGORIES, type Block, type Category } from "../lib/math/catalog";
  import {
    SLOT, searchBlocks, insertBlock, nextSlot, slots, previewSource, activeSlot, formulaText, suggestLabel,
    previewSourceMapped, editableInner, splitLines, alignAtEquals, enclosingPiece, removePiece, matchHint, dropResult,
  } from "../lib/math/formula";
  import { latexToTypst, typstFormulaText, numbersEquations } from "../lib/math/typst";
  import { macroBlocks, katexMacros } from "../lib/math/macros";
  import { mathRanges, typstMathRanges } from "../lib/latex/mathRanges";
  import { findMissingPackages } from "../lib/latex/packages";
  import { padPiece, inPreamble } from "../lib/math/formula";
  import { loadMath, mathNow } from "../lib/math/katex";

  type Mode = "inline" | "display" | "numbered" | "lines";
  type Chip = Category | "All" | "Recent" | "Favorites";

  const view = ws.editor?.view ?? null;
  const path = ws.active ?? "";
  const typst = /\.typ$/i.test(path);
  const docText = view?.state.doc.toString() ?? "";
  const sel = view?.state.selection.main ?? { from: 0, to: 0 };

  const MODES: { id: Mode; label: string; title: string }[] = typst
    ? [
        { id: "inline", label: "In the text", title: "$…$ — inside a sentence" },
        { id: "display", label: "On its own line", title: "$ … $ — centred" },
        { id: "numbered", label: "Numbered", title: "$ … $ <label> — centred, with a number you can refer to" },
        { id: "lines", label: "Several lines", title: "lines aligned at =" },
      ]
    : [
        { id: "inline", label: "In the text", title: "$…$ — inside a sentence" },
        { id: "display", label: "On its own line", title: "\\[ … \\] — centred, without a number" },
        { id: "numbered", label: "Numbered", title: "equation — centred, with a number you can refer to" },
        { id: "lines", label: "Several lines", title: "align — lines aligned at =, each numbered" },
      ];

  /** The formula the cursor is in, if any. */
  const ranges = typst ? typstMathRanges(docText) : mathRanges(docText);
  /** A whole formula selected with its `$`: the same as the cursor in it. */
  const whole = sel.to > sel.from ? (ranges.find((r) => sel.from === r.from && sel.to === r.to) ?? null) : null;
  const range = (typst ? null : whole) ?? ranges.find((r) => sel.from >= r.innerFrom && sel.to <= r.innerTo) ?? null;
  /** Inside a formula with nothing selected (LaTeX): edit that formula. */
  const canEdit = !typst && range != null && (sel.from === sel.to || whole === range);
  const edited = canEdit ? editableInner(docText.slice(range!.innerFrom, range!.innerTo)) : null;
  const editLine = canEdit ? docText.slice(0, range!.from).split("\n").length : 0;
  let editing = $state(canEdit);
  /** Into a formula at the cursor, as it is (no $ or environment around it). */
  const raw = $derived(range != null && !editing);

  /** The document's own commands: blocks of their own, and known to the previews. */
  const macroList = typst ? [] : ws.mathMacroList(path);
  const macros = katexMacros(macroList);
  const ownBlocks = macroBlocks(macroList);
  const allBlocks = [...BLOCKS, ...ownBlocks];
  const byId = new Map(allBlocks.map((b) => [b.id, b]));

  const chips = $derived<Chip[]>([
    ...(settings.formulaRecent.some((id) => byId.has(id)) ? (["Recent"] as Chip[]) : []),
    ...(settings.formulaFavorites.some((id) => byId.has(id)) ? (["Favorites"] as Chip[]) : []),
    "All",
    ...CATEGORIES,
    ...(ownBlocks.length ? (["Your commands"] as Chip[]) : []),
  ]);

  let query = $state("");
  let category: Chip = $state(settings.formulaRecent.some((id) => byId.has(id)) ? "Recent" : "All");
  /** A selection in the editor is the start of the formula (and is replaced by it). */
  const initial = edited ? edited.code : whole ? docText.slice(whole.innerFrom, whole.innerTo).trim() : sel.to > sel.from ? docText.slice(sel.from, sel.to) : "";
  let code = $state(initial);
  let from = $state(initial.length);
  let to = $state(initial.length);
  let mode: Mode = $state(settings.formulaMode);
  let label = $state("");
  let labelEdited = false;
  /** Name of the first block, for the label suggestion. */
  let firstName: string | null = null;
  let math = $state(mathNow());
  let error = $state("");

  let searchInput: HTMLInputElement | undefined = $state();
  let codeInput: HTMLTextAreaElement | undefined = $state();
  let grid: HTMLDivElement | undefined = $state();

  const pool = $derived.by(() => {
    if (category === "Recent") return settings.formulaRecent.map((id) => byId.get(id)).filter((b): b is Block => b != null);
    if (category === "Favorites") return settings.formulaFavorites.map((id) => byId.get(id)).filter((b): b is Block => b != null);
    if (category === "All") return allBlocks;
    return allBlocks.filter((b) => b.category === category);
  });
  const shown = $derived(searchBlocks(query, pool).slice(0, 120));
  const active = $derived(activeSlot(code, from, to));
  /** A piece of the formula selected in the code: outlined in the preview. */
  const picked = $derived(to > from ? { from, to } : null);
  const preview = $derived.by(() => {
    if (!math || !code.trim()) return null;
    const out = math.renderFormula(previewSourceMapped(code, active, picked), { display: true, slots: true, macros });
    // A command of the document's own may not take a marked argument: then show it without the marks.
    return out.html ? out : math.renderFormula(previewSourceMapped(code, active).replace(/\\htmlData\{kxf=\d+, kxt=\d+\}/g, ""), { display: true, slots: true, macros });
  });
  const empty = $derived(slots(code).length);

  /** The formula in Typst, line by line, and the commands Typst has no name for. */
  const inTypst = $derived.by(() => {
    if (!typst) return null;
    const lines = splitLines(code).map((l) => (mode === "lines" && !raw ? alignAtEquals(l) : l));
    const parts = lines.map((l) => latexToTypst(l));
    return { lines: parts.map((p) => p.text), unknown: [...new Set(parts.flatMap((p) => p.unknown))] };
  });
  const finalText = $derived(
    editing && edited
      ? edited.restore(code)
      : inTypst
        ? typstFormulaText(inTypst.lines, raw ? "raw" : mode, { label }).text
        : formulaText(code, raw ? "raw" : mode, { label }).text,
  );
  /** The main file, for Typst's equation numbering. */
  const mainText = ws.preambleFor(path) ?? docText;
  /** What the document loads, as the editor's package check sees it: the main
   *  file's preamble (from disk when it isn't open) and the files it \input's.
   *  Null: not known, so nothing is claimed to be missing. */
  const preambleFiles = ws.preambleFiles();
  const preamble = ws.mainFile === path || !ws.mainFile ? docText : (preambleFiles[0]?.text ?? null);
  const preambleIncluded = ws.preambleIncludedText();
  /** The cursor is before \begin{document}: a formula there breaks the build. */
  const outsideText = !typst && /\.(tex|ltx)$/i.test(path) && range == null && inPreamble(docText, sel.from);
  const needs = $derived.by(() => {
    if (!code.trim()) return [];
    if (typst) return !raw && (mode === "numbered" || mode === "lines") && !numbersEquations(mainText) ? ['#set math.equation(numbering: "(1)")'] : [];
    if (!/\.(tex|ltx)$/i.test(path)) return [];
    if (preamble == null) return [];
    return [...new Set(findMissingPackages(finalText, preamble, preambleIncluded).map((m) => `\\usepackage{${m.pkg}}`))];
  });

  /** Rendered tiles, kept while the dialog is open. */
  const tiles = new Map<string, string>();
  function tile(b: Block): string {
    let html = tiles.get(b.id);
    if (html == null && math) {
      html = math.renderFormula(previewSource(b.latex), { display: false, slots: true, macros }).html ?? "";
      tiles.set(b.id, html);
    }
    return html ?? "";
  }
  /** What a tile shows as code: the LaTeX, or in a Typst file the Typst. */
  const codeOf = (b: Block) => (typst ? latexToTypst(b.latex).text : b.latex);

  onMount(() => {
    // The formula preview of the editor (hover) would stay on top of the builder.
    view?.dispatch({ effects: closeHoverTooltips });
    if (!math) loadMath().then((m) => (math = m));
    const onSel = () => {
      if (document.activeElement !== codeInput || !codeInput) return;
      from = codeInput.selectionStart;
      to = codeInput.selectionEnd;
    };
    document.addEventListener("selectionchange", onSel);
    // Esc while dragging puts the block back; it doesn't close the builder.
    const onEsc = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || !drag?.ghost) return;
      e.preventDefault();
      e.stopPropagation();
      cancelDrag();
    };
    window.addEventListener("keydown", onEsc, true);
    return () => {
      document.removeEventListener("selectionchange", onSel);
      window.removeEventListener("keydown", onEsc, true);
      cancelDrag();
    };
  });

  async function select(a: number, b: number, focus = false) {
    from = a;
    to = b;
    await tick();
    codeInput?.setSelectionRange(a, b);
    if (focus) codeInput?.focus();
  }

  function remember(id: string) {
    settings.formulaRecent = [id, ...settings.formulaRecent.filter((x) => x !== id)].slice(0, 24);
  }

  function toggleFavorite(id: string) {
    const favs = settings.formulaFavorites;
    settings.formulaFavorites = favs.includes(id) ? favs.filter((x) => x !== id) : [...favs, id];
  }

  function add(b: Block, undoStep = true) {
    error = "";
    if (undoStep) snapshot();
    const filling = activeSlot(code, from, to) != null;
    const e = insertBlock(code, from, to, b.latex);
    firstName ??= b.name;
    if (b.category === "Templates") firstName = b.name;
    if (!labelEdited) label = suggestLabel(firstName, ws.refs.labels.map((l) => l.name));
    code = e.code;
    remember(b.id);
    // A block without empty places filled one: go on to the next empty place.
    const next = filling && e.from === e.to ? nextSlot(code, e.to) : null;
    // With an empty box to fill, the keys go there, so typing fills the box that is
    // highlighted. Without one, the focus stays put, e.g. in the search for the next block.
    if (next != null) select(next, next + 1, true);
    else select(e.from, e.to, e.to > e.from);
  }

  // ---- Undo: the field's own undo doesn't know about blocks added or parts removed.
  type Snap = { code: string; from: number; to: number };
  let history: Snap[] = [];
  let future: Snap[] = [];
  let lastTyped = 0;
  /** Remembers the formula as it is now, before it changes. */
  function snapshot() {
    if (history.at(-1)?.code !== code) history.push({ code, from, to });
    if (history.length > 200) history.shift();
    future = [];
  }
  function undo() {
    const s = history.pop();
    if (!s) return;
    future.push({ code, from, to });
    code = s.code;
    select(s.from, s.to, true);
  }
  function redo() {
    const s = future.pop();
    if (!s) return;
    history.push({ code, from, to });
    code = s.code;
    select(s.from, s.to, true);
  }
  /** Typing: one undo step per burst of typing. */
  function beforeTyping() {
    if (Date.now() - lastTyped > 800) snapshot();
    lastTyped = Date.now();
  }

  // ---- Drag a block from the list onto the formula. It goes where the pointer points:
  //  - an empty box: fills it;
  //  - the middle of a part: goes around it (a root around b^2-4ac). Over a root's content
  //    that is inside the root, over the root sign around the whole root;
  //  - the left or right edge of a part: before or after it (again inside or outside);
  //  - beside the formula: the nearest place between its outermost parts, or start or end.
  // While dragging, a marker shows the place and the preview's foot shows the formula as it
  // will be, so no rule has to be known.
  // Pointer events, not HTML drag and drop: on Windows the app window takes the drops (files).
  /** Mouse and pen; on touch a drag would fight with scrolling the list, so blocks are tapped. */
  const canDrag = typeof matchMedia !== "undefined" && matchMedia("(pointer: fine)").matches;
  let drag: { b: Block; x: number; y: number; ghost: HTMLElement | null; tile: Element | null } | null = null;
  type Drop = { from: number; to: number; kind: "fill" | "wrap" | "before" | "after"; rect: DOMRect; script?: [number, number] };
  /** Where the dragged block would land, drawn over the preview. */
  let dropMark: { left: number; top: number; width: number; height: number; kind: Drop["kind"] } | null = $state(null);
  /** The formula as it would be after the drop. */
  let dropHtml = $state("");
  let dropKey = "";
  let dropBox: HTMLDivElement | undefined = $state();

  function dropAt(x: number, y: number): Drop | null {
    const root = previewBox;
    if (!root || !code.trim() || !stage) return null;
    const t = target(root, x, y);
    if (t?.classList.contains("kx-slot")) {
      const at = slots(code)[[...root.querySelectorAll(".kx-slot")].indexOf(t)];
      if (at != null) return { from: at, to: at + 1, kind: "fill", rect: t.getBoundingClientRect() };
    }
    if (t?.dataset.kxf) {
      const r = t.getBoundingClientRect();
      const f = Number(t.dataset.kxf);
      const e = Number(t.dataset.kxt);
      // The edges take a quarter each, at most 12 px; a small part keeps a middle of its own.
      const edge = Math.min(r.width * 0.25, 12);
      // An exponent or index (with its ^ or _) has nothing to go around: before or after it.
      const sign = code[f] === "^" || code[f] === "_";
      // The 2 of b^2 (no braces): whatever goes there stays in the exponent.
      const script: [number, number] | undefined = /[\^_]\s*$/.test(code.slice(0, f)) && code[f] !== "{" ? [f, e] : undefined;
      if (x < r.left + edge || (sign && x < r.left + r.width / 2)) return { from: f, to: f, kind: "before", rect: r, script };
      if (x > r.right - edge || sign) return { from: e, to: e, kind: "after", rect: r, script };
      return { from: f, to: e, kind: "wrap", rect: r, script };
    }
    // Beside the parts: the nearest gap between the outermost ones, or the start or the end.
    const whole = (stage.querySelector(".katex-html") ?? stage).getBoundingClientRect();
    let best: Drop = { from: 0, to: 0, kind: "before", rect: whole };
    let dist = Math.abs(x - whole.left);
    const consider = (pos: number, at: number, kind: Drop["kind"], rect: DOMRect) => {
      const d = Math.abs(x - at);
      if (d < dist) { dist = d; best = { from: pos, to: pos, kind, rect }; }
    };
    consider(code.length, whole.right, "after", whole);
    for (const el of stage.querySelectorAll<HTMLElement>("[data-kxf]")) {
      if (el.parentElement?.closest("[data-kxf]")) continue;
      const r = el.getBoundingClientRect();
      consider(Number(el.dataset.kxf), r.left, "before", r);
      consider(Number(el.dataset.kxt), r.right, "after", r);
    }
    return best;
  }

  // A result wider than the bar is scaled down to fit.
  $effect(() => {
    void dropHtml;
    const box = dropBox?.querySelector<HTMLElement>(".drop-formula");
    const k = box?.firstElementChild as HTMLElement | null;
    if (!box || !k) return;
    k.style.transformOrigin = "left center";
    k.style.transform = "";
    const f = box.clientWidth / k.scrollWidth;
    if (f < 1) k.style.transform = `scale(${f})`;
  });

  /** Shows where the block would land and what the formula would become. */
  function showDrop(b: Block, d: Drop | null, over: boolean) {
    if (!over) {
      dropMark = null;
      dropHtml = "";
      dropKey = "";
      return;
    }
    const key = d ? `${d.from}-${d.to}-${d.kind}-${d.script ?? ""}` : "end";
    if (d && previewBox) {
      const p = previewBox.getBoundingClientRect();
      const left = d.rect.left - p.left - previewBox.clientLeft;
      const top = d.rect.top - p.top - previewBox.clientTop;
      dropMark =
        d.kind === "before" || d.kind === "after"
          ? { left: (d.kind === "before" ? left : left + d.rect.width) - 1, top: top - 2, width: 2, height: d.rect.height + 4, kind: d.kind }
          : { left: left - 2, top: top - 2, width: d.rect.width + 4, height: d.rect.height + 4, kind: d.kind };
    } else dropMark = null;
    if (key === dropKey || !math) return;
    dropKey = key;
    const at = d ?? { from: code.length, to: code.length, script: undefined };
    const r = dropResult(code, at.from, at.to, b.latex, at.script);
    const opts = { display: true, slots: true, macros };
    // Without the highlight if that can't be drawn; a note rather than nothing if neither can.
    dropHtml =
      math.renderFormula(previewSource(r.marked), opts).html ??
      math.renderFormula(previewSource(r.edit.code), opts).html ??
      `<span class="warn">The result can't be shown here. Let go to see it in the code.</span>`;
  }
  /** A drag just ended on the tile it started from: its click adds nothing. */
  let dropped = false;

  function dragStart(e: PointerEvent, b: Block) {
    if (e.pointerType === "touch" || e.button !== 0) return;
    dropped = false;
    drag = { b, x: e.clientX, y: e.clientY, ghost: null, tile: e.currentTarget as Element | null };
  }

  /** Ends a drag without dropping (Esc, the dialog closing, the button let go outside the window). */
  function cancelDrag() {
    const d = drag;
    drag = null;
    if (!d?.ghost) return;
    d.ghost.remove();
    document.body.style.cursor = "";
    previewBox?.classList.remove("drop");
    showDrop(d.b, null, false);
  }

  function dragMove(e: PointerEvent) {
    if (!drag) return;
    // Let go where no pointerup arrived (outside the window).
    if (drag.ghost && e.buttons === 0) return cancelDrag();
    if (!drag.ghost) {
      if (Math.hypot(e.clientX - drag.x, e.clientY - drag.y) < 6) return;
      // The block under the pointer while it is dragged (on <body>: the dialog may be transformed).
      const g = document.createElement("div");
      g.className = "kx-drag-ghost";
      g.innerHTML = tile(drag.b);
      Object.assign(g.style, {
        position: "fixed", zIndex: "10000", pointerEvents: "none", padding: "6px 10px", fontSize: "18px",
        background: "var(--surface)", color: "var(--text)", border: "1px solid var(--accent)", borderRadius: "6px",
        boxShadow: "0 6px 20px rgba(0,0,0,.25)", opacity: "0.95",
      });
      document.body.append(g);
      document.body.style.cursor = "grabbing";
      drag.ghost = g;
    }
    drag.ghost.style.left = `${e.clientX + 12}px`;
    drag.ghost.style.top = `${e.clientY + 12}px`;
    const over = overPreview(e.clientX, e.clientY);
    previewBox?.classList.toggle("drop", over);
    // Over the formula the block would cover it; the marker and the result show it instead.
    drag.ghost.style.display = over ? "none" : "";
    showDrop(drag.b, over ? dropAt(e.clientX, e.clientY) : null, over);
  }

  function dragEnd(e: PointerEvent) {
    const d = drag;
    drag = null;
    if (!d?.ghost) return;
    d.ghost.remove();
    document.body.style.cursor = "";
    previewBox?.classList.remove("drop");
    showDrop(d.b, null, false);
    // Only then does a click follow that must not add the block a second time.
    const tile = (e.target as HTMLElement).closest?.(".tile");
    dropped = tile != null && tile === d.tile;
    if (!overPreview(e.clientX, e.clientY) || !previewBox) return;
    const at = dropAt(e.clientX, e.clientY);
    if (at?.script) {
      // Into an exponent without braces: the braces first (one undo step with the drop).
      snapshot();
      const [a, b] = at.script;
      const shift = (p: number) => (p < a ? p : p <= b ? p + 1 : p + 2);
      code = code.slice(0, a) + "{" + code.slice(a, b) + "}" + code.slice(b);
      from = shift(at.from);
      to = shift(at.to);
      add(d.b, false);
      return;
    }
    from = at ? at.from : code.length;
    to = at ? at.to : code.length;
    add(d.b);
  }

  function overPreview(x: number, y: number): boolean {
    const r = previewBox?.getBoundingClientRect();
    return !!r && x >= r.left && x <= r.right && y >= r.top && y <= r.bottom;
  }

  function tileClick(b: Block) {
    if (dropped) {
      dropped = false;
      return;
    }
    add(b);
  }

  /** Back to the search for the next block, from anywhere in the builder. */
  function toSearch() {
    searchInput?.focus();
    searchInput?.select();
  }

  function onQuery() {
    // A search looks through everything, not only the recently used.
    if (query && (category === "Recent" || category === "Favorites")) category = "All";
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

  /** What is selected in the code, shortened for the bar above the preview. */
  const selection = $derived.by(() => {
    if (to <= from) return null;
    const t = code.slice(from, to).replace(/\s+/g, " ").trim();
    return t.length > 40 ? t.slice(0, 38) + "…" : t;
  });

  /** Selects the part around the selection: a fraction's numerator → the fraction → … */
  function larger() {
    const p = enclosingPiece(code, from, to);
    if (p) select(p.from, p.to, true);
    else select(0, code.length, true);
  }

  /** Removes the selected part: an argument becomes an empty box, a block goes. */
  function remove() {
    snapshot();
    const r = removePiece(code, from, to);
    code = r.code;
    select(r.from, r.to, true);
  }

  function codeKey(e: KeyboardEvent) {
    // Delete on a selected part: the same as the Remove button (a fraction's part
    // becomes an empty box instead of leaving \frac{}{2}).
    const del = (e.key === "Delete" || e.key === "Backspace") && !e.ctrlKey && !e.altKey && !e.metaKey;
    if (del && to > from) {
      const r = removePiece(code, from, to);
      if (r.code === code) {
        // An empty box stays as it is: no undo step that undoes nothing.
        e.preventDefault();
        return;
      }
      snapshot();
      lastTyped = Date.now();
      if (r.code !== code.slice(0, from) + code.slice(to)) {
        e.preventDefault();
        code = r.code;
        select(r.from, r.to);
      }
      return;
    }
    // A brace would go and break the formula: select the part it belongs to
    // instead, so the next press removes all of it and nothing is left half.
    if (del) {
      const at = e.key === "Backspace" ? from - 1 : from;
      if (code[at] === "{" || code[at] === "}") {
        const p = enclosingPiece(code, at, at + 1);
        if (p) {
          e.preventDefault();
          select(p.from, p.to);
        }
      }
      return;
    }
    if (e.key !== "Tab" || e.ctrlKey || e.altKey || e.metaKey) return;
    const at = e.shiftKey ? nextSlot(code, from, true) : nextSlot(code, from === to ? to : from + 1);
    // No empty place left that way: Tab leaves the field as usual.
    if (at == null) return;
    e.preventDefault();
    e.stopPropagation();
    select(at, at + 1);
  }

  /** Within this many pixels of an empty box, a click counts as one on the box. */
  const NEAR = 24;
  /** … and within this many of a filled part, on one. */
  const NEAR_PIECE = 12;

  /** What a click at (x, y) in the preview means: an empty box, or a filled piece. */
  function target(root: HTMLElement, x: number, y: number): HTMLElement | null {
    // By geometry, not by the element under the pointer: KaTeX lays empty
    // spans over exponents and indices, which would hide them from a click.
    const inside = (r: DOMRect) => x >= r.left - 1 && x <= r.right + 1 && y >= r.top - 1 && y <= r.bottom + 1;
    for (const box of root.querySelectorAll<HTMLElement>(".kx-slot")) if (inside(box.getBoundingClientRect())) return box;
    let piece: HTMLElement | null = null;
    let area = Infinity;
    for (const el of root.querySelectorAll<HTMLElement>("[data-kxf]")) {
      const r = el.getBoundingClientRect();
      if (inside(r) && r.width * r.height < area) {
        area = r.width * r.height;
        piece = el;
      }
    }
    if (piece) return piece;
    // Beside a part (small ones are easy to miss): the nearest part, the smallest of equals.
    let near: HTMLElement | null = null;
    let nearDist = NEAR_PIECE;
    for (const el of root.querySelectorAll<HTMLElement>("[data-kxf]")) {
      const r = el.getBoundingClientRect();
      const d = Math.hypot(Math.max(r.left - x, 0, x - r.right), Math.max(r.top - y, 0, y - r.bottom));
      if (d < nearDist || (d === nearDist && near && r.width * r.height < near.getBoundingClientRect().width * near.getBoundingClientRect().height)) {
        nearDist = d;
        near = el;
      }
    }
    let best: HTMLElement | null = null;
    let dist = NEAR;
    for (const box of root.querySelectorAll<HTMLElement>(".kx-slot")) {
      const r = box.getBoundingClientRect();
      const d = Math.hypot(Math.max(r.left - x, 0, x - r.right), Math.max(r.top - y, 0, y - r.bottom));
      if (d <= dist) { dist = d; best = box; }
    }
    return best ?? near;
  }

  // ---- Zoom and pan: wheel or pinch zooms around the pointer, dragging moves the formula.
  const ZOOM_MIN = 0.25;
  const ZOOM_MAX = 6;
  let zoom = $state(1);
  let panX = $state(0);
  let panY = $state(0);
  let previewBox: HTMLDivElement | undefined = $state();
  let stage: HTMLDivElement | undefined = $state();
  /** Pointers down on the preview, and where the gesture started. */
  const pointers = new Map<number, { x: number; y: number }>();
  let gesture: { x: number; y: number; panX: number; panY: number; dist: number; zoom: number } | null = null;
  let dragging = $state(false);
  /** A drag ended on this pointer-up: the click that follows selects nothing. */
  let dragged = false;
  /** Zoomed or moved by hand: the view stays as it is while the formula changes. */
  let byHand = false;

  /** Zoom to `z`, keeping the point (x, y) of the window where it is. */
  function zoomAt(z: number, x?: number, y?: number) {
    byHand = true;
    z = Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, z));
    const r = previewBox?.getBoundingClientRect();
    const px = r && x != null ? x - (r.left + r.width / 2) : 0;
    const py = r && y != null ? y - (r.top + r.height / 2) : 0;
    panX = px - ((px - panX) * z) / zoom;
    panY = py - ((py - panY) * z) / zoom;
    zoom = z;
  }

  /** The whole formula in view: smaller when it is wider than the preview, never larger than normal. */
  function fit() {
    byHand = false;
    panX = panY = 0;
    zoom = 1;
    if (!previewBox || !stage) return;
    const w = stage.offsetWidth;
    const h = stage.offsetHeight;
    const room = previewBox.clientWidth - 24;
    const roomY = previewBox.clientHeight - 24;
    zoom = Math.max(ZOOM_MIN, Math.min(1, room / Math.max(w, 1), roomY / Math.max(h, 1)));
  }

  // A formula that grows wider than the preview is shrunk to fit, unless the view was set by hand.
  $effect(() => {
    void preview?.html;
    if (!byHand) tick().then(fit);
  });

  function previewWheel(e: WheelEvent) {
    if (!code.trim()) return;
    e.preventDefault();
    zoomAt(zoom * Math.exp(-e.deltaY * (e.deltaMode === 1 ? 0.05 : 0.0015)), e.clientX, e.clientY);
  }

  function previewDown(e: PointerEvent) {
    if (!code.trim() || (e.pointerType === "mouse" && e.button !== 0)) return;
    if ((e.target as HTMLElement).closest(".zoom")) return;
    pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
    const pts = [...pointers.values()];
    const cx = pts.reduce((a, p) => a + p.x, 0) / pts.length;
    const cy = pts.reduce((a, p) => a + p.y, 0) / pts.length;
    const dist = pts.length > 1 ? Math.hypot(pts[0].x - pts[1].x, pts[0].y - pts[1].y) : 0;
    gesture = { x: cx, y: cy, panX, panY, dist, zoom };
    dragged = false;
  }

  function previewPointerMove(e: PointerEvent) {
    if (!pointers.has(e.pointerId) || !gesture) return;
    pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
    const pts = [...pointers.values()];
    const cx = pts.reduce((a, p) => a + p.x, 0) / pts.length;
    const cy = pts.reduce((a, p) => a + p.y, 0) / pts.length;
    if (!dragging && Math.hypot(cx - gesture.x, cy - gesture.y) < 4 && pts.length < 2) return;
    if (!dragging) {
      dragging = true;
      (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    }
    if (pts.length > 1 && gesture.dist > 0) {
      const d = Math.hypot(pts[0].x - pts[1].x, pts[0].y - pts[1].y);
      zoomAt(gesture.zoom * (d / gesture.dist), cx, cy);
      gesture = { ...gesture, zoom, dist: d, panX, panY, x: cx, y: cy };
    } else {
      byHand = true;
      panX = gesture.panX + cx - gesture.x;
      panY = gesture.panY + cy - gesture.y;
    }
  }

  function previewUp(e: PointerEvent) {
    if (!pointers.delete(e.pointerId)) return;
    if (dragging) dragged = true;
    if (pointers.size === 0) {
      dragging = false;
      gesture = null;
    } else {
      // One finger left after a pinch: go on moving from here.
      const [p] = pointers.values();
      gesture = { x: p.x, y: p.y, panX, panY, dist: 0, zoom };
    }
  }

  function previewClick(e: MouseEvent) {
    if (dragged) {
      dragged = false;
      return;
    }
    if ((e.target as HTMLElement).closest(".zoom")) return;
    const root = e.currentTarget as HTMLElement;
    const t = target(root, e.clientX, e.clientY);
    if (t?.classList.contains("kx-slot")) {
      const at = slots(code)[[...root.querySelectorAll(".kx-slot")].indexOf(t)];
      if (at != null) return select(at, at + 1, true);
    } else if (t) {
      // A filled piece: select its text in the code, so typing replaces it.
      return select(Number(t.dataset.kxf), Number(t.dataset.kxt), true);
    }
    codeInput?.focus();
  }

  /** Shows what a click would take. */
  let hot: HTMLElement | null = null;
  function previewMove(e: MouseEvent) {
    if (dragging) return;
    const t = target(e.currentTarget as HTMLElement, e.clientX, e.clientY);
    if (t === hot) return;
    hot?.classList.remove("kx-hot");
    t?.classList.add("kx-hot");
    hot = t;
  }
  function previewLeave() {
    hot?.classList.remove("kx-hot");
    hot = null;
  }

  /** Leave the formula at the cursor as it is and build a new piece to go into it. */
  function newPiece() {
    snapshot();
    editing = false;
    code = "";
    select(0, 0);
    searchInput?.focus();
  }

  function insert() {
    if (!code.trim() && !editing) {
      error = "Choose a block or type a formula first.";
      searchInput?.focus();
      return;
    }
    if (!view) return;
    // The text may have changed under the dialog (an AI assistant, a reload).
    const unchanged = view.state.doc.toString() === docText;
    if (editing && edited && range) {
      if (!unchanged) {
        error = "The document changed while the builder was open. Close it and open it again on the formula.";
        return;
      }
      const text = edited.restore(code);
      view.dispatch({ changes: { from: range.innerFrom, to: range.innerTo, insert: text }, selection: { anchor: range.innerFrom + text.length }, scrollIntoView: true, userEvent: "input.formula" });
      finish();
      return;
    }
    if (outsideText) {
      error = "A formula can't go before \\begin{document}. Close the builder, click into your text and open it again.";
      return;
    }
    const a = unchanged ? sel.from : view.state.selection.main.from;
    const b = unchanged ? sel.to : view.state.selection.main.to;
    const line = view.state.doc.lineAt(a);
    const endLine = view.state.doc.lineAt(b);
    const around = { label, before: line.text.slice(0, a - line.from), after: endLine.text.slice(b - endLine.from) };
    let text: string, selFrom: number, selTo: number;
    if (inTypst) {
      const t = typstFormulaText(inTypst.lines, raw ? "raw" : mode, around);
      ({ text } = t);
      selFrom = a + t.from;
      selTo = a + t.to;
    } else {
      const t = formulaText(code, raw ? "raw" : mode, around);
      text = t.text;
      selFrom = selTo = a + t.cursor;
    }
    if (raw) {
      // Into a formula as it is: not grown together with what stands beside it.
      const now = view.state.doc;
      const p = padPiece(text, now.sliceString(Math.max(0, a - 40), a), now.sliceString(b, b + 1), typst);
      text = p.text;
      selFrom += p.shift;
      selTo += p.shift;
    }
    view.dispatch({ changes: { from: a, to: b, insert: text }, selection: { anchor: selFrom, head: selTo }, scrollIntoView: true, userEvent: "input.formula" });
    if (!raw) settings.formulaMode = mode;
    finish();
  }

  function finish() {
    const add = needs;
    ui.formula = false;
    view?.focus();
    for (const n of add) {
      const pkg = /^\\usepackage\{(.+)\}$/.exec(n);
      if (pkg) ws.addPackage(pkg[1]);
      else ws.addTypstRule(n);
    }
  }

  /** A text field other than the formula's code: Ctrl+Z there undoes typing in that field. */
  const ownUndo = (t: EventTarget | null) => t !== codeInput && (t instanceof HTMLInputElement || t instanceof HTMLTextAreaElement);

  function keydown(e: KeyboardEvent) {
    if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      insert();
    } else if ((e.ctrlKey || e.metaKey) && !e.altKey && !ownUndo(e.target) && (e.key.toLowerCase() === "z" || e.key.toLowerCase() === "y")) {
      // The builder's own undo (the search and label fields keep their usual one).
      e.preventDefault();
      e.stopPropagation();
      if (e.key.toLowerCase() === "y" || e.shiftKey) redo();
      else undo();
    } else if (e.key.toLowerCase() === "f" && (e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey) {
      // Not the editor's find: the builder is in front.
      e.preventDefault();
      e.stopPropagation();
      toSearch();
    }
  }
</script>

<svelte:window onpointermove={dragMove} onpointerup={dragEnd} onpointercancel={dragEnd} />

<Modal title={editing ? "Edit formula" : "Insert formula"} width={940} onClose={() => (ui.formula = false)}>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="body" onkeydown={keydown}>
    <section class="find" aria-label="Building blocks">
      <label class="search">
        <Search size={15} aria-hidden="true" />
        <input
          class="input"
          bind:this={searchInput}
          bind:value={query}
          oninput={onQuery}
          onkeydown={searchKey}
          placeholder="Search: fraction, root, sum, approx, arrow …"
          aria-label="Search building blocks"
          aria-describedby="fx-search-hint"
          spellcheck="false"
          autocomplete="off"
        />
      </label>
      <p id="fx-search-hint" class="hint">Enter adds the first block, then type to fill its box · ↓ moves into the list · ☆ keeps a block under Favorites</p>
      <div class="cats" role="radiogroup" aria-label="Category" tabindex="-1" onkeydown={radioKeys}>
        {#each chips as c (c)}
          <button type="button" role="radio" class="chip" aria-checked={category === c} tabindex={category === c ? 0 : -1} onclick={() => (category = c)}>{c}</button>
        {/each}
      </div>
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="grid" bind:this={grid} onkeydown={gridKey}>
        {#each shown as b (b.id)}
          {@const fav = settings.formulaFavorites.includes(b.id)}
          {@const hint = matchHint(query, b)}
          <div class="tile-wrap">
            <button
              type="button"
              class="tile"
              title="{b.name} — {codeOf(b)}{canDrag ? ' · drag it onto a box or a part of your formula' : ''}"
              onclick={() => tileClick(b)}
              onpointerdown={(e) => dragStart(e, b)}
            >
              <span class="tile-math" aria-hidden="true">{@html tile(b)}</span>
              <span class="tile-name">{#each hint as p, i (i)}{#if p.hit}<mark>{p.text}</mark>{:else}{p.text}{/if}{/each}</span>
              <code class="tile-cmd" aria-hidden="true">{codeOf(b)}</code>
            </button>
            <button type="button" class="star" class:on={fav} aria-pressed={fav} aria-label="{fav ? 'Remove from' : 'Add to'} favorites: {b.name}" title={fav ? "Remove from favorites" : "Add to favorites"} onclick={() => toggleFavorite(b.id)}>
              <Star size={13} fill={fav ? "currentColor" : "none"} />
            </button>
          </div>
        {:else}
          <p class="none">
            {#if category === "Recent" || category === "Favorites"}Nothing here yet.{:else}Nothing found for “{query}”. Try another word, or type the formula on the right.{/if}
          </p>
        {/each}
      </div>
    </section>

    <section class="build" aria-label="Your formula">
      {#if editing}
        <p class="note">Editing the formula on line {editLine}. <button type="button" class="link" onclick={newPiece}>Insert a new piece at the cursor instead</button></p>
      {/if}
      <div class="label-row">
        <span class="section-label">Your formula</span>
        {#if selection}
          <!-- Buttons that keep the code's selection: mousedown doesn't take the focus. -->
          <span class="pick">
            <span class="muted small">Selected</span>
            <code class="pick-code" title={code.slice(from, to)}>{selection}</code>
            <button type="button" class="btn small ghost" onmousedown={(e) => e.preventDefault()} onclick={larger} title="Select the part around it">Larger</button>
            <button type="button" class="btn small ghost" onmousedown={(e) => e.preventDefault()} onclick={remove} title="Remove it (Delete). A part of a block becomes an empty box.">Remove</button>
          </span>
        {:else if empty}
          <span class="muted small">{empty} empty {empty === 1 ? "box" : "boxes"} · Tab goes to the next</span>
        {/if}
      </div>
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div
        class="preview"
        class:placeholder={!code.trim()}
        class:dragging
        bind:this={previewBox}
        onclick={previewClick}
        onmousemove={previewMove}
        onmouseleave={previewLeave}
        onwheel={previewWheel}
        onpointerdown={previewDown}
        onpointermove={previewPointerMove}
        onpointerup={previewUp}
        onpointercancel={previewUp}
      >
        {#if !code.trim()}
          Pick a block, or type LaTeX below.
        {:else}
          <div class="stage" bind:this={stage} style:transform="translate({panX}px, {panY}px) scale({zoom})">
            {#if preview?.html}
              {@html preview.html}
            {:else if preview?.error}
              <span class="warn">The preview can't show this: {preview.error}</span>
            {:else}
              <span class="spinner"></span>
            {/if}
          </div>
          <div class="zoom" role="group" aria-label="Zoom">
            <button type="button" class="icon-btn" aria-label="Zoom out" title="Zoom out (or turn the mouse wheel)" onclick={() => zoomAt(zoom / 1.25)}><ZoomOut size={14} /></button>
            <span class="zoom-level" aria-live="polite">{Math.round(zoom * 100)}%</span>
            <button type="button" class="icon-btn" aria-label="Zoom in" title="Zoom in (or turn the mouse wheel)" onclick={() => zoomAt(zoom * 1.25)}><ZoomIn size={14} /></button>
            <button type="button" class="icon-btn" aria-label="Fit the formula into view" title="Fit into view" onclick={fit}><Shrink size={14} /></button>
          </div>
        {/if}
        {#if dropMark}
          <div
            class="drop-mark {dropMark.kind}"
            style:left="{dropMark.left}px"
            style:top="{dropMark.top}px"
            style:width="{dropMark.width}px"
            style:height="{dropMark.height}px"
          ></div>
        {/if}
      </div>
      <label class="code">
        {#if dropHtml}
          <!-- While a block is dragged: the formula as it will be, over the code (not needed then). -->
          <div class="drop-result" bind:this={dropBox}>
            <span class="section-label">When you let go</span>
            <div class="drop-formula">{@html dropHtml}</div>
          </div>
        {/if}
        <span class="section-label">LaTeX{#if typst}<span class="muted small">&nbsp;· written as Typst when inserted</span>{/if}</span>
        <textarea
          class="input"
          bind:this={codeInput}
          bind:value={code}
          onkeydown={codeKey}
          onbeforeinput={beforeTyping}
          rows="3"
          spellcheck="false"
          autocomplete="off"
          aria-describedby="fx-code-hint"
          placeholder={"\\frac{a}{b}"}
        ></textarea>
      </label>
      <p id="fx-code-hint" class="hint">Click a box or a part in the preview to change it · Tab goes to the next box · {fmt("Mod+F")} searches for the next block</p>

      {#if raw}
        <p class="note">The cursor is inside a formula, so this goes in there as it is.</p>
      {:else if !editing}
        <div class="seg modes" role="radiogroup" aria-label="Insert as" tabindex="-1" onkeydown={radioKeys}>
          {#each MODES as m (m.id)}
            <button type="button" role="radio" aria-checked={mode === m.id} tabindex={mode === m.id ? 0 : -1} title={m.title} onclick={() => (mode = m.id)}>{m.label}</button>
          {/each}
        </div>
        {#if mode === "numbered" || mode === "lines"}
          <label class="lbl">
            <span>Label</span>
            <input class="input" bind:value={label} oninput={() => (labelEdited = true)} placeholder="eq:energy" spellcheck="false" />
            <span class="muted small">Refer to it with <code>{typst ? `@${label || "…"}` : `\\eqref{${label || "…"}}`}</code></span>
          </label>
        {/if}
      {/if}
      {#if outsideText}
        <p class="note warn">The cursor is before <code>\begin&#123;document&#125;</code>, where a formula would stop the document from compiling. Close the builder and click into your text first.</p>
      {/if}
      {#if needs.length}
        <p class="note">Needs {#each needs as n, i}{i ? ", " : ""}<code>{n}</code>{/each}{ws.mainFile ? ` — added to ${typst ? "the top of" : "the preamble of"} the main file when you insert.` : ". Add it to the main file."}</p>
      {/if}
      {#if inTypst?.unknown.length}
        <p class="note warn">Typst has no {inTypst.unknown.join(", ")}: written by name, so check it after inserting.</p>
      {/if}
      <details class="result" open={typst}>
        <summary>What goes into the document</summary>
        <pre>{finalText}</pre>
      </details>
      {#if error}<p class="error" role="alert">{error}</p>{/if}
      <div class="foot">
        <button type="button" class="btn ghost" onclick={() => (ui.formula = false)}>Cancel</button>
        <button type="button" class="btn primary" onclick={insert} title="{editing ? 'Update' : 'Insert'} ({fmt('Mod+Enter')})">{editing ? "Update formula" : "Insert"}</button>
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
  .tile-wrap {
    position: relative;
    min-width: 0;
  }
  .tile {
    width: 100%;
    height: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    min-width: 0;
    padding: var(--space-2) var(--space-2) var(--space-1_5);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--surface);
    color: var(--text);
    text-align: center;
    cursor: pointer;
    user-select: none;
    transition: border-color var(--dur-fast) var(--ease);
  }
  .tile:hover,
  .tile:focus-visible {
    border-color: var(--accent);
  }
  .tile:active {
    background: var(--pressed);
  }
  .star {
    position: absolute;
    top: 3px;
    right: 3px;
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    padding: 0;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
    opacity: 0;
    transition: opacity var(--dur-fast) var(--ease);
  }
  .tile-wrap:hover .star,
  .star:focus-visible,
  .star.on {
    opacity: 1;
  }
  .star:hover {
    background: var(--hover);
    color: var(--text);
  }
  .star.on {
    color: var(--accent);
  }
  @media (hover: none) {
    .star {
      opacity: 1;
    }
  }
  .link {
    padding: 0;
    border: none;
    background: none;
    color: var(--accent);
    font: inherit;
    text-decoration: underline;
    cursor: pointer;
  }
  .tile-math {
    /* The formula is what one looks for: large, in the middle. */
    width: 100%;
    min-height: 48px;
    display: flex;
    align-items: center;
    justify-content: center;
    margin-bottom: 2px;
    border-radius: var(--radius-sm);
    background: var(--editor-bg, var(--surface-2));
    font-size: 19px;
    overflow: hidden;
    white-space: nowrap;
  }
  .tile-name {
    max-width: 100%;
    font-size: var(--text-xs);
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .tile-name mark {
    padding: 0 1px;
    border-radius: 2px;
    background: var(--accent-soft);
    color: inherit;
    font-weight: 600;
  }
  .tile-cmd {
    max-width: 100%;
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
  .label-row .section-label {
    white-space: nowrap;
  }
  .label-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: var(--space-2);
    min-height: 26px;
  }
  .pick {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    min-width: 0;
  }
  .pick .btn {
    height: 24px;
    padding: 0 var(--space-2);
    font-size: var(--text-xs);
  }
  .pick-code {
    min-width: 0;
    max-width: 16em;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--text-xs);
  }
  .small {
    font-size: var(--text-xs);
  }
  .preview {
    position: relative;
    touch-action: none;
    user-select: none;
    display: flex;
    align-items: center;
    justify-content: center;
    /* Takes the room the column has left, so the formula is shown large. */
    flex: 1 1 180px;
    min-height: 170px;
    padding: var(--space-3);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--editor-bg, var(--surface));
    font-size: 21px;
    overflow: hidden;
    cursor: grab;
  }
  .preview.dragging {
    cursor: grabbing;
  }
  .preview.placeholder {
    cursor: default;
  }
  .stage {
    flex: none;
    transform-origin: center;
  }
  .drop-mark {
    position: absolute;
    z-index: 2;
    pointer-events: none;
    border-radius: 3px;
  }
  .drop-mark.fill,
  .drop-mark.wrap {
    outline: 2px solid var(--accent);
    background: color-mix(in srgb, var(--accent) 10%, transparent);
  }
  .drop-mark.before,
  .drop-mark.after {
    background: var(--accent);
  }
  .code {
    position: relative;
  }
  .drop-result {
    position: absolute;
    z-index: 3;
    inset: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 0 0 2px;
    background: var(--surface);
    pointer-events: none;
  }
  .drop-formula {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    padding: 2px var(--space-2);
    border: 1px solid var(--accent);
    border-radius: var(--radius-sm);
    background: var(--editor-bg, var(--surface));
    overflow: hidden;
    font-size: 17px;
  }
  .drop-formula > :global(*) {
    flex: none;
  }
  .drop-formula :global(.katex-display) {
    margin: 0;
    text-align: left;
  }
  .drop-formula :global(.katex-display > .katex) {
    text-align: left;
  }
  .drop-formula :global(.kx-new) {
    border-radius: 2px;
    background: var(--accent-soft);
    outline: 1.5px solid var(--accent);
  }
  .drop-formula :global(.kx-slot) {
    display: inline-block;
    outline: 1px dashed var(--text-muted);
    outline-offset: -1px;
  }
  .zoom {
    position: absolute;
    right: 4px;
    bottom: 4px;
    display: flex;
    align-items: center;
    gap: 1px;
    padding: 1px;
    border-radius: var(--radius-sm);
    background: color-mix(in srgb, var(--surface) 85%, transparent);
    font-size: var(--text-xs);
    color: var(--text-muted);
    cursor: default;
  }
  .zoom .icon-btn {
    width: 24px;
    height: 24px;
  }
  .zoom-level {
    min-width: 3.2em;
    text-align: center;
    font-variant-numeric: tabular-nums;
  }
  .preview.placeholder {
    font-size: var(--text-sm);
    color: var(--text-muted);
  }
  .preview :global(.katex-display) {
    margin: 0;
  }
  .grid :global(.kx-slot) {
    /* Quiet places to fill: in a tile they only show the shape. */
    display: inline-block;
    border-radius: 2px;
    outline: 1px solid color-mix(in srgb, var(--text) 40%, transparent);
    outline-offset: -1.5px;
    background: color-mix(in srgb, var(--accent) 8%, transparent);
  }
  .preview :global(.kx-slot) {
    display: inline-block;
    outline: 1.5px dashed var(--text-faint, var(--text-muted));
    outline-offset: -1px;
    border-radius: 2px;
  }
  .preview:global(.drop) {
    border-color: var(--accent);
    box-shadow: inset 0 0 0 1px var(--accent);
  }
  .preview :global(.kx-slot) {
    cursor: pointer;
  }
  .preview :global(.kx-slot.kx-hot) {
    outline-color: var(--accent);
    background: var(--accent-soft);
  }
  .preview :global([data-kxf]) {
    border-radius: 3px;
  }
  .preview :global([data-kxf].kx-hot) {
    background: var(--accent-soft);
    cursor: pointer;
  }
  .preview :global(.kx-picked) {
    outline: 1.5px solid var(--accent);
    outline-offset: 1px;
    border-radius: 3px;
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
