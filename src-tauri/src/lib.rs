//! KernTeX desktop app. Domain logic lives in [`core`] (Tauri-free);
//! [`commands`] exposes it to the web UI and [`mcp`] to AI agents.
//!
//! Without the `app` feature only [`core`] and [`mcp`] are built; the Flutter
//! shell uses the core that way (`ffi/`).

#[cfg(feature = "app")]
pub mod commands;
pub mod core;
pub mod mcp;
#[cfg(target_os = "android")]
pub mod mobile;

#[cfg(all(feature = "app", desktop))]
use tauri::Emitter;
#[cfg(feature = "app")]
use tauri::Manager;

#[cfg(feature = "app")]
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Local crash reports (core/crash.rs), set up before anything can panic.
    if let Some(dir) = core::crash::default_dir(APP_ID) {
        core::crash::install(dir);
    }
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(commands::AppState::default());
    // Menu items carry command ids; the frontend runs them (src/lib/menu.svelte.ts).
    // Phones and tablets have no menu bar.
    #[cfg(desktop)]
    let builder = builder.on_menu_event(|app, event| {
        let _ = app.emit(commands::MENU_EVENT, event.id().as_ref());
    });
    builder
        .setup(|app| {
            #[cfg(target_os = "android")]
            {
                let p = app.path();
                let data = p.app_data_dir()?;
                let dirs = mobile::Dirs { projects: data.join("projects"), cache: p.app_cache_dir()?, data };
                mobile::init(&dirs);
                app.manage(dirs);
            }
            let hub = mcp::Hub::new(commands::TauriFrontend(app.handle().clone()));
            hub.set_compile_control(app.state::<commands::AppState>().compile.clone());
            app.manage(hub.clone());
            // AI assistants connect from other programs on the same computer; not on Android.
            #[cfg(not(target_os = "android"))]
            tauri::async_runtime::spawn(hub.listen());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::detect_engines,
            commands::take_crash_report,
            commands::open_crash_folder,
            commands::is_store_install,
            commands::open_store_review,
            commands::open_project,
            commands::read_tree,
            commands::project_exists,
            commands::read_file,
            commands::write_file,
            commands::watch_project,
            commands::unwatch_project,
            commands::create_file,
            commands::create_dir,
            commands::rename_path,
            commands::trash_path,
            commands::import_files,
            commands::read_binary,
            commands::scan_refs,
            commands::search_project,
            commands::replace_in_files,
            commands::replace_in_text,
            commands::zotero_pick,
            commands::zotero_search,
            commands::zotero_resolve,
            commands::zotero_export,
            commands::zotero_web_account,
            commands::zotero_web_connect,
            commands::zotero_web_disconnect,
            commands::save_project_settings,
            commands::tex_root,
            commands::spell_check,
            commands::spell_suggest,
            commands::spell_add_word,
            commands::new_project,
            commands::welcome_project,
            commands::typst_welcome_project,
            commands::import_zip,
            commands::export_zip,
            commands::read_pdf,
            commands::export_pdf,
            commands::compile,
            commands::cancel_compile,
            commands::synctex_forward,
            commands::synctex_backward,
            commands::git_status,
            commands::git_diff,
            commands::git_file_bytes,
            commands::git_log,
            commands::git_commit_files,
            commands::git_commit_diff,
            commands::git_discard,
            commands::git_suggest_message,
            commands::git_init,
            commands::git_commit,
            commands::git_pull,
            commands::git_push,
            commands::git_cancel,
            commands::git_askpass_respond,
            commands::git_set_remote,
            commands::git_set_identity,
            commands::git_abort_merge,
            commands::git_fetch,
            commands::git_resolve_conflict,
            commands::mcp_configure,
            commands::mcp_respond,
            commands::mcp_clients,
            commands::mcp_disconnect,
            commands::mcp_setup,
            commands::mcp_install_link,
            commands::mcp_add_to_claude_code,
            commands::platform_info,
            commands::list_projects,
            commands::delete_project,
            commands::git_clone,
            commands::git_logins,
            commands::git_save_login,
            commands::git_remove_login,
            commands::github_sign_in_start,
            commands::github_sign_in_pending,
            commands::github_sign_in_poll,
            commands::github_sign_in_cancel,
            commands::upload_file,
            commands::upload_zip,
            commands::export_for_share,
            commands::set_menu,
        ])
        .run(tauri::generate_context!())
        .unwrap_or_else(|e| {
            // E.g. no usable WebView2: note it and exit, instead of a panic.
            core::crash::record_error("KernTeX couldn't start", &e.to_string());
            eprintln!("error while running KernTeX: {e}");
            std::process::exit(1);
        });
}

/// The app identifier from tauri.conf.json (also the local data folder's name).
#[cfg(feature = "app")]
const APP_ID: &str = "io.github.nicolasasauer.kerntex";
