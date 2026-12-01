# Spell-checking dictionaries

Hunspell dictionaries bundled with KernTeX for the spell checker (`src-tauri/src/core/spell.rs`). They are compiled into the app unchanged.

| Folder | Language | Source | License |
| --- | --- | --- | --- |
| `de-DE` | German (Germany, reformed spelling) | igerman98 by Björn Jacke, via [`dictionary-de` 3.0.0](https://github.com/wooorm/dictionaries/tree/main/dictionaries/de) | GPL-2.0 or GPL-3.0 (see `de-DE/LICENSE`) |
| `en-US` | English (United States) | SCOWL, via [`dictionary-en` 4.0.0](https://github.com/wooorm/dictionaries/tree/main/dictionaries/en) | MIT and BSD (see `en-US/LICENSE`) |

KernTeX's own code stays under the MIT license. The dictionaries are separate data files under their own licenses. Their source is the upstream projects linked above.

To update one, replace the `.aff` and `.dic` files with a newer release, keep them in UTF-8 and update the version in this table.
