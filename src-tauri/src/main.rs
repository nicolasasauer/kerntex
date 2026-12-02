// Prevents an additional console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Started by Git as its `GIT_ASKPASS` program: ask the running app for
    // the sign-in, print the answer and exit, without opening a window.
    if let Some(code) = kerntex_lib::core::askpass::helper_main() {
        std::process::exit(code);
    }
    kerntex_lib::run()
}
