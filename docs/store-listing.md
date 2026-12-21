# Microsoft Store submission — texts and answers

Copy-paste material for Partner Center. Keep it in sync with the app; update *What's new* for every submission. Limits in brackets are Partner Center's.

---

## 1. Pricing and availability

| Field | Value |
| --- | --- |
| Markets | All markets (default) |
| Visibility | **Public** — or *Private audience* for a first test round |
| Pricing | **Free**, no free trial |
| Publish date | As soon as possible after certification (or manually, if you want to check first) |

## 2. Properties

| Field | Value |
| --- | --- |
| Category | **Productivity** (no subcategory) |
| Privacy policy URL | `https://github.com/nicolasasauer/kerntex/blob/main/PRIVACY.md` *(needs a public repository)* |
| Website | `https://kerntex.nicolas-iot.eu` |
| Support contact info | `https://github.com/nicolasasauer/kerntex/issues` |
| Display mode | Desktop (default) |

**Product declarations:**
- ☑ Customers can install this app to alternate drives or removable storage
- ☑ Windows can include this app's data in automatic backups
- ☐ This app has been tested to meet accessibility guidelines *(leave unchecked until tested)*
- ☐ Kinect / pen / etc. — nothing else applies

**System requirements:** Minimum — Memory 4 GB, architecture x64. Leave the rest at "not specified". Recommended — Memory 8 GB, internet connection for the first compile.

## 3. Age ratings (IARC questionnaire)

- Category: **App (not a game)** — e.g. "All other app types"
- Violence, fear, sexuality, language, drugs, gambling: **No** to all
- Does the app let users interact or exchange content with other users? **No**
- Does the app share the user's location with others? **No**
- Does the app allow purchases of digital goods? **No**
- Does the app give unrestricted internet access (e.g. a web browser)? **No** (only downloads TeX packages)
- Does the app collect or share personal information? **No**

Expected result: **3+ / Everyone**.

## 4. Store listing — English (en-us)

**Product name:** KernTeX

**Short title** [50]: `KernTeX – LaTeX & Typst Editor`

**Short description** [1000, shown at the top]:

> A fast, modern LaTeX and Typst editor that runs on your PC: file tree, editor and live PDF side by side, with clear error messages, built-in engines and Git built in. Import a project from GitHub, write, then commit and push in one click. Nothing else to install, no account, no cloud.

**Description** [10,000]:

> KernTeX is a fast, modern LaTeX and Typst editor for your desktop. It feels like the online editors you know — file tree, editor and PDF preview side by side — but your documents stay on your computer and it works offline.
>
> **Nothing else to install.** KernTeX comes with Tectonic, a modern TeX engine that fetches the LaTeX packages your document needs automatically. Install KernTeX, open it, start writing. The first start opens a short, compiled tour of what LaTeX can do.
>
> **LaTeX and Typst.** Write classic LaTeX — or try Typst, a modern alternative with simpler markup that compiles in milliseconds. Both engines are built in, and Typst has its own tour.
>
> **Git and GitHub built in.** Paste owner/repo or any GitHub link and KernTeX clones the project and opens it, ready to write. GitLab, Codeberg and Overleaf's Git access work the same way. The Git tab shows what changed, with a diff for every file, suggests a commit message from what you changed ("Add figure 'Setup', revise 'Methods'"), and commits and pushes in one click. Pull is one click too, and conflicts are shown clearly, never resolved silently. KernTeX uses the Git on your PC, so your GitHub sign-in and SSH keys just work; for private repositories it asks for a token and can remember it.
>
> **Errors you can actually fix.** Every problem tells you where it comes from (LaTeX, a package, the bibliography, the engine), which file and line it's on — one click takes you there — and how to fix it, in plain language. Missing packages are noticed while you type and added with one click.
>
> **Made for writing.** Save and the PDF updates. Double-click in the PDF to jump to the matching line in your source, and back. Autocompletion knows your labels and citation keys; spell checking in English and German leaves commands and math alone. Drag images onto the file tree, preview them, insert a ready-made figure. Everything is one shortcut away in the command palette (Ctrl+K). Light and dark mode.
>
> **Citations from Zotero.** Type `\cite{` or `@` and find references in your Zotero library by author, title or year, or pick them in Zotero's own citation picker. KernTeX adds the entries to your .bib file for you, and one command adds every cited reference that's still missing. Works with Zotero on your PC (with Better BibTeX) or with your online library on zotero.org.
>
> **Help from AI assistants, if you want it.** Let Claude, Cursor or VS Code read your project, edit and compile it — you see every change live and can undo it. Off by default.
>
> **Works with what you have.** KernTeX edits ordinary folders: import an Overleaf project as ZIP, export it back. Prefer TeX Live or MiKTeX? Switch to latexmk with pdfLaTeX, XeLaTeX or LuaLaTeX.
>
> **Open source.** KernTeX is free and open source (MIT license), written in Rust. No ads, no tracking, no telemetry.

**What's new in this version** [1500] *(trim to what changed since the last Store submission)*:

> New: Import from GitHub — paste owner/repo or a link on the start screen or in File, and KernTeX clones the project and opens it, ready to commit and push. Typst support with its own tour and templates. Double-click in the PDF to jump to the source, and back. Select and copy text in the PDF. Spell checking in English and German. Git built in: see changes, commit and push in one click, with a sign-in prompt for access tokens. Works with AI assistants (Claude, Cursor, VS Code). A menu bar with every command.

**Product features** [20 × 200]:

1. Built-in engines for LaTeX (Tectonic) and Typst — no TeX installation needed
2. File tree, editor and live PDF preview side by side
3. Import from GitHub: paste owner/repo or a link and start writing (GitLab, Overleaf Git and any Git URL too)
4. Git built in: see what changed, get a suggested commit message, then commit and push in one click
5. Double-click in the PDF to jump to the source, and from the source to the PDF
6. Save to compile; progress is shown and builds can be stopped
7. Clear error messages with source, file:line and a plain-language fix
8. Detects missing packages while you type and adds them with one click
9. Autocompletion for commands, environments, labels and citations
10. Spell checking in English and German that skips commands and math — works offline
11. Cite from Zotero: search your library while you type, entries are added to your .bib file
12. Works with AI assistants (Claude, Cursor, VS Code) — every edit visible and undoable, off by default
13. Drag & drop images, preview them and insert a figure in one click
14. Select and copy text in the PDF preview
15. Import and export Overleaf projects as ZIP; clean ZIP for arXiv
16. Use your own TeX Live or MiKTeX via latexmk (pdfLaTeX, XeLaTeX, LuaLaTeX)
17. Command palette with every action and shortcut (Ctrl+K)
18. Light and dark mode, follows your system setting
19. Templates for articles, theses, presentations and letters — in LaTeX and Typst
20. Free and open source, written in Rust — no account, no tracking

**Screenshots** (files in `docs/store/`, 1920×1080) with captions [200]:

| File | Caption |
| --- | --- |
| `1-editor-light.png` | File tree, editor and live PDF side by side |
| `2-editor-dark.png` | Dark mode, designed with the same care |
| `3-errors.png` | Clear errors with a fix — and missing packages added in one click |
| `4-figures.png` | Preview images and insert a figure with one click |
| `5-build-details.png` | See the engine and every package your document uses |
| `6-command-palette.png` | Every action one shortcut away |
| `7-git.png` | Git built in: see what changed, then commit and push in one click |
| `8-ai-assistants.png` | Let Claude, Cursor or VS Code help — edits you see and can undo |
| `9-typst.png` | Or write in Typst: simpler markup, compiled in milliseconds |

Regenerate them with `npm run screenshots` (see [CONTRIBUTING.md](../CONTRIBUTING.md#screenshots)).

**Store logos** (*Bilder für die Store-Anzeige*): optional, but upload them — otherwise the Store scales up the 50×50 logo from the package. Files in `docs/store/logos/`: `logo-300x300.png` (app tile, shown in the Store on Windows 10/11), `logo-150x150.png`, `logo-71x71.png`. For a larger 1:1 box art use `assets/logo.png` (1024×1024).

**Search terms** [7]: `LaTeX`, `TeX`, `LaTeX editor`, `Typst`, `academic writing`, `thesis`, `BibTeX`

> No other products' names as search terms (Store policy 10.1.3 — `Overleaf` was rejected in submission 9). Naming Overleaf in the description for ZIP import/Git is fine.

**Copyright and trademark info** [200]: `© 2026 Nicolas Sauer. Open source under the MIT license.`

**Additional license terms:** `https://github.com/nicolasasauer/kerntex/blob/main/LICENSE`

**Developed by:** `Nicolas Sauer`

## 5. Store listing — German (de-de, optional but recommended)

Add the language under *Store listings → Manage additional languages → German*.

**Short title:** `KernTeX – LaTeX- & Typst-Editor`

**Short description:**

> Ein schneller, moderner LaTeX- und Typst-Editor für deinen PC: Dateibaum, Editor und Live-PDF nebeneinander, mit verständlichen Fehlermeldungen, eingebauten Engines und eingebautem Git. Projekt von GitHub importieren, schreiben, dann mit einem Klick committen und pushen. Keine weitere Installation, kein Konto, keine Cloud.

**Description:**

> KernTeX ist ein schneller, moderner LaTeX- und Typst-Editor für den Desktop. Er fühlt sich an wie die bekannten Online-Editoren – Dateibaum, Editor und PDF-Vorschau nebeneinander –, aber deine Dokumente bleiben auf deinem Computer, und er funktioniert offline.
>
> **Nichts weiter zu installieren.** KernTeX bringt Tectonic mit, eine moderne TeX-Engine, die die benötigten LaTeX-Pakete automatisch lädt. Installieren, öffnen, schreiben. Beim ersten Start öffnet sich eine kurze, fertig kompilierte Tour durch LaTeX.
>
> **LaTeX und Typst.** Klassisches LaTeX schreiben – oder Typst ausprobieren, die moderne Alternative mit einfacherem Markup, die in Millisekunden kompiliert. Beide Engines sind eingebaut, und auch für Typst gibt es eine Tour.
>
> **Git und GitHub eingebaut.** owner/repo oder einen beliebigen GitHub-Link einfügen, und KernTeX klont das Projekt und öffnet es, fertig zum Schreiben. GitLab, Codeberg und der Git-Zugang von Overleaf funktionieren genauso. Der Git-Tab zeigt, was sich geändert hat, mit Diff für jede Datei, schlägt eine Commit-Nachricht aus deinen Änderungen vor („Abbildung ‚Aufbau‘ hinzugefügt, ‚Methoden‘ überarbeitet“) und committet und pusht mit einem Klick. Pull geht ebenfalls mit einem Klick, und Konflikte werden klar angezeigt, nie stillschweigend aufgelöst. KernTeX nutzt das Git auf deinem PC, also funktionieren deine GitHub-Anmeldung und SSH-Schlüssel einfach; für private Repositories fragt es nach einem Token und kann es sich merken.
>
> **Fehler, die man versteht.** Jede Meldung sagt, woher sie kommt (LaTeX, ein Paket, das Literaturverzeichnis, die Engine), in welcher Datei und Zeile – ein Klick springt hin – und wie man sie behebt, in Alltagssprache. Fehlende Pakete erkennt KernTeX schon beim Tippen und fügt sie mit einem Klick hinzu.
>
> **Zum Schreiben gemacht.** Speichern, und das PDF aktualisiert sich. Ein Doppelklick ins PDF springt zur passenden Zeile im Quelltext, und umgekehrt. Die Autovervollständigung kennt deine Labels und Literaturschlüssel, die Rechtschreibprüfung (Deutsch und Englisch) lässt Befehle und Formeln in Ruhe. Bilder in den Dateibaum ziehen, ansehen, fertige Abbildung einfügen. Jede Aktion ist per Befehlspalette (Strg+K) erreichbar. Heller und dunkler Modus.
>
> **Zitieren aus Zotero.** `\cite{` oder `@` tippen und Quellen aus deiner Zotero-Bibliothek nach Autor, Titel oder Jahr finden, oder sie in Zoteros eigenem Zitier-Dialog auswählen. KernTeX trägt die Einträge in deine .bib-Datei ein, und ein Befehl ergänzt alle zitierten Quellen, die dort noch fehlen. Funktioniert mit Zotero auf deinem PC (mit Better BibTeX) oder mit deiner Online-Bibliothek auf zotero.org.
>
> **Hilfe von KI-Assistenten, wenn du willst.** Claude, Cursor oder VS Code können dein Projekt lesen, bearbeiten und kompilieren – jede Änderung siehst du live und kannst sie rückgängig machen. Standardmäßig aus.
>
> **Passt zu deinem Workflow.** KernTeX bearbeitet normale Ordner: Overleaf-Projekte als ZIP importieren und wieder exportieren. Lieber TeX Live oder MiKTeX? Einfach auf latexmk mit pdfLaTeX, XeLaTeX oder LuaLaTeX umstellen.
>
> **Open Source.** KernTeX ist kostenlos und quelloffen (MIT-Lizenz), geschrieben in Rust. Keine Werbung, kein Tracking, keine Telemetrie.

**Neuigkeiten in dieser Version** *(auf das kürzen, was seit der letzten Store-Einreichung neu ist)*:

> Neu: Von GitHub importieren – owner/repo oder einen Link auf dem Startbildschirm oder im Datei-Menü einfügen, und KernTeX klont das Projekt und öffnet es, fertig zum Committen und Pushen. Typst-Unterstützung mit eigener Tour und Vorlagen. Doppelklick ins PDF springt zum Quelltext, und umgekehrt. Text im PDF auswählen und kopieren. Rechtschreibprüfung auf Deutsch und Englisch. Git eingebaut: Änderungen sehen, mit einem Klick committen und pushen, mit Anmeldedialog für Zugangstokens. Arbeitet mit KI-Assistenten (Claude, Cursor, VS Code). Menüleiste mit allen Befehlen.

**Produktfeatures:**

1. Eingebaute Engines für LaTeX (Tectonic) und Typst – keine TeX-Installation nötig
2. Dateibaum, Editor und Live-PDF-Vorschau nebeneinander
3. Von GitHub importieren: owner/repo oder einen Link einfügen und loslegen (auch GitLab, Overleaf-Git und jede Git-URL)
4. Git eingebaut: Änderungen sehen, Commit-Nachricht vorgeschlagen bekommen, dann mit einem Klick committen und pushen
5. Doppelklick ins PDF springt zum Quelltext, und vom Quelltext zurück ins PDF
6. Speichern kompiliert; Fortschritt sichtbar, Abbrechen jederzeit möglich
7. Verständliche Fehlermeldungen mit Quelle, Datei:Zeile und Lösungshinweis
8. Erkennt fehlende Pakete beim Tippen und fügt sie mit einem Klick hinzu
9. Autovervollständigung für Befehle, Umgebungen, Labels und Zitate
10. Rechtschreibprüfung auf Deutsch und Englisch, die Befehle und Formeln auslässt – offline
11. Zitieren aus Zotero: Bibliothek beim Tippen durchsuchen, Einträge landen in der .bib-Datei
12. Arbeitet mit KI-Assistenten (Claude, Cursor, VS Code) – jede Änderung sichtbar und rückgängig zu machen, standardmäßig aus
13. Bilder per Drag & Drop hinzufügen, ansehen und als Abbildung einfügen
14. Text in der PDF-Vorschau auswählen und kopieren
15. Overleaf-Projekte als ZIP importieren und exportieren; bereinigtes ZIP für arXiv
16. Eigene TeX-Distribution per latexmk nutzbar (pdfLaTeX, XeLaTeX, LuaLaTeX)
17. Befehlspalette mit allen Aktionen und Tastenkürzeln (Strg+K)
18. Heller und dunkler Modus, folgt der Systemeinstellung
19. Vorlagen für Artikel, Abschlussarbeiten, Präsentationen und Briefe – in LaTeX und Typst
20. Kostenlos und Open Source, geschrieben in Rust – kein Konto, kein Tracking

**Screenshot-Beschriftungen:** 1 „Dateibaum, Editor und Live-PDF nebeneinander“ · 2 „Dunkler Modus, genauso sorgfältig gestaltet“ · 3 „Fehler mit Lösung – fehlende Pakete per Klick ergänzt“ · 4 „Bilder ansehen und mit einem Klick als Abbildung einfügen“ · 5 „Engine und alle verwendeten Pakete auf einen Blick“ · 6 „Jede Aktion nur ein Tastenkürzel entfernt“ · 7 „Git eingebaut: Änderungen sehen, dann mit einem Klick committen und pushen“ · 8 „Claude, Cursor oder VS Code helfen lassen – Änderungen sichtbar und rückgängig zu machen“ · 9 „Oder in Typst schreiben: einfacheres Markup, in Millisekunden kompiliert“

**Suchbegriffe:** `LaTeX`, `TeX`, `LaTeX Editor`, `Typst`, `wissenschaftliches Schreiben`, `Abschlussarbeit`, `BibTeX`

## 6. Submission options — Notes for certification

The Store workflow puts the quoted text below into every submission (`notesForCertification`), and the listing texts above (short title, short description, description, product features, screenshot captions and search terms, English and German) into the listings (`scripts/release-notes.mjs`). Change the listing here, not in Partner Center: every release overwrites it with this file.

> KernTeX is a LaTeX editor (desktop app, open source: github.com/nicolasasauer/kerntex).
>
> runFullTrust: KernTeX is a classic Win32 desktop app (Tauri/Rust) packaged as MSIX. It opens and saves project folders the user chooses anywhere on disk and runs its bundled TeX engine (Tectonic, tectonic.exe in the package) as a separate process to produce PDFs; optionally it runs Git or latexmk if the user installed them. No drivers, services or administrator rights.
>
> How to test: on first start, KernTeX creates and opens the example project "Welcome to KernTeX" in the Documents folder and compiles it. The FIRST compile needs an internet connection: Tectonic downloads the required LaTeX packages from its package server (this can take a minute and is shown in the toolbar); later compiles work offline. No account or sign-in is needed.
