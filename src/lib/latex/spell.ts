// Spell checking in the editor: misspelled words get a wavy underline,
// right-click (or Mod+.) on one opens suggestions. The checking itself runs in
// the backend (core::spell), off the UI thread; the editor only sends the text
// after a short pause in typing and draws what comes back.

import { StateEffect, StateField, type Extension } from "@codemirror/state";
import { Decoration, EditorView, ViewPlugin, keymap, type DecorationSet, type ViewUpdate } from "@codemirror/view";
import type { SpellLang, SpellResult } from "../types";

export interface SpellWord {
  text: string;
  from: number;
  to: number;
  language: SpellLang;
}

export interface SpellHost {
  /** Checks a file's text; null when spell checking is off. */
  spellCheck(path: string, text: string): Promise<SpellResult | null>;
  /** Opens the suggestions menu for a misspelled word at screen position x, y. */
  spellMenu(x: number, y: number, word: SpellWord, view: EditorView): void;
}

/** Pause in typing before the text is checked again. */
const DELAY_MS = 350;

const setSpelling = StateEffect.define<{ ranges: [number, number][]; other: [number, number][]; language: SpellLang | null; held: [number, number] | null }>();
/** Asks for a new check, e.g. after a word was added to the dictionary. */
export const recheckSpelling = StateEffect.define<null>();

const mark = Decoration.mark({ class: "cm-misspelled" });
/** In a passage of the document's other language: suggestions come from that dictionary. */
const markOther = Decoration.mark({ class: "cm-misspelled", otherLanguage: true });
const otherLanguage = (l: SpellLang): SpellLang => (l === "de-DE" ? "en-US" : "de-DE");

interface SpellState {
  deco: DecorationSet;
  language: SpellLang | null;
  /** The word just being typed: underlined only once the cursor leaves it. */
  held: [number, number] | null;
  heldOther: boolean;
}

const spellField = StateField.define<SpellState>({
  create: () => ({ deco: Decoration.none, language: null, held: null, heldOther: false }),
  update(v, tr) {
    let { deco, language, held, heldOther } = v;
    deco = deco.map(tr.changes);
    if (held && tr.docChanged) {
      // Typing on in (or right after) the held word: forget it until the next check.
      const [f, t] = held;
      let touched = false;
      tr.changes.iterChangedRanges((fromA, toA) => { if (fromA <= t && toA >= f) touched = true; });
      held = touched ? null : [tr.changes.mapPos(f), tr.changes.mapPos(t)];
    }
    for (const e of tr.effects) {
      if (!e.is(setSpelling)) continue;
      const len = tr.state.doc.length;
      language = e.value.language;
      held = e.value.held;
      const other = new Set(e.value.other.map(([f, t]) => `${f}:${t}`));
      heldOther = held != null && other.has(`${held[0]}:${held[1]}`);
      deco = Decoration.set(e.value.ranges.filter(([f, t]) => f < t && t <= len).map(([f, t]) => (other.has(`${f}:${t}`) ? markOther : mark).range(f, t)));
    }
    if (tr.docChanged) {
      // A corrected word loses its underline right away.
      tr.changes.iterChangedRanges((_fa, _ta, fromB, toB) => {
        deco = deco.update({ filter: (f, t) => t < fromB || f > toB, filterFrom: fromB, filterTo: toB });
      });
    }
    if (held && !tr.docChanged && tr.selection) {
      const head = tr.state.selection.main.head;
      if (head < held[0] || head > held[1]) {
        deco = deco.update({ add: [(heldOther ? markOther : mark).range(held[0], held[1])] });
        held = null;
      }
    }
    return { deco, language, held, heldOther };
  },
  provide: (f) => EditorView.decorations.from(f, (v) => v.deco),
});

/** The misspelled word at `pos`, if any. */
function wordAt(view: EditorView, pos: number): SpellWord | null {
  const { deco, language } = view.state.field(spellField);
  if (!language) return null;
  let hit: SpellWord | null = null;
  deco.between(pos, pos, (from, to, value) => {
    hit = { text: view.state.sliceDoc(from, to), from, to, language: value.spec.otherLanguage ? otherLanguage(language) : language };
    return false;
  });
  return hit;
}

/** Opens the suggestions for the misspelled word at the cursor (Mod+.). */
export function spellMenuAtCursor(view: EditorView, host: SpellHost): boolean {
  const word = wordAt(view, view.state.selection.main.head);
  if (!word) return false;
  const c = view.coordsAtPos(word.from);
  if (c) host.spellMenu(c.left, c.bottom + 4, word, view);
  return true;
}

export function spellChecking(host: SpellHost, getPath: () => string): Extension {
  const plugin = ViewPlugin.fromClass(
    class {
      timer: ReturnType<typeof setTimeout> | undefined;
      seq = 0;
      typedAt = -1;
      constructor(readonly view: EditorView) {
        this.schedule(30);
      }
      update(u: ViewUpdate) {
        if (u.docChanged) {
          this.typedAt = u.state.selection.main.head;
          this.schedule(DELAY_MS);
        } else if (u.transactions.some((t) => t.effects.some((e) => e.is(recheckSpelling)))) {
          this.typedAt = -1;
          this.schedule(0);
        }
      }
      schedule(ms: number) {
        clearTimeout(this.timer);
        this.timer = setTimeout(() => this.run(), ms);
      }
      async run() {
        const seq = ++this.seq;
        const doc = this.view.state.doc;
        let result: SpellResult | null;
        try {
          result = await host.spellCheck(getPath(), doc.toString());
        } catch {
          return; // the next edit tries again; a broken checker must not get in the way of typing
        }
        // Outdated: the text changed meanwhile (a newer check is scheduled) or the view is gone.
        if (seq !== this.seq || this.view.state.doc !== doc) return;
        const ranges = result?.misspelled ?? [];
        const head = this.view.state.selection.main.head;
        // The word the cursor sits at the end of was most likely just typed.
        const held = this.typedAt === head ? (ranges.find(([, t]) => t === head) ?? null) : null;
        this.view.dispatch({
          effects: setSpelling.of({ ranges: held ? ranges.filter((r) => r !== held) : ranges, other: result?.other ?? [], language: result?.language ?? null, held }),
        });
      }
      destroy() {
        clearTimeout(this.timer);
        this.seq++;
      }
    },
    {
      eventHandlers: {
        contextmenu(e, view) {
          const pos = view.posAtCoords({ x: e.clientX, y: e.clientY });
          const word = pos == null ? null : wordAt(view, pos);
          if (!word) return false;
          e.preventDefault();
          host.spellMenu(e.clientX, e.clientY, word, view);
          return true;
        },
      },
    },
  );
  return [spellField, plugin, keymap.of([{ key: "Mod-.", run: (view) => spellMenuAtCursor(view, host) }])];
}
