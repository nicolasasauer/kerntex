//! Android set-up: where projects live, and the environment Tectonic and Git
//! need to run inside the app sandbox.
//!
//! Tectonic and Git ship as executables in the APK's native library folder
//! (`libtectonic.so`, `libgit.so`, `libgit-remote-http.so`, see
//! scripts/android/). Android only lets an app execute files from that folder,
//! so everything else (caches, the Git exec directory, configuration) lives
//! in the app's private data folder and is wired up through environment
//! variables before the first engine or Git call.

use std::fs;
use std::path::{Path, PathBuf};

/// Folders the app works in.
#[derive(Debug, Clone)]
pub struct Dirs {
    /// Projects the user creates, clones or imports.
    pub projects: PathBuf,
    /// Private data (configuration, Git exec dir, trash).
    pub data: PathBuf,
    /// Recreatable data (temp files, font cache).
    pub cache: PathBuf,
}

/// The directory holding this process's native libraries, found through the
/// path our own library was loaded from. `None` when the libraries were not
/// extracted (then nothing can be executed from there).
pub fn native_lib_dir() -> Option<PathBuf> {
    let maps = fs::read_to_string("/proc/self/maps").ok()?;
    maps.lines()
        .filter_map(|l| l.split_whitespace().nth(5))
        .find(|p| p.ends_with("/libkerntex_lib.so") && !p.contains('!'))
        .and_then(|p| Path::new(p).parent().map(Path::to_path_buf))
}

/// Prepares directories and environment variables. Safe to call more than once.
pub fn init(dirs: &Dirs) {
    let set = |k: &str, v: &Path| std::env::set_var(k, v);
    let mkdir = |p: &Path| {
        let _ = fs::create_dir_all(p);
    };
    for d in [&dirs.projects, &dirs.data, &dirs.cache] {
        mkdir(d);
    }

    // A home for tools that look there (Git's global config, Tectonic's config).
    let home = dirs.data.join("home");
    mkdir(&home);
    set("HOME", &home);
    set("XDG_CONFIG_HOME", &home.join(".config"));
    set("XDG_CACHE_HOME", &dirs.cache);
    let tmp = dirs.cache.join("tmp");
    mkdir(&tmp);
    set("TMPDIR", &tmp);

    // Android keeps its CA certificates as hashed PEM files, the layout
    // OpenSSL's CApath expects (Tectonic's and Typst's downloads use OpenSSL).
    let certs = Path::new("/system/etc/security/cacerts");
    if certs.is_dir() {
        set("SSL_CERT_DIR", certs);
        set("GIT_SSL_CAPATH", certs);
    }

    // Tectonic keeps the downloaded LaTeX packages here; not in the cache
    // folder, which Android may clear when storage runs low.
    let tex_cache = dirs.data.join("tectonic");
    mkdir(&tex_cache);
    set("TECTONIC_CACHE_DIR", &tex_cache);

    // Fontconfig: system fonts, with a writable cache.
    let fc_cache = dirs.cache.join("fontconfig");
    mkdir(&fc_cache);
    let fonts_conf = dirs.data.join("fonts.conf");
    let conf = format!(
        "<?xml version=\"1.0\"?>\n<!DOCTYPE fontconfig SYSTEM \"fonts.dtd\">\n<fontconfig>\n  <dir>/system/fonts</dir>\n  <dir>/product/fonts</dir>\n  <cachedir>{}</cachedir>\n</fontconfig>\n",
        fc_cache.display()
    );
    if fs::read_to_string(&fonts_conf).ok().as_deref() != Some(conf.as_str()) {
        let _ = fs::write(&fonts_conf, conf);
    }
    set("FONTCONFIG_FILE", &fonts_conf);

    let trash = dirs.data.join("trash");
    set("KERNTEX_TRASH_DIR", &trash);
    crate::core::project::purge_app_trash(&trash, std::time::Duration::from_secs(30 * 24 * 3600));

    let Some(libs) = native_lib_dir() else {
        return;
    };
    let tectonic = libs.join("libtectonic.so");
    if tectonic.is_file() {
        set("KERNTEX_TECTONIC", &tectonic);
    }

    // Git finds its helpers (git-remote-https, and git itself for sub-commands)
    // by name in its exec path: link them there under their real names.
    let git = libs.join("libgit.so");
    if git.is_file() {
        let exec = dirs.data.join("git-core");
        mkdir(&exec);
        let links = [("git", "libgit.so"), ("git-remote-http", "libgit-remote-http.so"), ("git-remote-https", "libgit-remote-http.so")];
        for (name, lib) in links {
            let link = exec.join(name);
            let target = libs.join(lib);
            // The library folder changes with every app update: re-point stale links.
            if fs::read_link(&link).ok().as_deref() != Some(target.as_path()) {
                let _ = fs::remove_file(&link);
                let _ = std::os::unix::fs::symlink(&target, &link);
            }
        }
        let templates = dirs.data.join("git-templates");
        mkdir(&templates);
        set("GIT_EXEC_PATH", &exec);
        set("GIT_TEMPLATE_DIR", &templates);
        set("KERNTEX_GIT", &exec.join("git"));
        std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
        // Sign-ins saved in the app (Git panel → “Sign in”), in Git's own
        // credential-store format.
        let creds = home.join(".git-credentials");
        set("KERNTEX_GIT_CREDENTIALS", &creds);
        let path = std::env::var("PATH").unwrap_or_else(|_| "/system/bin".into());
        std::env::set_var("PATH", format!("{}:{path}", exec.display()));
    }
}
