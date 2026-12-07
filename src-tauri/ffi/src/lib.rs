//! KernTeX's core as a C library, for user interfaces that aren't Tauri
//! (the Flutter shell in `mobile/`, see docs/flutter.md).
//!
//! The interface is three functions and one callback:
//!
//! - [`kerntex_start`] once, with the app's folders and the callback;
//! - [`kerntex_call`] for every command: it returns at once, the work runs on
//!   its own thread and the answer arrives through the callback;
//! - [`kerntex_free`] for every string the library handed out.
//!
//! Everything is JSON in UTF-8. The commands, their arguments and results are
//! the ones of the Tauri app (`src/lib/api.ts`), so both user interfaces talk
//! to the core the same way; [`shell::Shell::call`] lists them. The callback
//! receives either an answer, `{"id": 7, "ok": true, "value": …}` or
//! `{"id": 7, "ok": false, "error": {source, title, detail, hint, code?}}`,
//! or an event, `{"event": "compile://progress", "payload": …}`.

pub mod shell;

use serde_json::{json, Value};
use shell::{Dirs, Shell};
use std::ffi::{c_char, CStr, CString};
use std::sync::{Arc, OnceLock, RwLock};

/// Receives one message; the receiver owns the string and gives it back with
/// [`kerntex_free`]. Called from any thread.
pub type Sink = extern "C" fn(*mut c_char);

static SHELL: OnceLock<Arc<Shell>> = OnceLock::new();
/// Replaceable: after a Flutter hot restart the old callback is gone.
static SINK: RwLock<Option<Sink>> = RwLock::new(None);

fn send(message: Value) {
    let sink = *SINK.read().unwrap_or_else(|e| e.into_inner());
    // serde_json escapes NUL, so the text never contains one.
    if let (Some(sink), Ok(text)) = (sink, CString::new(message.to_string())) {
        sink(text.into_raw());
    }
}

fn into_c(message: Value) -> *mut c_char {
    CString::new(message.to_string()).map(CString::into_raw).unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// `text` is null or a NUL-terminated string that stays valid during the call.
unsafe fn text(text: *const c_char) -> Option<String> {
    if text.is_null() {
        return None;
    }
    CStr::from_ptr(text).to_str().ok().map(str::to_owned)
}

fn invalid(what: &str) -> Value {
    json!({ "source": "app", "title": format!("Invalid {what}"), "detail": null, "hint": "Please report this on GitHub." })
}

/// Prepares the core. `config` is `{"projects": …, "data": …, "cache": …}`:
/// the folders for the user's projects, the app's private data and what can
/// be recreated. Returns null, or an error as JSON (free it with
/// [`kerntex_free`]). Calling it again only replaces `sink`.
///
/// # Safety
/// `config` is a NUL-terminated UTF-8 string; `sink` stays callable until the
/// next call of this function.
#[no_mangle]
pub unsafe extern "C" fn kerntex_start(config: *const c_char, sink: Sink) -> *mut c_char {
    *SINK.write().unwrap_or_else(|e| e.into_inner()) = Some(sink);
    if SHELL.get().is_some() {
        return std::ptr::null_mut();
    }
    let Some(dirs) = text(config).and_then(|t| serde_json::from_str::<Dirs>(&t).ok()) else {
        return into_c(invalid("start configuration"));
    };
    let _ = SHELL.set(Arc::new(Shell::new(dirs, Arc::new(|event, payload| send(json!({ "event": event, "payload": payload }))))));
    std::ptr::null_mut()
}

/// Runs `command` with `args` (a JSON object) on its own thread. The answer
/// arrives through the callback with the same `id`.
///
/// # Safety
/// `command` and `args` are NUL-terminated UTF-8 strings that stay valid
/// during the call (they are copied).
#[no_mangle]
pub unsafe extern "C" fn kerntex_call(id: u64, command: *const c_char, args: *const c_char) {
    let command = text(command);
    let args = text(args).map(|t| serde_json::from_str::<Value>(&t));
    std::thread::spawn(move || {
        let result = match (SHELL.get(), command, args) {
            (None, _, _) => Err(invalid("call: kerntex_start comes first")),
            (Some(shell), Some(command), Some(Ok(args))) => {
                shell.call(&command, args).map_err(|e| serde_json::to_value(e).unwrap_or_else(|_| invalid("error")))
            }
            _ => Err(invalid("call")),
        };
        send(match result {
            Ok(value) => json!({ "id": id, "ok": true, "value": value }),
            Err(error) => json!({ "id": id, "ok": false, "error": error }),
        });
    });
}

/// Gives back a string this library handed out. Null is fine.
///
/// # Safety
/// `text` came from this library and is freed only once.
#[no_mangle]
pub unsafe extern "C" fn kerntex_free(text: *mut c_char) {
    if !text.is_null() {
        drop(CString::from_raw(text));
    }
}
