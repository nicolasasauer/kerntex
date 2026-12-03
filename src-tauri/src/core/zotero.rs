//! Cite from Zotero: Better BibTeX's “Cite as you Write” endpoint, which
//! Zotero serves on this computer only (`127.0.0.1:23119`). A request opens
//! Zotero's citation picker and answers once the user has picked (or closed
//! it). Nothing leaves the computer; no account or API key is involved.
//!
//! KernTeX asks for the picks as JSON and writes the `\cite{…}` / `@key`
//! itself (`src/lib/latex/zoteroCite.ts`), so it can match the file it goes
//! into and the place of the cursor.

use super::error::{AppError, ErrorSource, Result};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Where Better BibTeX listens. Zotero's own port; it can't be changed in
/// Zotero's settings.
pub const CAYW_URL: &str = "http://127.0.0.1:23119/better-bibtex/cayw";

/// Long enough to find a few references in a large library, short enough
/// that a forgotten picker doesn't keep a request open all day.
const PICK_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const PROBE_TIMEOUT: Duration = Duration::from_secs(3);

/// `AppError::code` when Zotero (with Better BibTeX) can't be reached on this
/// computer, so the online library may stand in.
pub const UNAVAILABLE: &str = "zoteroUnavailable";

const BBT_URL: &str = "https://retorque.re/zotero-better-bibtex/installation/";

/// One reference picked in Zotero, with what the user typed next to it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Pick {
    pub citation_key: String,
    /// Page, chapter … (`label` says which).
    pub locator: Option<String>,
    pub label: Option<String>,
    pub prefix: Option<String>,
    pub suffix: Option<String>,
    pub suppress_author: bool,
}

/// Opens Zotero's citation picker and waits for the user's choice. An empty
/// list means the picker was closed without choosing anything.
pub fn pick() -> Result<Vec<Pick>> {
    pick_at(CAYW_URL)
}

pub fn pick_at(url: &str) -> Result<Vec<Pick>> {
    probe(url)?;
    let agent = ureq::AgentBuilder::new().timeout(PICK_TIMEOUT).user_agent("KernTeX").build();
    // `minimize`: Zotero's main window gets out of the way, so the user is
    // back in KernTeX after picking.
    let body = text(agent.get(url).query("format", "json").query("minimize", "true").call())?;
    parse(&body)
}

/// Is Zotero running with Better BibTeX? Answers within a few seconds, before
/// the picker is opened.
fn probe(url: &str) -> Result<()> {
    let agent = ureq::AgentBuilder::new().timeout(PROBE_TIMEOUT).user_agent("KernTeX").build();
    match text(agent.get(url).query("probe", "true").call())?.trim() {
        "ready" => Ok(()),
        "starting" => {
            Err(AppError::new(ErrorSource::Zotero, "Zotero is still starting")
                .hint("Wait until Zotero has finished starting, then try again."))
        }
        other => Err(unexpected(other)),
    }
}

pub(super) fn text(result: std::result::Result<ureq::Response, ureq::Error>) -> Result<String> {
    match result {
        Ok(r) => r.into_string().map_err(|e| unexpected(&e.to_string())),
        // Zotero answers 404 for endpoints nobody registered: Zotero runs, Better BibTeX doesn't.
        Err(ureq::Error::Status(404, _)) => Err(AppError::new(ErrorSource::Zotero, "Better BibTeX isn't installed in Zotero")
            .detail("Zotero is running, but doesn't offer what the Better BibTeX add-on adds to it.")
            .hint(format!("Install Better BibTeX ({BBT_URL}), restart Zotero and try again."))
            .code(UNAVAILABLE)),
        Err(ureq::Error::Status(code, r)) => {
            let body = r.into_string().unwrap_or_default();
            Err(AppError::new(ErrorSource::Zotero, "Zotero refused the request")
                .detail(format!("HTTP {code}: {}", body.trim()))
                .hint("Try again. If it keeps happening, restart Zotero."))
        }
        Err(ureq::Error::Transport(t)) if t.kind() == ureq::ErrorKind::ConnectionFailed => {
            Err(AppError::new(ErrorSource::Zotero, "Zotero isn't running")
                .detail(t.to_string())
                .hint("Start Zotero (with the Better BibTeX add-on), then try again.")
                .code(UNAVAILABLE))
        }
        Err(e) => Err(AppError::new(ErrorSource::Zotero, "Lost the connection to Zotero")
            .detail(e.to_string())
            .hint("Check that Zotero is still open, then try again.")),
    }
}

fn parse(body: &str) -> Result<Vec<Pick>> {
    let body = body.trim();
    if body.is_empty() {
        return Ok(Vec::new());
    }
    let picks: Vec<Pick> = serde_json::from_str(body).map_err(|e| unexpected(&e.to_string()))?;
    Ok(picks.into_iter().filter(|p| !p.citation_key.is_empty()).collect())
}

pub(super) fn unexpected(detail: &str) -> AppError {
    AppError::new(ErrorSource::Zotero, "Unexpected answer from Zotero")
        .detail(detail.chars().take(300).collect::<String>())
        .hint("Update Zotero and Better BibTeX, then try again.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    /// A one-shot HTTP server: answers each request with the next of
    /// `replies` (status, body) and returns the URL to call.
    fn serve(replies: Vec<(u16, &'static str)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/better-bibtex/cayw", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for (status, body) in replies {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap() > 2 {
                    line.clear();
                }
                let reply = format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                stream.write_all(reply.as_bytes()).unwrap();
            }
        });
        url
    }

    #[test]
    fn reads_picks() {
        let json = r#"[{"id":1,"citationKey":"knuth84","locator":"12","label":"page","prefix":"see","suffix":"","suppressAuthor":false,"item":{}},
                       {"id":2,"citationKey":"lamport94"}]"#;
        let picks = pick_at(&serve(vec![(200, "ready"), (200, json)])).unwrap();
        assert_eq!(picks.len(), 2);
        assert_eq!(picks[0].citation_key, "knuth84");
        assert_eq!(picks[0].locator.as_deref(), Some("12"));
        assert_eq!(picks[0].prefix.as_deref(), Some("see"));
        assert_eq!(picks[1], Pick { citation_key: "lamport94".into(), ..Pick::default() });
    }

    #[test]
    fn closed_picker_is_no_pick() {
        assert!(pick_at(&serve(vec![(200, "ready"), (200, "")])).unwrap().is_empty());
        assert!(pick_at(&serve(vec![(200, "ready"), (200, "[]")])).unwrap().is_empty());
    }

    #[test]
    fn explains_missing_better_bibtex() {
        let e = pick_at(&serve(vec![(404, "No endpoint found")])).unwrap_err();
        assert_eq!(e.source, ErrorSource::Zotero);
        assert!(e.title.contains("Better BibTeX"), "{}", e.title);
    }

    #[test]
    fn explains_zotero_not_running() {
        // A port nobody listens on any more.
        let url = {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            format!("http://{}/better-bibtex/cayw", l.local_addr().unwrap())
        };
        let e = pick_at(&url).unwrap_err();
        assert_eq!(e.title, "Zotero isn't running");
    }

    #[test]
    fn explains_starting_and_failures() {
        assert_eq!(pick_at(&serve(vec![(200, "starting")])).unwrap_err().title, "Zotero is still starting");
        let e = pick_at(&serve(vec![(200, "ready"), (500, "CAYW failed: boom")])).unwrap_err();
        assert!(e.detail.unwrap().contains("boom"));
        assert_eq!(pick_at(&serve(vec![(200, "ready"), (200, "<html>")])).unwrap_err().title, "Unexpected answer from Zotero");
    }
}
