//! Searching the Zotero library and exporting entries from it, through
//! Better BibTeX's JSON-RPC endpoint on this computer (`127.0.0.1:23119`).
//!
//! Used by the `\cite{` completion (live search) and to add cited entries to
//! the project's `.bib` file, so no hand-made export is needed. The picker
//! (“Cite as you Write”) lives in [`super::zotero`].

use super::error::{AppError, ErrorSource, Result};
use super::zotero::{text, unexpected};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::time::Duration;

pub const RPC_URL: &str = "http://127.0.0.1:23119/better-bibtex/json-rpc";

/// Searching runs while the user types: give up quickly.
const SEARCH_TIMEOUT: Duration = Duration::from_secs(5);
/// Exporting runs Zotero's translator, which can take a moment.
const EXPORT_TIMEOUT: Duration = Duration::from_secs(60);
/// More is noise in a completion list.
pub const MAX_RESULTS: usize = 30;

/// A Zotero item with a citation key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub key: String,
    pub title: Option<String>,
    /// Family names (or the full name of organisations).
    pub authors: Vec<String>,
    pub year: Option<String>,
    /// CSL type: `book`, `article-journal` …
    pub kind: String,
    /// Where the item is: the library's name in Zotero ("My Library", a group),
    /// or [`super::zotero_web::LIBRARY`] for the online library.
    pub library: String,
    /// The item's key in the online library (zotero.org) only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
}

/// Items matching `query` like Zotero's search box (title, creator, year),
/// or whose citation key contains it.
pub fn search(query: &str) -> Result<Vec<Found>> {
    search_at(RPC_URL, query)
}

pub fn search_at(url: &str, query: &str) -> Result<Vec<Found>> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    // Two searches in one batch: Zotero's title/creator/year search, and
    // Better BibTeX's own, which also looks at citation keys.
    let by_fields = json!([
        ["ignore_feeds"],
        ["itemType", "isNot", "attachment"],
        ["itemType", "isNot", "note"],
        ["quicksearch-titleCreatorYear", "contains", query]
    ]);
    let batch = json!([request(1, "item.search", json!([by_fields])), request(2, "item.search", json!([query]))]);
    let answers = call(url, &batch, SEARCH_TIMEOUT)?;
    let mut found: Vec<Found> = Vec::new();
    for answer in answers.as_array().ok_or_else(|| unexpected("not a batch answer"))? {
        for item in result(answer)?.as_array().into_iter().flatten() {
            if let Some(f) = from_csl(item) {
                if !found.iter().any(|x| x.key == f.key) {
                    found.push(f);
                }
            }
        }
    }
    found.truncate(MAX_RESULTS);
    Ok(found)
}

/// The items with these citation keys (in any library). Keys Zotero doesn't
/// know are left out.
pub fn resolve(keys: &[String]) -> Result<Vec<Found>> {
    resolve_at(RPC_URL, keys)
}

pub fn resolve_at(url: &str, keys: &[String]) -> Result<Vec<Found>> {
    if keys.is_empty() {
        return Ok(Vec::new());
    }
    let mut terms = vec![json!(["joinMode", "any"])];
    terms.extend(keys.iter().map(|k| json!(["citationKey", "is", k])));
    let answer = call(url, &request(1, "item.search", json!([terms])), SEARCH_TIMEOUT)?;
    let mut found: Vec<Found> = Vec::new();
    for item in result(&answer)?.as_array().into_iter().flatten() {
        if let Some(f) = from_csl(item).filter(|f| keys.contains(&f.key)) {
            if !found.iter().any(|x| x.key == f.key) {
                found.push(f);
            }
        }
    }
    Ok(found)
}

/// One entry to export: its key and the library it is in.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Wanted {
    pub key: String,
    pub library: String,
    /// The online item ([`Found::item`]).
    #[serde(default)]
    pub item: Option<String>,
}

/// The entries as `.bib` text, written by Better BibTeX (`biblatex`: Better
/// BibLaTeX, else Better BibTeX).
pub fn export(wanted: &[Wanted], biblatex: bool) -> Result<String> {
    export_at(RPC_URL, wanted, biblatex)
}

pub fn export_at(url: &str, wanted: &[Wanted], biblatex: bool) -> Result<String> {
    let translator = if biblatex { "Better BibLaTeX" } else { "Better BibTeX" };
    let mut by_library: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for w in wanted {
        let keys = by_library.entry(w.library.as_str()).or_default();
        if !keys.contains(&w.key.as_str()) {
            keys.push(&w.key);
        }
    }
    let mut out = String::new();
    for (library, keys) in by_library {
        let answer = call(url, &request(1, "item.export", json!([keys, translator, library])), EXPORT_TIMEOUT)?;
        let bib = result(&answer)?.as_str().ok_or_else(|| unexpected("the export isn't text"))?.trim().to_string();
        if !bib.is_empty() {
            if !out.is_empty() {
                out.push_str("\n\n");
            }
            out.push_str(&bib);
        }
    }
    Ok(out)
}

fn request(id: u32, method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "method": method, "params": params, "id": id })
}

fn call(url: &str, body: &Value, timeout: Duration) -> Result<Value> {
    let agent = ureq::AgentBuilder::new().timeout(timeout).user_agent("KernTeX").build();
    let reply = text(agent.post(url).set("Content-Type", "application/json").send_string(&body.to_string()))?;
    serde_json::from_str(&reply).map_err(|e| unexpected(&e.to_string()))
}

/// The `result` of a JSON-RPC answer, or its error as an [`AppError`].
fn result(answer: &Value) -> Result<&Value> {
    if let Some(err) = answer.get("error") {
        let message = err["message"].as_str().unwrap_or("unknown error");
        return Err(AppError::new(ErrorSource::Zotero, "Zotero couldn't do it")
            .detail(message.to_string())
            .hint("Check that the references still exist in Zotero, then try again."));
    }
    answer.get("result").ok_or_else(|| unexpected("no result"))
}

/// An item of Better BibTeX's search answer (CSL-JSON plus `citekey`).
fn from_csl(item: &Value) -> Option<Found> {
    let key = item["citekey"].as_str().or_else(|| item["citation-key"].as_str())?.trim();
    if key.is_empty() {
        return None;
    }
    let authors = ["author", "editor"]
        .iter()
        .find_map(|role| item[*role].as_array().filter(|a| !a.is_empty()))
        .map(|names| names.iter().filter_map(|n| n["family"].as_str().or_else(|| n["literal"].as_str()).map(str::to_string)).collect())
        .unwrap_or_default();
    let year = item["issued"]["date-parts"][0][0]
        .as_i64()
        .map(|y| y.to_string())
        .or_else(|| item["issued"]["date-parts"][0][0].as_str().map(str::to_string))
        .or_else(|| item["issued"]["raw"].as_str().and_then(|r| r.get(..4)).map(str::to_string));
    Some(Found {
        key: key.to_string(),
        title: item["title"].as_str().map(str::to_string),
        authors,
        year,
        kind: item["type"].as_str().unwrap_or("document").to_string(),
        library: item["library"].as_str().unwrap_or("My Library").to_string(),
        item: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;

    /// Answers each request with the next of `replies`; the request bodies
    /// come out of the returned receiver.
    fn serve(replies: Vec<String>) -> (String, mpsc::Receiver<Value>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/better-bibtex/json-rpc", listener.local_addr().unwrap());
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for body in replies {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let (mut line, mut length) = (String::new(), 0);
                while reader.read_line(&mut line).unwrap() > 2 {
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = v.trim().parse().unwrap();
                    }
                    line.clear();
                }
                let mut request = vec![0; length];
                reader.read_exact(&mut request).unwrap();
                let _ = tx.send(serde_json::from_slice(&request).unwrap());
                let reply = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                stream.write_all(reply.as_bytes()).unwrap();
            }
        });
        (url, rx)
    }

    const KNUTH: &str = r#"{"id":"1","type":"book","title":"The TeXbook","author":[{"family":"Knuth","given":"Donald E."}],"issued":{"date-parts":[[1984]]},"library":"My Library","citekey":"knuth84"}"#;
    const ISO: &str = r#"{"type":"standard","title":"Paper sizes","author":[{"literal":"ISO"}],"issued":{"date-parts":[["2007","5"]]},"library":"Lab group","citekey":"iso216"}"#;
    const NO_KEY: &str = r#"{"type":"webpage","title":"Untitled","citekey":""}"#;

    #[test]
    fn searches_fields_and_keys_in_one_batch() {
        let reply =
            format!(r#"[{{"jsonrpc":"2.0","result":[{KNUTH},{NO_KEY}],"id":1}},{{"jsonrpc":"2.0","result":[{KNUTH},{ISO}],"id":2}}]"#);
        let (url, requests) = serve(vec![reply]);
        let found = search_at(&url, " tex ").unwrap();
        let batch = requests.recv().unwrap();
        assert_eq!(batch[0]["method"], "item.search");
        assert_eq!(batch[0]["params"][0][3], json!(["quicksearch-titleCreatorYear", "contains", "tex"]));
        assert_eq!(batch[1]["params"], json!(["tex"]));
        assert_eq!(
            found,
            vec![
                Found {
                    key: "knuth84".into(),
                    title: Some("The TeXbook".into()),
                    authors: vec!["Knuth".into()],
                    year: Some("1984".into()),
                    kind: "book".into(),
                    library: "My Library".into(),
                    item: None
                },
                Found {
                    key: "iso216".into(),
                    title: Some("Paper sizes".into()),
                    authors: vec!["ISO".into()],
                    year: Some("2007".into()),
                    kind: "standard".into(),
                    library: "Lab group".into(),
                    item: None
                },
            ]
        );
    }

    #[test]
    fn empty_query_asks_nothing() {
        assert!(search_at("http://127.0.0.1:9/unused", "  ").unwrap().is_empty());
        assert!(resolve_at("http://127.0.0.1:9/unused", &[]).unwrap().is_empty());
    }

    #[test]
    fn resolves_exact_keys() {
        let reply = format!(r#"{{"jsonrpc":"2.0","result":[{KNUTH},{ISO}],"id":1}}"#);
        let (url, requests) = serve(vec![reply]);
        let found = resolve_at(&url, &["iso216".into(), "missing".into()]).unwrap();
        assert_eq!(found.iter().map(|f| f.key.as_str()).collect::<Vec<_>>(), ["iso216"]);
        let req = requests.recv().unwrap();
        assert_eq!(req["params"][0], json!([["joinMode", "any"], ["citationKey", "is", "iso216"], ["citationKey", "is", "missing"]]));
    }

    #[test]
    fn exports_per_library() {
        let (url, requests) = serve(vec![
            r#"{"jsonrpc":"2.0","result":"@standard{iso216,\n}\n","id":1}"#.into(),
            r#"{"jsonrpc":"2.0","result":"@book{knuth84,\n}\n","id":1}"#.into(),
        ]);
        let wanted = [
            Wanted { key: "knuth84".into(), library: "My Library".into(), item: None },
            Wanted { key: "iso216".into(), library: "Lab group".into(), item: None },
            Wanted { key: "knuth84".into(), library: "My Library".into(), item: None },
        ];
        let bib = export_at(&url, &wanted, true).unwrap();
        assert_eq!(bib, "@standard{iso216,\n}\n\n@book{knuth84,\n}");
        assert_eq!(requests.recv().unwrap()["params"], json!([["iso216"], "Better BibLaTeX", "Lab group"]));
        assert_eq!(requests.recv().unwrap()["params"], json!([["knuth84"], "Better BibLaTeX", "My Library"]));
    }

    #[test]
    fn reports_zotero_errors() {
        let (url, _r) = serve(vec![r#"{"jsonrpc":"2.0","error":{"code":-32602,"message":"not found: nope"},"id":null}"#.into()]);
        let e = export_at(&url, &[Wanted { key: "nope".into(), library: "My Library".into(), item: None }], false).unwrap_err();
        assert_eq!(e.source, ErrorSource::Zotero);
        assert!(e.detail.unwrap().contains("not found: nope"));
    }
}
