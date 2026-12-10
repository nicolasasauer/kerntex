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
//!
//! macOS is different ([`MenuStyle::Mac`]): the menu bar belongs to the app,
//! not the window, and is always on screen. Its first menu is the app menu
//! (About, Settings…, Services, Hide, Quit), Edit uses the native items (the
//! web view only gets ⌘C / ⌘V through them), there is a Window menu, and
//! shortcuts with ⌘ are real key equivalents. Those don't fire twice: WebKit
//! hands a key to the page first and to the menu only if the page didn't
//! handle it (`preventDefault`), which the frontend's handler does for every
//! shortcut it runs.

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

/// How the menu bar is laid out: Windows and Linux, or macOS conventions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuStyle {
    /// A menu bar in the window, shortcuts shown after a tab, can be hidden.
    Standard,
    /// The app-wide menu bar: app menu, native Edit and Window items, key equivalents.
    Mac,
}

impl MenuStyle {
    /// The style of the platform this is built for.
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            MenuStyle::Mac
        } else {
            MenuStyle::Standard
        }
    }
}

/// A menu item the platform provides and runs itself (macOS only).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeItem {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Services,
    Hide,
    HideOthers,
    ShowAll,
    Quit,
    CloseWindow,
    Minimize,
    Zoom,
    Fullscreen,
}

/// A clickable item: `id` is what a click reports back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuEntry {
    pub id: String,
    /// Text for the native item: mnemonics escaped; in the standard style the
    /// shortcut follows after a tab.
    pub label: String,
    pub enabled: bool,
    /// Not empty: the entry is a submenu with these items, and `id` is unused.
    pub children: Vec<MenuEntry>,
    /// A real key equivalent in Tauri's syntax (`CmdOrCtrl+Shift+N`); macOS only.
    pub accelerator: Option<String>,
    /// Set: the platform's own item; `id` and `label` are unused.
    pub native: Option<NativeItem>,
}

impl MenuEntry {
    fn item(id: impl Into<String>, label: impl Into<String>, enabled: bool) -> Self {
        MenuEntry { id: id.into(), label: label.into(), enabled, children: Vec::new(), accelerator: None, native: None }
    }

    fn native(item: NativeItem) -> Self {
        MenuEntry { native: Some(item), ..MenuEntry::item(format!("{NATIVE_PREFIX}{item:?}"), String::new(), true) }
    }
}

/// One top-level menu; its sections are separated by separators.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopMenu {
    /// With a mnemonic (`&File` → Alt+F); macOS drops the `&`.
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

/// Ids of native items (never reported: the platform runs them).
const NATIVE_PREFIX: &str = "native:";

/// Title of the macOS app menu (macOS shows the app's name there anyway).
pub const APP_MENU_TITLE: &str = "KernTeX";

/// macOS: the Window menu, which the system fills with the open windows.
pub const WINDOW_MENU_TITLE: &str = "Window";

/// The Help menu; macOS adds its search field to it.
pub const HELP_MENU_TITLE: &str = "&Help";

/// macOS: commands that move into the app menu, with their label there.
const APP_MENU_COMMANDS: [(&str, &str); 2] = [("about", "About KernTeX"), ("settings", "Settings…")];

/// macOS: commands left out, because the menu bar can't be hidden there.
const NOT_ON_MAC: [&str; 1] = ["toggleMenuBar"];

/// The command "Open recent" follows; without it the submenu ends the Project section.
const RECENT_AFTER: &str = "openFolder";

/// Groups the commands into the menu bar. Order inside a group is the
/// registry's order; empty menus are left out. Recent projects become an
/// "Open recent" submenu in File. See [`MenuStyle`] for what macOS adds.
pub fn layout(commands: &[MenuCommand], recent: &[RecentItem], style: MenuStyle) -> Vec<TopMenu> {
    let mac = style == MenuStyle::Mac;
    let in_app_menu = |c: &MenuCommand| APP_MENU_COMMANDS.iter().any(|(id, _)| *id == c.id);
    let shown = |c: &&MenuCommand| !mac || !(in_app_menu(c) || NOT_ON_MAC.contains(&c.id.as_str()));
    let section = |group: &str| -> Vec<MenuEntry> {
        let mut entries: Vec<MenuEntry> = commands.iter().filter(|c| c.group == group).filter(shown).map(|c| entry(c, style)).collect();
        if group == "Project" && !recent.is_empty() {
            let at = entries.iter().position(|e| e.id == RECENT_AFTER).map_or(entries.len(), |i| i + 1);
            entries.insert(at, recent_menu(recent));
        }
        entries
    };
    let natives = |items: &[NativeItem]| items.iter().map(|&n| MenuEntry::native(n)).collect::<Vec<_>>();
    let mut menus: Vec<TopMenu> = Vec::new();
    if mac {
        menus.push(app_menu(commands));
    }
    for (title, groups) in MENUS {
        let mut sections: Vec<Vec<MenuEntry>> = Vec::new();
        if title == "&Edit" {
            if mac {
                use NativeItem::*;
                sections.push(natives(&[Undo, Redo]));
                sections.push(natives(&[Cut, Copy, Paste, SelectAll]));
            } else {
                sections.push(
                    STANDARD_EDIT
                        .iter()
                        .map(|(id, label, shortcut)| {
                            MenuEntry::item(format!("{EDIT_PREFIX}{id}"), format!("{label}\t{}", shortcut_label(shortcut)), true)
                        })
                        .collect(),
                );
            }
        }
        sections.extend(groups.iter().map(|g| section(g)).filter(|s| !s.is_empty()));
        if mac && title == "&File" {
            sections.push(natives(&[NativeItem::CloseWindow]));
        }
        if mac && title == "&View" {
            sections.push(natives(&[NativeItem::Fullscreen]));
        }
        if title == HELP_MENU_TITLE {
            // Groups the table doesn't know, in the order they first appear.
            let mut extra: Vec<&str> = Vec::new();
            for c in commands.iter().filter(shown) {
                let known = MENUS.iter().any(|(_, gs)| gs.contains(&c.group.as_str()));
                if !known && !extra.contains(&c.group.as_str()) {
                    extra.push(&c.group);
                }
            }
            for g in extra {
                menus.push(TopMenu { title: escape_mnemonic(g), sections: vec![section(g)] });
            }
            if mac {
                // Before Help, as on every Mac.
                let window = vec![natives(&[NativeItem::Minimize, NativeItem::Zoom])];
                menus.push(TopMenu { title: WINDOW_MENU_TITLE.to_string(), sections: window });
            }
        }
        if !sections.is_empty() {
            menus.push(TopMenu { title: title.to_string(), sections });
        }
    }
    menus
}

/// macOS: About and Settings… from the registry, then the system's items.
fn app_menu(commands: &[MenuCommand]) -> TopMenu {
    use NativeItem::*;
    let mut sections: Vec<Vec<MenuEntry>> = APP_MENU_COMMANDS
        .iter()
        .filter_map(|(id, label)| {
            let c = commands.iter().find(|c| c.id == *id)?;
            Some(vec![MenuEntry { label: escape_mnemonic(label), ..entry(c, MenuStyle::Mac) }])
        })
        .collect();
    for items in [&[Services][..], &[Hide, HideOthers, ShowAll], &[Quit]] {
        sections.push(items.iter().map(|&n| MenuEntry::native(n)).collect());
    }
    TopMenu { title: APP_MENU_TITLE.to_string(), sections }
}

fn entry(c: &MenuCommand, style: MenuStyle) -> MenuEntry {
    let title = escape_mnemonic(&c.title.replace('\t', " "));
    let shortcut = c.shortcut.as_deref().filter(|s| !s.is_empty());
    match style {
        MenuStyle::Standard => {
            let label = match shortcut {
                Some(s) => format!("{title}\t{}", shortcut_label(s)),
                None => title,
            };
            MenuEntry::item(&c.id, label, c.enabled)
        }
        MenuStyle::Mac => MenuEntry { accelerator: shortcut.and_then(mac_accelerator), ..MenuEntry::item(&c.id, title, c.enabled) },
    }
}

fn recent_menu(recent: &[RecentItem]) -> MenuEntry {
    let children = recent.iter().map(|r| MenuEntry::item(&r.id, escape_mnemonic(&r.title.replace('\t', " ")), true)).collect();
    MenuEntry { children, ..MenuEntry::item(RECENT_MENU, "Open recent", true) }
}

/// macOS: a registry shortcut as a key equivalent (`Mod+Shift+N` →
/// `CmdOrCtrl+Shift+N`). Only shortcuts with ⌘: a bare key such as Escape
/// would reach the menu whenever the page doesn't use it (closing a
/// completion in the editor, say) and then run the command by surprise.
pub fn mac_accelerator(shortcut: &str) -> Option<String> {
    let (mods, key) = match shortcut.strip_suffix("++") {
        Some(_) => return None, // no key name for "+" that every platform parses
        None => shortcut.rsplit_once('+')?,
    };
    let mut out = Vec::new();
    for m in mods.split('+') {
        out.push(match m {
            "Mod" => "CmdOrCtrl",
            "Shift" => "Shift",
            "Alt" => "Alt",
            _ => return None,
        });
    }
    if !out.contains(&"CmdOrCtrl") {
        return None;
    }
    let key_ok = match key {
        "Enter" | "=" | "-" | "," | "." => true,
        k => k.len() == 1 && k.chars().all(|c| c.is_ascii_alphanumeric()),
    };
    key_ok.then(|| format!("{}+{}", out.join("+"), key.to_ascii_uppercase()))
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
    a.len() == b.len()
        && a.iter().zip(b).all(|(e, f)| {
            e.id == f.id
                && e.label == f.label
                && e.accelerator == f.accelerator
                && e.native == f.native
                && same_entries(&e.children, &f.children)
        })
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
        let menus = layout(&commands, &[], MenuStyle::Standard);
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
        let menus = layout(&commands, &recent(&["Thesis", "R&D"]), MenuStyle::Standard);
        let project: Vec<&str> = menus[0].sections[0].iter().map(|e| e.id.as_str()).collect();
        assert_eq!(project, ["newProject", "openFolder", "recent", "importZip"]);
        let sub = &menus[0].sections[0][2];
        assert_eq!(sub.label, "Open recent");
        let children: Vec<(&str, &str)> = sub.children.iter().map(|e| (e.id.as_str(), e.label.as_str())).collect();
        assert_eq!(children, [("recent:/home/me/Thesis", "Thesis"), ("recent:/home/me/R&D", "R&&D")]);

        // No recent projects: no submenu. No "Open folder": it ends the section.
        assert!(layout(&commands, &[], MenuStyle::Standard)
            .iter()
            .flat_map(|m| m.sections.iter().flatten())
            .all(|e| e.children.is_empty()));
        let only_save = layout(&commands[3..], &recent(&["Thesis"]), MenuStyle::Standard);
        assert_eq!(only_save[0].sections[0][0].id, "recent");
        assert_eq!(only_save[0].sections[1][0].id, "save");
    }

    #[test]
    fn structure_follows_recent_projects() {
        let commands = vec![cmd("openFolder", "Open folder…", "Project", None, true)];
        let a = layout(&commands, &recent(&["Thesis", "Paper"]), MenuStyle::Standard);
        assert!(same_structure(&a, &layout(&commands, &recent(&["Thesis", "Paper"]), MenuStyle::Standard)));
        assert!(!same_structure(&a, &layout(&commands, &recent(&["Paper", "Thesis"]), MenuStyle::Standard)));
        assert!(!same_structure(&a, &layout(&commands, &recent(&["Thesis"]), MenuStyle::Standard)));
        assert!(!same_structure(&a, &layout(&commands, &[], MenuStyle::Standard)));
    }

    #[test]
    fn every_command_appears_once() {
        let groups = ["File", "Edit", "View", "Build", "Project", "Git", "Export", "AI", "Preferences", "Help", "Other"];
        let commands: Vec<MenuCommand> =
            (0..40).map(|i| cmd(&format!("c{i}"), &format!("Command {i}"), groups[i % groups.len()], None, true)).collect();
        let menus = layout(&commands, &[], MenuStyle::Standard);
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
        assert!(same_structure(&layout(&a, &[], MenuStyle::Standard), &layout(&b, &[], MenuStyle::Standard)));
        b[1].title = "About KernTeX".into();
        assert!(!same_structure(&layout(&a, &[], MenuStyle::Standard), &layout(&b, &[], MenuStyle::Standard)));
        b.pop();
        assert!(!same_structure(&layout(&a, &[], MenuStyle::Standard), &layout(&b, &[], MenuStyle::Standard)));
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

    fn ids(entries: &[MenuEntry]) -> Vec<&str> {
        entries.iter().map(|e| e.id.as_str()).collect()
    }

    fn natives(entries: &[MenuEntry]) -> Vec<NativeItem> {
        entries.iter().filter_map(|e| e.native).collect()
    }

    #[test]
    fn mac_accelerators() {
        assert_eq!(mac_accelerator("Mod+S").as_deref(), Some("CmdOrCtrl+S"));
        assert_eq!(mac_accelerator("Mod+Shift+n").as_deref(), Some("CmdOrCtrl+Shift+N"));
        assert_eq!(mac_accelerator("Mod+Enter").as_deref(), Some("CmdOrCtrl+ENTER"));
        assert_eq!(mac_accelerator("Mod+=").as_deref(), Some("CmdOrCtrl+="));
        assert_eq!(mac_accelerator("Mod+-").as_deref(), Some("CmdOrCtrl+-"));
        assert_eq!(mac_accelerator("Mod+,").as_deref(), Some("CmdOrCtrl+,"));
        assert_eq!(mac_accelerator("Mod+.").as_deref(), Some("CmdOrCtrl+."));
        // Bare keys stay with the page; unknown parts are left out.
        assert_eq!(mac_accelerator("Escape"), None);
        assert_eq!(mac_accelerator("Shift+F"), None);
        assert_eq!(mac_accelerator("Mod++"), None);
        assert_eq!(mac_accelerator("Mod+Space"), None);
        assert_eq!(mac_accelerator("Hyper+X"), None);
    }

    /// A small registry like the real one (src/lib/commands.svelte.ts).
    fn registry() -> Vec<MenuCommand> {
        vec![
            cmd("compile", "Compile", "Build", Some("Mod+Enter"), false),
            cmd("cancel", "Stop compiling", "Build", Some("Escape"), false),
            cmd("openFolder", "Open folder…", "Project", Some("Mod+O"), true),
            cmd("save", "Save (and compile)", "File", Some("Mod+S"), true),
            cmd("find", "Find / replace in file", "Edit", Some("Mod+F"), false),
            cmd("palette", "Command palette", "View", Some("Mod+K"), true),
            cmd("toggleMenuBar", "Toggle menu bar", "View", None, true),
            cmd("settings", "Settings", "Preferences", Some("Mod+,"), true),
            cmd("themeDark", "Theme: Dark", "Preferences", None, true),
            cmd("about", "About KernTeX", "Help", None, true),
            cmd("report", "Report a problem…", "Help", None, true),
        ]
    }

    #[test]
    fn mac_app_menu_follows_platform_conventions() {
        let menus = layout(&registry(), &recent(&["Thesis"]), MenuStyle::Mac);
        assert_eq!(
            titles(&menus),
            [APP_MENU_TITLE, "&File", "&Edit", "&View", "&Build", "&Preferences", WINDOW_MENU_TITLE, HELP_MENU_TITLE]
        );

        // About, Settings… (with ⌘,), Services, Hide / Hide others / Show all, Quit.
        let app = &menus[0];
        assert_eq!(app.sections.len(), 5);
        assert_eq!(ids(&app.sections[0]), ["about"]);
        assert_eq!(app.sections[0][0].label, "About KernTeX");
        assert_eq!(ids(&app.sections[1]), ["settings"]);
        assert_eq!(app.sections[1][0].label, "Settings…");
        assert_eq!(app.sections[1][0].accelerator.as_deref(), Some("CmdOrCtrl+,"));
        assert_eq!(natives(&app.sections[2]), [NativeItem::Services]);
        assert_eq!(natives(&app.sections[3]), [NativeItem::Hide, NativeItem::HideOthers, NativeItem::ShowAll]);
        assert_eq!(natives(&app.sections[4]), [NativeItem::Quit]);

        // They are not repeated in Preferences and Help; the menu bar can't be hidden.
        let all: Vec<&str> = menus[1..].iter().flat_map(|m| m.sections.iter().flatten()).map(|e| e.id.as_str()).collect();
        for id in ["about", "settings", "toggleMenuBar"] {
            assert!(!all.contains(&id), "{id} should not be outside the app menu");
        }
        assert_eq!(ids(&menus[5].sections[0]), ["themeDark"]);
        assert_eq!(ids(&menus[7].sections[0]), ["report"]);

        // File ends with Close Window, View with Full Screen; Window has Minimize and Zoom.
        assert_eq!(natives(menus[1].sections.last().unwrap()), [NativeItem::CloseWindow]);
        assert_eq!(ids(&menus[1].sections[0]), ["openFolder", "recent"]);
        assert_eq!(natives(menus[3].sections.last().unwrap()), [NativeItem::Fullscreen]);
        assert_eq!(ids(&menus[3].sections[0]), ["palette"]);
        assert_eq!(natives(&menus[6].sections[0]), [NativeItem::Minimize, NativeItem::Zoom]);
    }

    #[test]
    fn mac_edit_menu_uses_native_items() {
        let menus = layout(&registry(), &[], MenuStyle::Mac);
        let edit = &menus[2];
        use NativeItem::*;
        assert_eq!(natives(&edit.sections[0]), [Undo, Redo]);
        assert_eq!(natives(&edit.sections[1]), [Cut, Copy, Paste, SelectAll]);
        // Registry commands follow, with their key equivalent and state.
        let find = &edit.sections[2][0];
        assert_eq!((find.id.as_str(), find.label.as_str()), ("find", "Find / replace in file"));
        assert_eq!(find.accelerator.as_deref(), Some("CmdOrCtrl+F"));
        assert!(!find.enabled);
        // No custom edit:* items on macOS.
        assert!(menus.iter().flat_map(|m| m.sections.iter().flatten()).all(|e| !e.id.starts_with(EDIT_PREFIX)));
    }

    #[test]
    fn mac_shows_shortcuts_as_key_equivalents_not_text() {
        let menus = layout(&registry(), &[], MenuStyle::Mac);
        let entries: Vec<&MenuEntry> = menus.iter().flat_map(|m| m.sections.iter().flatten()).collect();
        let get = |id: &str| *entries.iter().find(|e| e.id == id).unwrap();
        assert!(entries.iter().all(|e| !e.label.contains('\t')));
        assert_eq!(get("save").accelerator.as_deref(), Some("CmdOrCtrl+S"));
        assert_eq!(get("compile").accelerator.as_deref(), Some("CmdOrCtrl+ENTER"));
        // Escape stays with the page (closing completions and dialogs).
        assert_eq!(get("cancel").accelerator, None);
        assert_eq!(get("cancel").label, "Stop compiling");
        // The standard style never registers key equivalents.
        let standard = layout(&registry(), &[], MenuStyle::Standard);
        assert!(standard.iter().flat_map(|m| m.sections.iter().flatten()).all(|e| e.accelerator.is_none() && e.native.is_none()));
    }

    #[test]
    fn mac_every_command_appears_once() {
        let mut commands = registry();
        commands.push(cmd("odd", "Something new", "Tools", None, true));
        let menus = layout(&commands, &[], MenuStyle::Mac);
        let mut ids: Vec<&str> =
            menus.iter().flat_map(|m| m.sections.iter().flatten()).filter(|e| e.native.is_none()).map(|e| e.id.as_str()).collect();
        ids.sort();
        let mut expected: Vec<&str> = commands.iter().map(|c| c.id.as_str()).filter(|id| *id != "toggleMenuBar").collect();
        expected.sort();
        assert_eq!(ids, expected);
        // An unknown group still gets its own menu, before Window and Help.
        let t = titles(&menus);
        assert_eq!(&t[t.len() - 3..], ["Tools", WINDOW_MENU_TITLE, HELP_MENU_TITLE]);
    }

    #[test]
    fn mac_structure_ignores_enabled_state() {
        let a = registry();
        let mut b = a.clone();
        for c in &mut b {
            c.enabled = !c.enabled;
        }
        assert!(same_structure(&layout(&a, &[], MenuStyle::Mac), &layout(&b, &[], MenuStyle::Mac)));
        b[3].shortcut = Some("Mod+Shift+S".into());
        assert!(!same_structure(&layout(&a, &[], MenuStyle::Mac), &layout(&b, &[], MenuStyle::Mac)));
    }
}
