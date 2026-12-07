//! The native menu bar's layout, built from the frontend's command registry
//! (`src/lib/commands.svelte.ts`) so that every action has one definition.
//!
//! Shortcuts are only *shown* in the menu (as `Label\tCtrl+S`), never
//! registered as native accelerators: the frontend's keyboard handler already
//! runs them, and a native accelerator would either fire the command a second
//! time or swallow the key before the editor sees it (GTK handles window
//! accelerators before the focused web view; Escape would stop closing
//! completions and dialogs). Clicking an item emits its command id, which the
//! frontend runs through the same registry as the palette.

use serde::Deserialize;

/// One command of the frontend's registry, as the menu needs it.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MenuCommand {
    pub id: String,
    pub title: String,
    pub group: String,
    /// Display form from the registry, e.g. `Mod+Shift+N`.
    #[serde(default)]
    pub shortcut: Option<String>,
    /// The command's `when()` right now.
    pub enabled: bool,
}

/// A recently opened project for File → Open recent.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RecentItem {
    /// What a click reports back (`recent:<project root>`).
    pub id: String,
    pub title: String,
}

/// What the frontend sends whenever the commands or their state change.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MenuSpec {
    /// The "Show menu bar" setting.
    pub visible: bool,
    pub commands: Vec<MenuCommand>,
    /// Recent projects, newest first, without the open one.
    #[serde(default)]
    pub recent: Vec<RecentItem>,
}

/// A clickable item: `id` is what a click reports back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuEntry {
    pub id: String,
    /// Text for the native item: mnemonics escaped, shortcut after a tab.
    pub label: String,
    pub enabled: bool,
    /// Not empty: the entry is a submenu with these items, and `id` is unused.
    pub children: Vec<MenuEntry>,
}

/// One top-level menu; its sections are separated by separators.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopMenu {
    /// With a mnemonic (`&File` → Alt+F).
    pub title: String,
    pub sections: Vec<Vec<MenuEntry>>,
}

/// Prefix of the ids of the standard Edit items (undo, copy, …), which the
/// frontend applies to the editor or the focused text field.
pub const EDIT_PREFIX: &str = "edit:";

/// Undo, redo, cut, copy, paste, select all. Not native "predefined" items:
/// on Linux those need libxdo (and do nothing on Wayland), on Windows they
/// send messages to the window instead of the web view.
const STANDARD_EDIT: [(&str, &str, &str); 6] = [
    ("undo", "Undo", "Mod+Z"),
    ("redo", "Redo", "Mod+Y"),
    ("cut", "Cut", "Mod+X"),
    ("copy", "Copy", "Mod+C"),
    ("paste", "Paste", "Mod+V"),
    ("selectAll", "Select all", "Mod+A"),
];

/// Top-level menus in order, and the command groups each one shows (one
/// section per group). Groups not listed get a menu of their own before Help.
const MENUS: [(&str, &[&str]); 8] = [
    ("&File", &["Project", "File", "Export"]),
    ("&Edit", &["Edit"]),
    ("&View", &["View"]),
    ("&Build", &["Build"]),
    ("&Git", &["Git"]),
    ("&AI", &["AI"]),
    ("&Preferences", &["Preferences"]),
    ("&Help", &["Help"]),
];

/// Id of the "Open recent" submenu, which no click ever reports.
const RECENT_MENU: &str = "recent";

/// The command "Open recent" follows; without it the submenu ends the Project section.
const RECENT_AFTER: &str = "openFolder";

/// Groups the commands into the menu bar. Order inside a group is the
/// registry's order; empty menus are left out. Recent projects become an
/// "Open recent" submenu in File.
pub fn layout(commands: &[MenuCommand], recent: &[RecentItem]) -> Vec<TopMenu> {
    let section = |group: &str| -> Vec<MenuEntry> {
        let mut entries: Vec<MenuEntry> = commands.iter().filter(|c| c.group == group).map(entry).collect();
        if group == "Project" && !recent.is_empty() {
            let at = entries.iter().position(|e| e.id == RECENT_AFTER).map_or(entries.len(), |i| i + 1);
            entries.insert(at, recent_menu(recent));
        }
        entries
    };
    let mut menus: Vec<TopMenu> = Vec::new();
    for (title, groups) in MENUS {
        let mut sections: Vec<Vec<MenuEntry>> = Vec::new();
        if title == "&Edit" {
            sections.push(
                STANDARD_EDIT
                    .iter()
                    .map(|(id, label, shortcut)| MenuEntry {
                        id: format!("{EDIT_PREFIX}{id}"),
                        label: format!("{label}\t{}", shortcut_label(shortcut)),
                        enabled: true,
                        children: Vec::new(),
                    })
                    .collect(),
            );
        }
        sections.extend(groups.iter().map(|g| section(g)).filter(|s| !s.is_empty()));
        if title == "&Help" {
            // Groups the table doesn't know, in the order they first appear.
            let mut extra: Vec<&str> = Vec::new();
            for c in commands {
                let known = MENUS.iter().any(|(_, gs)| gs.contains(&c.group.as_str()));
                if !known && !extra.contains(&c.group.as_str()) {
                    extra.push(&c.group);
                }
            }
            for g in extra {
                menus.push(TopMenu { title: escape_mnemonic(g), sections: vec![section(g)] });
            }
        }
        if !sections.is_empty() {
            menus.push(TopMenu { title: title.to_string(), sections });
        }
    }
    menus
}

fn entry(c: &MenuCommand) -> MenuEntry {
    let title = escape_mnemonic(&c.title.replace('\t', " "));
    let label = match c.shortcut.as_deref().filter(|s| !s.is_empty()) {
        Some(s) => format!("{title}\t{}", shortcut_label(s)),
        None => title,
    };
    MenuEntry { id: c.id.clone(), label, enabled: c.enabled, children: Vec::new() }
}

fn recent_menu(recent: &[RecentItem]) -> MenuEntry {
    let children = recent
        .iter()
        .map(|r| MenuEntry { id: r.id.clone(), label: escape_mnemonic(&r.title.replace('\t', " ")), enabled: true, children: Vec::new() })
        .collect();
    MenuEntry { id: RECENT_MENU.to_string(), label: "Open recent".to_string(), enabled: true, children }
}

/// `Mod+Shift+N` → `Ctrl+Shift+N` (`Cmd` on macOS), `Escape` → `Esc`.
pub fn shortcut_label(shortcut: &str) -> String {
    let mod_key = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };
    shortcut
        .split('+')
        .enumerate()
        // "Mod++" would split into empty parts; keep a literal "+" key.
        .map(|(i, part)| match part {
            "Mod" => mod_key,
            "Escape" => "Esc",
            "" if i > 0 => "+",
            p => p,
        })
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("+")
        .replace("++", "+")
}

/// Turns a shown shortcut (`Ctrl+Shift+N`) into GTK's accelerator syntax
/// (`<Control><Shift>n`), so Linux can right-align it like a real
/// accelerator without registering one. None for keys it doesn't know.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn gtk_accelerator(label: &str) -> Option<String> {
    let (mods, key) = match label.strip_suffix("++") {
        Some(rest) => (rest, "+"),
        None => label.rsplit_once('+').unwrap_or(("", label)),
    };
    let mut out = String::new();
    for m in mods.split('+').filter(|m| !m.is_empty()) {
        out.push_str(match m {
            "Ctrl" => "<Control>",
            "Shift" => "<Shift>",
            "Alt" => "<Alt>",
            "Cmd" => "<Meta>",
            _ => return None,
        });
    }
    let key = match key {
        "Enter" => "Return".to_string(),
        "Esc" => "Escape".to_string(),
        "=" => "equal".to_string(),
        "-" => "minus".to_string(),
        "+" => "plus".to_string(),
        "," => "comma".to_string(),
        "." => "period".to_string(),
        k if k.len() == 1 && k.chars().all(|c| c.is_ascii_alphanumeric()) => k.to_ascii_lowercase(),
        k if k.len() > 1 && k.starts_with('F') && k[1..].parse::<u8>().is_ok() => k.to_string(),
        _ => return None,
    };
    out.push_str(&key);
    Some(out)
}

/// `&` marks a mnemonic in native menus; a literal one is written `&&`.
pub fn escape_mnemonic(text: &str) -> String {
    text.replace('&', "&&")
}

/// True if two layouts differ only in which items are enabled, so the
/// existing native menu can be updated instead of rebuilt.
pub fn same_structure(a: &[TopMenu], b: &[TopMenu]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.title == y.title
                && x.sections.len() == y.sections.len()
                && x.sections.iter().zip(&y.sections).all(|(s, t)| same_entries(s, t))
        })
}

fn same_entries(a: &[MenuEntry], b: &[MenuEntry]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(e, f)| e.id == f.id && e.label == f.label && same_entries(&e.children, &f.children))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(id: &str, title: &str, group: &str, shortcut: Option<&str>, enabled: bool) -> MenuCommand {
        MenuCommand { id: id.into(), title: title.into(), group: group.into(), shortcut: shortcut.map(Into::into), enabled }
    }

    fn titles(menus: &[TopMenu]) -> Vec<&str> {
        menus.iter().map(|m| m.title.as_str()).collect()
    }

    #[test]
    fn shortcut_labels() {
        let m = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };
        assert_eq!(shortcut_label("Mod+S"), format!("{m}+S"));
        assert_eq!(shortcut_label("Mod+Shift+N"), format!("{m}+Shift+N"));
        assert_eq!(shortcut_label("Mod+Enter"), format!("{m}+Enter"));
        assert_eq!(shortcut_label("Escape"), "Esc");
        assert_eq!(shortcut_label("Mod+="), format!("{m}+="));
        assert_eq!(shortcut_label("Mod+-"), format!("{m}+-"));
        assert_eq!(shortcut_label("Mod+,"), format!("{m}+,"));
        assert_eq!(shortcut_label("Mod++"), format!("{m}++"));
    }

    #[test]
    fn gtk_accelerators() {
        assert_eq!(gtk_accelerator("Ctrl+S").as_deref(), Some("<Control>s"));
        assert_eq!(gtk_accelerator("Ctrl+Shift+N").as_deref(), Some("<Control><Shift>n"));
        assert_eq!(gtk_accelerator("Ctrl+Enter").as_deref(), Some("<Control>Return"));
        assert_eq!(gtk_accelerator("Esc").as_deref(), Some("Escape"));
        assert_eq!(gtk_accelerator("Ctrl+=").as_deref(), Some("<Control>equal"));
        assert_eq!(gtk_accelerator("Ctrl+-").as_deref(), Some("<Control>minus"));
        assert_eq!(gtk_accelerator("Ctrl+,").as_deref(), Some("<Control>comma"));
        assert_eq!(gtk_accelerator("Ctrl+.").as_deref(), Some("<Control>period"));
        assert_eq!(gtk_accelerator("Ctrl++").as_deref(), Some("<Control>plus"));
        assert_eq!(gtk_accelerator("F5").as_deref(), Some("F5"));
        assert_eq!(gtk_accelerator("Hyper+X"), None);
        assert_eq!(gtk_accelerator("Ctrl+Space"), None);
    }

    #[test]
    fn escapes_mnemonics() {
        assert_eq!(escape_mnemonic("Git: Commit & push"), "Git: Commit && push");
        assert_eq!(escape_mnemonic("Plain"), "Plain");
    }

    #[test]
    fn groups_commands_into_menus() {
        let commands = vec![
            cmd("compile", "Compile", "Build", Some("Mod+Enter"), false),
            cmd("save", "Save", "File", Some("Mod+S"), true),
            cmd("about", "About", "Help", None, true),
            cmd("openFolder", "Open folder…", "Project", Some("Mod+O"), true),
            cmd("exportPdf", "Export PDF…", "Export", None, false),
            cmd("odd", "Something new", "Tools & more", None, true),
            cmd("gitCommitPush", "Git: Commit & push", "Git", None, true),
        ];
        let menus = layout(&commands, &[]);
        assert_eq!(titles(&menus), ["&File", "&Edit", "&Build", "&Git", "Tools && more", "&Help"]);

        // File: Project, File and Export sections, in that order.
        let file = &menus[0];
        let ids: Vec<Vec<&str>> = file.sections.iter().map(|s| s.iter().map(|e| e.id.as_str()).collect()).collect();
        assert_eq!(ids, [vec!["openFolder"], vec!["save"], vec!["exportPdf"]]);
        assert!(file.sections[1][0].label.starts_with("Save\t") && file.sections[1][0].label.ends_with("+S"));
        assert!(!file.sections[2][0].enabled);
        assert_eq!(file.sections[2][0].label, "Export PDF…");

        // Edit always has the standard items, even without Edit commands.
        let edit = &menus[1];
        assert_eq!(edit.sections.len(), 1);
        let std: Vec<&str> = edit.sections[0].iter().map(|e| e.id.as_str()).collect();
        assert_eq!(std, ["edit:undo", "edit:redo", "edit:cut", "edit:copy", "edit:paste", "edit:selectAll"]);
        assert!(edit.sections[0].iter().all(|e| e.enabled && e.label.contains('\t')));

        assert_eq!(menus[3].sections[0][0].label, "Git: Commit && push");
    }

    fn recent(names: &[&str]) -> Vec<RecentItem> {
        names.iter().map(|n| RecentItem { id: format!("recent:/home/me/{n}"), title: n.to_string() }).collect()
    }

    #[test]
    fn recent_projects_follow_open_folder() {
        let commands = vec![
            cmd("newProject", "New project…", "Project", None, true),
            cmd("openFolder", "Open folder…", "Project", Some("Mod+O"), true),
            cmd("importZip", "Import ZIP…", "Project", None, true),
            cmd("save", "Save", "File", Some("Mod+S"), true),
        ];
        let menus = layout(&commands, &recent(&["Thesis", "R&D"]));
        let project: Vec<&str> = menus[0].sections[0].iter().map(|e| e.id.as_str()).collect();
        assert_eq!(project, ["newProject", "openFolder", "recent", "importZip"]);
        let sub = &menus[0].sections[0][2];
        assert_eq!(sub.label, "Open recent");
        let children: Vec<(&str, &str)> = sub.children.iter().map(|e| (e.id.as_str(), e.label.as_str())).collect();
        assert_eq!(children, [("recent:/home/me/Thesis", "Thesis"), ("recent:/home/me/R&D", "R&&D")]);

        // No recent projects: no submenu. No "Open folder": it ends the section.
        assert!(layout(&commands, &[]).iter().flat_map(|m| m.sections.iter().flatten()).all(|e| e.children.is_empty()));
        let only_save = layout(&commands[3..], &recent(&["Thesis"]));
        assert_eq!(only_save[0].sections[0][0].id, "recent");
        assert_eq!(only_save[0].sections[1][0].id, "save");
    }

    #[test]
    fn structure_follows_recent_projects() {
        let commands = vec![cmd("openFolder", "Open folder…", "Project", None, true)];
        let a = layout(&commands, &recent(&["Thesis", "Paper"]));
        assert!(same_structure(&a, &layout(&commands, &recent(&["Thesis", "Paper"]))));
        assert!(!same_structure(&a, &layout(&commands, &recent(&["Paper", "Thesis"]))));
        assert!(!same_structure(&a, &layout(&commands, &recent(&["Thesis"]))));
        assert!(!same_structure(&a, &layout(&commands, &[])));
    }

    #[test]
    fn every_command_appears_once() {
        let groups = ["File", "Edit", "View", "Build", "Project", "Git", "Export", "AI", "Preferences", "Help", "Other"];
        let commands: Vec<MenuCommand> =
            (0..40).map(|i| cmd(&format!("c{i}"), &format!("Command {i}"), groups[i % groups.len()], None, true)).collect();
        let menus = layout(&commands, &[]);
        let mut ids: Vec<&str> = menus
            .iter()
            .flat_map(|m| m.sections.iter().flatten())
            .map(|e| e.id.as_str())
            .filter(|id| !id.starts_with(EDIT_PREFIX))
            .collect();
        assert!(!ids.contains(&RECENT_MENU));
        ids.sort_by_key(|id| id[1..].parse::<u32>().unwrap());
        let expected: Vec<String> = (0..40).map(|i| format!("c{i}")).collect();
        assert_eq!(ids, expected);
    }

    #[test]
    fn structure_ignores_enabled_state() {
        let a = vec![cmd("save", "Save", "File", Some("Mod+S"), true), cmd("about", "About", "Help", None, true)];
        let mut b = a.clone();
        b[0].enabled = false;
        assert!(same_structure(&layout(&a, &[]), &layout(&b, &[])));
        b[1].title = "About KernTeX".into();
        assert!(!same_structure(&layout(&a, &[]), &layout(&b, &[])));
        b.pop();
        assert!(!same_structure(&layout(&a, &[]), &layout(&b, &[])));
    }

    #[test]
    fn parses_frontend_spec() {
        let spec: MenuSpec = serde_json::from_str(
            r#"{"visible":true,"commands":[{"id":"save","title":"Save","group":"File","shortcut":"Mod+S","enabled":true},{"id":"x","title":"X","group":"Help","enabled":false}]}"#,
        )
        .unwrap();
        assert!(spec.visible);
        assert!(spec.recent.is_empty());
        assert_eq!(spec.commands[1].shortcut, None);
        assert!(!spec.commands[1].enabled);
    }
}
