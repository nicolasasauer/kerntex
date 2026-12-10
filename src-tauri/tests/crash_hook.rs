//! A panic in a background thread leaves a crash report and doesn't end the process.
//! Own test binary: the panic hook is process-wide.

use kerntex_lib::core::crash;

#[test]
fn a_panic_in_a_thread_writes_a_report_and_the_app_keeps_running() {
    let dir = std::env::temp_dir().join(format!("kerntex-crash-hook-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    crash::install(dir.clone());

    let worker = std::thread::Builder::new().name("typst-compile".into()).spawn(|| panic!("layout went wrong")).unwrap();
    assert!(worker.join().is_err(), "the panic is caught at join, like the Typst compile does");

    let report = crash::take_unseen(&dir).expect("a report was written");
    assert!(report.text.contains("Kind: panic"), "{}", report.text);
    assert!(report.text.contains("Thread: typst-compile"), "{}", report.text);
    assert!(report.text.contains("Message: layout went wrong"), "{}", report.text);
    assert!(report.text.contains(concat!("KernTeX ", env!("CARGO_PKG_VERSION"))), "{}", report.text);
    std::fs::remove_dir_all(&dir).unwrap();
}
