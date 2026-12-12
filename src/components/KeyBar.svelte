<script lang="ts">
  // A row of keys above the on-screen keyboard (Android): the characters
  // LaTeX and Typst need all the time but phone keyboards hide.
  import Undo2 from "@lucide/svelte/icons/undo-2";
  import Redo2 from "@lucide/svelte/icons/redo-2";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import { undo, redo, indentMore } from "@codemirror/commands";
  import { acceptCompletion } from "@codemirror/autocomplete";
  import { ws } from "../lib/workspace.svelte";
  import { ui } from "../lib/commands.svelte";

  const typst = $derived(/\.typ$/i.test(ws.active ?? ""));

  /** text to insert; `|` marks where the cursor goes. */
  const latexKeys = ["\\", "{|}", "$|$", "[|]", "(|)", "_", "^", "&", "%", "~", "\\\\", "#", "=", "*", "@", "<", ">", "\"", "'"];
  const typstKeys = ["#", "=", "*|*", "_|_", "$|$", "[|]", "(|)", "{|}", "@", "<", ">", "-", "+", "/", "\\", "\"", "'", "%"];
  const keys = $derived(typst ? typstKeys : latexKeys);

  function insert(k: string) {
    const view = ws.editor?.view;
    if (!view) return;
    const at = k.indexOf("|");
    const text = k.replace("|", "");
    const { from, to } = view.state.selection.main;
    const selected = view.state.sliceDoc(from, to);
    // With a selection, wrap it: {selected}, $selected$ …
    const insertText = at >= 0 && selected ? text.slice(0, at) + selected + text.slice(at) : text;
    const cursor = from + (at >= 0 ? (selected ? insertText.length : at) : text.length);
    view.dispatch({ changes: { from, to, insert: insertText }, selection: { anchor: cursor }, scrollIntoView: true, userEvent: "input" });
    view.focus();
  }

  function run(cmd: (v: NonNullable<typeof ws.editor>["view"]) => boolean) {
    const view = ws.editor?.view;
    if (!view) return;
    cmd(view);
    view.focus();
  }

  /** The Tab key phone keyboards don't have: takes the highlighted suggestion while the list is open, indents otherwise. */
  const tab = (view: NonNullable<typeof ws.editor>["view"]) => acceptCompletion(view) || indentMore(view);

  function move(delta: number) {
    const view = ws.editor?.view;
    if (!view) return;
    const pos = Math.max(0, Math.min(view.state.doc.length, view.state.selection.main.head + delta));
    view.dispatch({ selection: { anchor: pos }, scrollIntoView: true });
    view.focus();
  }

  // Keep the editor focused (and the keyboard open) while tapping keys.
  const keep = (e: PointerEvent) => e.preventDefault();
</script>

<div class="keybar" role="toolbar" aria-label="Extra keys">
  <button class="k icon" onpointerdown={keep} onclick={() => run(undo)} aria-label="Undo"><Undo2 size={16} /></button>
  <button class="k icon" onpointerdown={keep} onclick={() => run(redo)} aria-label="Redo"><Redo2 size={16} /></button>
  <button class="k" onpointerdown={keep} onclick={() => run(tab)} aria-label="Accept suggestion or indent">⇥</button>
  <button class="k icon" onpointerdown={keep} onclick={() => move(-1)} aria-label="Cursor left"><ArrowLeft size={16} /></button>
  <button class="k icon" onpointerdown={keep} onclick={() => move(1)} aria-label="Cursor right"><ArrowRight size={16} /></button>
  {#if /\.(tex|ltx|typ)$/i.test(ws.active ?? "")}
    <button class="k" onclick={() => (ui.formula = true)} aria-label="Insert formula (formula builder)">∑</button>
  {/if}
  <span class="sep" aria-hidden="true"></span>
  {#each keys as k}
    <button class="k mono" onpointerdown={keep} onclick={() => insert(k)} aria-label="Insert {k.replace('|', '')}">{k.replace("|", "")}</button>
  {/each}
</div>

<style>
  .keybar {
    flex: none;
    display: flex;
    align-items: center;
    gap: var(--space-1);
    padding: var(--space-1) var(--space-1_5);
    overflow-x: auto;
    scrollbar-width: none;
    background: var(--surface-2);
    border-top: 1px solid var(--border);
  }
  .keybar::-webkit-scrollbar {
    display: none;
  }
  .k {
    flex: none;
    min-width: 40px;
    height: 38px;
    padding: 0 var(--space-2);
    display: grid;
    place-items: center;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
    color: var(--text);
    font-size: var(--text-lg);
    cursor: pointer;
    touch-action: manipulation;
  }
  .k:active {
    background: var(--pressed);
  }
  .mono {
    font-family: var(--font-mono, monospace);
  }
  .sep {
    flex: none;
    width: 1px;
    height: 24px;
    background: var(--border-strong);
    margin: 0 var(--space-0_5);
  }
</style>
