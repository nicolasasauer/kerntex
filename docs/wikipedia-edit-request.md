# Wikipedia: edit request for "Comparison of TeX editors"

Entwurf, noch nicht eingereicht. Posten als neuen Abschnitt auf
https://en.wikipedia.org/wiki/Talk:Comparison_of_TeX_editors — angemeldet mit deinem
Wikipedia-Konto, das auf seiner Benutzerseite den Interessenkonflikt offenlegt
(`{{UserboxCOI|1=KernTeX}}` oder ein Satz wie unten).

**Vor dem Posten erledigen**

1. Mindestens eine unabhängige Quelle (Rezension, Fachartikel) in `<ref name="indep1">` eintragen.
   Ohne sie wird die Anfrage sehr wahrscheinlich abgelehnt.
2. Version und Datum auf das dann aktuelle Release setzen (Stand jetzt: v0.4.0 vom 2026-12-02;
   v0.4.1 und v0.4.2 sind noch Entwürfe).
3. Die beiden mit `?` markierten Zellen klären (siehe Ende der Datei).

---

## Text für die Diskussionsseite

```wikitext
== Edit request: add KernTeX ==
{{Edit COI|D}}
I am the developer of KernTeX, so I have a conflict of interest and am not editing the article myself. I'd like to request that an uninvolved editor consider adding KernTeX to the three property tables. It is a free, open-source (MIT) desktop and Android editor for LaTeX and [[Typst]], with a built-in PDF viewer, built-in engines (Tectonic for LaTeX, Typst), SyncTeX forward and inverse search, and Git integration. As far as I can see, it would be the first editor in the comparison that supports Typst.

Independent coverage: <ref name="indep1">{{cite web |url= |title= |website= |author= |date= |access-date=}}</ref>

Proposed rows (alphabetically between Gummi and Kile in each table); facts such as version, date and license are cited to the project's own release page, as is done for other rows:

'''Table 1'''
<pre>
|-
! KernTeX<ref name="indep1" />
| Source
| Windows, macOS, Linux, Android
| 0.4.0<ref>{{cite web |url=https://github.com/nicolasasauer/kerntex/releases/tag/v0.4.0 |title=Release KernTeX v0.4.0 |website=GitHub |access-date=2026-12-03}}</ref>
| 2026-12-02
| {{free}}
| {{free|[[MIT License|MIT]]}}
| {{yes}}
| {{yes}} (PDF)
</pre>

'''Table 2'''
<pre>
|-
! KernTeX
| {{yes}}
| {{no}}
| {{yes}}
| {{no}}
| {{partial}} (Git diff)
| {{yes}}
| {{yes}}
</pre>

'''Table 3'''
<pre>
|-
! KernTeX
| {{no}}
| {{yes}}
| {{yes}}
| {{yes}}
| {{yes}}
| ?
| {{yes}}
| ?
</pre>

Thank you for considering this. ~~~~
```

---

## Belege aus dem Code (für Rückfragen)

| Spalte | Wert | Grundlage |
|---|---|---|
| Inverse search | ja | `synctex_backward` in `src-tauri/src/commands.rs`; Typst über eigene Positionen |
| DDE support | nein | Windows-DDE nicht implementiert |
| Organises projects | ja | Projektordner, Dateibaum, zuletzt geöffnete Projekte |
| Menu for inserting symbols | nein | kein Symbolmenü |
| Document comparison | teilweise | Diff pro Datei im Git-Tab, Konflikt-Diff; kein freier Vergleich zweier Dokumente |
| Spell-checking | ja | `src-tauri/src/core/spell.rs` (de/en) |
| Multiple undo-redo | ja | CodeMirror `history()` in `src/lib/latex/editor.ts` |
| Collapsible sections | nein | `foldGutter()` ist aktiv, aber der LaTeX-Modus liefert keine Faltbereiche |
| RegEx find/replace | ja | CodeMirror-Suche (`search()`), Regex-Option im Suchfeld |
| Intelligent error handling | ja | Problems-Panel mit Quelle, Zeile und Hinweis |
| Autocompletion | ja | Befehle, Umgebungen, `\ref`, `\cite` |
| Parenthesis matching | ja | `bracketMatching()` |
| Starts up to previous state | **?** | prüfen: werden letztes Projekt und offene Tabs beim Start wiederhergestellt? |
| Unicode | ja | UTF-8 durchgängig |
| RTL support | **?** | nicht geprüft; ohne Test besser `{{no}}` |
