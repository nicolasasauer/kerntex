//! The online Zotero library (zotero.org Web API), for where Zotero with
//! Better BibTeX isn't running on this computer, e.g. on Android. Optional:
//! nothing is sent anywhere until the user connects an API key, and the local
//! Zotero is always asked first.
//!
//! The key lives in a file in KernTeX's app data folder, readable only by
//! the user's account, and is only ever sent to api.zotero.org.
//!
//! Citation keys: Zotero's own `citationKey` field, else a key Better BibTeX
//! pinned into *Extra* (`Citation Key: …`), else one made up like
//! `knuth1984texbook`. Exported entries carry that key.

use super::error::{AppError, ErrorSource, Result};
use super::zotero_library::{Found, Wanted, MAX_RESULTS};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

pub const API_URL: &str = "https://api.zotero.org";
/// What [`Found::library`] says for items of the online library.
pub const LIBRARY: &str = "zotero.org";
/// Where the user creates a read-only key for KernTeX.
pub const NEW_KEY_URL: &str =
    "https://www.zotero.org/settings/keys/new?name=KernTeX&library_access=1&notes_access=0&write_access=0&all_groups=none";

/// A connected account, as stored.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub api_key: String,
    pub user_id: u64,
    pub username: String,
}

/// What the UI may know about the account: never the key.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AccountInfo {
    pub username: String,
    pub user_id: u64,
}

impl Account {
    pub fn info(&self) -> AccountInfo {
        AccountInfo { username: self.username.clone(), user_id: self.user_id }
    }
}

pub fn load(file: &Path) -> Option<Account> {
    serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()
}

fn store(file: &Path, account: &Account) -> Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| AppError::io("create", dir, e))?;
    }
    let tmp = file.with_extension("tmp");
    {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut f = options.open(&tmp).map_err(|e| AppError::io("save", &tmp, e))?;
        std::io::Write::write_all(&mut f, serde_json::to_string(account).unwrap_or_default().as_bytes())
            .map_err(|e| AppError::io("save", &tmp, e))?;
    }
    std::fs::rename(&tmp, file).map_err(|e| AppError::io("save", file, e))
}

pub fn disconnect(file: &Path) -> Result<()> {
    match std::fs::remove_file(file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(AppError::io("remove", file, e)),
        _ => Ok(()),
    }
}

/// Checks `api_key` with zotero.org and saves it with the account it belongs to.
pub fn connect(file: &Path, api_key: &str) -> Result<AccountInfo> {
    connect_at(API_URL, file, api_key)
}

pub fn connect_at(api: &str, file: &Path, api_key: &str) -> Result<AccountInfo> {
    let api_key = api_key.trim();
    if api_key.is_empty() || !api_key.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(AppError::new(ErrorSource::Zotero, "That isn't a Zotero API key")
            .hint("Copy the key zotero.org shows after “Save Key” — 24 letters and digits."));
    }
    let info = get_json(api, api_key, "/keys/current", &[])?;
    let user_id = info["userID"].as_u64().ok_or_else(|| unexpected("no userID"))?;
    if info["access"]["user"]["library"].as_bool() != Some(true) {
        return Err(AppError::new(ErrorSource::Zotero, "This key can't read your library")
            .hint("Create a key with “Allow library access” ticked, then connect again."));
    }
    let account = Account { api_key: api_key.to_string(), user_id, username: info["username"].as_str().unwrap_or("").to_string() };
    store(file, &account)?;
    Ok(account.info())
}

/// Items of the online library matching `query` (title, creator, year).
pub fn search(account: &Account, query: &str) -> Result<Vec<Found>> {
    search_at(API_URL, account, query)
}

pub fn search_at(api: &str, account: &Account, query: &str) -> Result<Vec<Found>> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let limit = MAX_RESULTS.to_string();
    let path = format!("/users/{}/items/top", account.user_id);
    let items =
        get_json(api, &account.api_key, &path, &[("q", query), ("qmode", "titleCreatorYear"), ("limit", &limit), ("format", "json")])?;
    let mut found = Vec::new();
    for item in items.as_array().into_iter().flatten() {
        if let Some(f) = from_item(item) {
            if !found.iter().any(|x: &Found| x.key == f.key) {
                found.push(f);
            }
        }
    }
    Ok(found)
}

/// The items with these citation keys. Only keys stored in Zotero (its
/// citation key field or a pinned Better BibTeX key) can be found this way.
pub fn resolve(account: &Account, keys: &[String]) -> Result<Vec<Found>> {
    resolve_at(API_URL, account, keys)
}

pub fn resolve_at(api: &str, account: &Account, keys: &[String]) -> Result<Vec<Found>> {
    let path = format!("/users/{}/items", account.user_id);
    let mut found = Vec::new();
    for key in keys {
        let items = get_json(api, &account.api_key, &path, &[("q", key), ("qmode", "everything"), ("limit", "25"), ("format", "json")])?;
        if let Some(f) = items.as_array().into_iter().flatten().filter_map(from_item).find(|f| &f.key == key) {
            found.push(f);
        }
    }
    Ok(found)
}

/// `.bib` text for these items, as zotero.org exports them, with each entry
/// under the citation key KernTeX showed.
pub fn export(account: &Account, wanted: &[Wanted], biblatex: bool) -> Result<String> {
    export_at(API_URL, account, wanted, biblatex)
}

pub fn export_at(api: &str, account: &Account, wanted: &[Wanted], biblatex: bool) -> Result<String> {
    let format = if biblatex { "biblatex" } else { "bibtex" };
    let mut out: Vec<String> = Vec::new();
    let mut done: Vec<&str> = Vec::new();
    for w in wanted {
        let Some(item) = w.item.as_deref() else { continue };
        if done.contains(&item) {
            continue;
        }
        done.push(item);
        let path = format!("/users/{}/items/{item}", account.user_id);
        let bib = get_text(api, &account.api_key, &path, &[("format", format)])?;
        if let Some(entry) = rekey(bib.trim(), &w.key) {
            out.push(entry);
        }
    }
    Ok(out.join("\n\n"))
}

// ---------- Local first, then online ----------

/// The local Zotero can't be asked: use the online library, if connected.
fn fall_back<T>(local: Result<T>, account: Option<&Account>, online: impl FnOnce(&Account) -> Result<T>) -> Result<T> {
    match (local, account) {
        (Err(e), Some(a)) if e.code == Some(super::zotero::UNAVAILABLE) => online(a),
        (r, _) => r,
    }
}

/// Searches the local Zotero, or the online library when it isn't running.
pub fn search_anywhere(account: Option<&Account>, query: &str) -> Result<Vec<Found>> {
    fall_back(super::zotero_library::search(query), account, |a| search(a, query))
}

pub fn resolve_anywhere(account: Option<&Account>, keys: &[String]) -> Result<Vec<Found>> {
    fall_back(super::zotero_library::resolve(keys), account, |a| resolve(a, keys))
}

/// Entries of the online library come from zotero.org, all others from the local Zotero.
pub fn export_anywhere(account: Option<&Account>, wanted: &[Wanted], biblatex: bool) -> Result<String> {
    let (online, local): (Vec<Wanted>, Vec<Wanted>) = wanted.iter().cloned().partition(|w| w.library == LIBRARY && w.item.is_some());
    let mut parts = Vec::new();
    if !local.is_empty() {
        parts.push(super::zotero_library::export(&local, biblatex)?);
    }
    if !online.is_empty() {
        let account = account.ok_or_else(|| {
            AppError::new(ErrorSource::Zotero, "Not connected to zotero.org")
                .hint("Connect your Zotero account in Settings → Zotero, then try again.")
        })?;
        parts.push(export(account, &online, biblatex)?);
    }
    Ok(parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join("\n\n"))
}

/// The first entry of `bib` with its key replaced by `key`.
fn rekey(bib: &str, key: &str) -> Option<String> {
    let at = bib.find('@')?;
    let open = at + bib[at..].find(['{', '('])?;
    let comma = open + bib[open..].find(',')?;
    Some(format!("{}{key}{}", &bib[at..=open], &bib[comma..]))
}

/// An item of the Web API (`format=json`).
fn from_item(item: &Value) -> Option<Found> {
    let data = &item["data"];
    let kind = data["itemType"].as_str()?;
    if kind == "attachment" || kind == "note" || kind == "annotation" {
        return None;
    }
    let authors: Vec<String> = data["creators"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["creatorType"].as_str().is_none_or(|t| t == "author" || t == "editor"))
        .filter_map(|c| c["lastName"].as_str().or_else(|| c["name"].as_str()).filter(|n| !n.is_empty()).map(str::to_string))
        .collect();
    let year = item["meta"]["parsedDate"]
        .as_str()
        .or_else(|| data["date"].as_str())
        .and_then(|d| d.split(|c: char| !c.is_ascii_digit()).find(|p| p.len() == 4))
        .map(str::to_string);
    let title = data["title"].as_str().filter(|t| !t.is_empty()).map(str::to_string);
    let key = stored_key(data).unwrap_or_else(|| made_up_key(authors.first().map(String::as_str), year.as_deref(), title.as_deref()));
    Some(Found {
        key,
        title,
        authors,
        year,
        kind: kind.to_string(),
        library: LIBRARY.to_string(),
        item: Some(item["key"].as_str().or_else(|| data["key"].as_str())?.to_string()),
    })
}

/// Zotero's citation key field, or `Citation Key: …` in *Extra*.
fn stored_key(data: &Value) -> Option<String> {
    if let Some(k) = data["citationKey"].as_str().map(str::trim).filter(|k| !k.is_empty()) {
        return Some(k.to_string());
    }
    data["extra"].as_str()?.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        let name = name.trim().to_ascii_lowercase();
        (name == "citation key" || name == "bibtex").then(|| value.trim().to_string()).filter(|v| !v.is_empty())
    })
}

/// `knuth1984texbook`: family name, year, first word of the title that
/// isn't a short function word, in plain ASCII.
fn made_up_key(author: Option<&str>, year: Option<&str>, title: Option<&str>) -> String {
    const SKIP: &[&str] = &["a", "an", "the", "der", "die", "das", "ein", "eine", "le", "la", "les", "on", "of", "and", "und", "for"];
    let word = title
        .unwrap_or("")
        .split(|c: char| !c.is_alphanumeric())
        .map(ascii)
        .find(|w| !w.is_empty() && !SKIP.contains(&w.as_str()))
        .unwrap_or_default();
    let key = format!("{}{}{}", ascii(author.unwrap_or("anon")), year.unwrap_or(""), word);
    if key.is_empty() {
        "zotero".into()
    } else {
        key
    }
}

/// Lower-case ASCII letters and digits of `s`, accents dropped (`Müller` → `muller`).
fn ascii(s: &str) -> String {
    let mut out = String::new();
    for c in s.to_lowercase().chars() {
        let mapped = match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ą' => "a",
            'ç' | 'ć' | 'č' => "c",
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ę' | 'ě' => "e",
            'ì' | 'í' | 'î' | 'ï' => "i",
            'ñ' | 'ń' | 'ň' => "n",
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ő' => "o",
            'ù' | 'ú' | 'û' | 'ü' | 'ű' | 'ů' => "u",
            'ý' | 'ÿ' => "y",
            'š' | 'ś' => "s",
            'ž' | 'ź' | 'ż' => "z",
            'ł' => "l",
            'ř' => "r",
            'ß' => "ss",
            'æ' => "ae",
            'œ' => "oe",
            c if c.is_ascii_alphanumeric() => {
                out.push(c);
                continue;
            }
            _ => "",
        };
        out.push_str(mapped);
    }
    out
}

fn agent() -> Result<ureq::Agent> {
    let tls = native_tls::TlsConnector::new().map_err(|e| offline(&e.to_string()))?;
    Ok(ureq::AgentBuilder::new().tls_connector(Arc::new(tls)).timeout(Duration::from_secs(15)).user_agent("KernTeX").build())
}

fn get(api: &str, key: &str, path: &str, query: &[(&str, &str)]) -> Result<ureq::Response> {
    let mut req = agent()?.get(&format!("{api}{path}")).set("Zotero-API-Version", "3").set("Zotero-API-Key", key);
    for (name, value) in query {
        req = req.query(name, value);
    }
    req.call().map_err(|e| match e {
        ureq::Error::Status(403, _) | ureq::Error::Status(401, _) => {
            AppError::new(ErrorSource::Zotero, "zotero.org didn't accept the API key")
                .hint("The key may have been deleted or lacks library access. Connect again in Settings → Zotero.")
        }
        ureq::Error::Status(429, _) => {
            AppError::new(ErrorSource::Zotero, "zotero.org asks KernTeX to slow down").hint("Wait a minute, then try again.")
        }
        ureq::Error::Status(code, r) => AppError::new(ErrorSource::Zotero, "zotero.org refused the request")
            .detail(format!("HTTP {code}: {}", r.into_string().unwrap_or_default().trim()))
            .hint("Try again later."),
        e => offline(&e.to_string()),
    })
}

fn get_json(api: &str, key: &str, path: &str, query: &[(&str, &str)]) -> Result<Value> {
    get(api, key, path, query)?.into_json().map_err(|e| unexpected(&e.to_string()))
}

fn get_text(api: &str, key: &str, path: &str, query: &[(&str, &str)]) -> Result<String> {
    get(api, key, path, query)?.into_string().map_err(|e| unexpected(&e.to_string()))
}

fn offline(detail: &str) -> AppError {
    AppError::new(ErrorSource::Zotero, "Couldn't reach zotero.org")
        .detail(detail.to_string())
        .hint("Check your internet connection and try again.")
}

fn unexpected(detail: &str) -> AppError {
    AppError::new(ErrorSource::Zotero, "Unexpected answer from zotero.org").detail(detail.chars().take(300).collect::<String>())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;

    /// Answers each request with the next of `replies`; request lines (with
    /// the API key header) come out of the receiver.
    fn serve(replies: Vec<(u16, String)>) -> (String, mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for (status, body) in replies {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let (mut line, mut head) = (String::new(), String::new());
                while reader.read_line(&mut line).unwrap() > 2 {
                    head.push_str(&line);
                    line.clear();
                }
                let _ = tx.send(head);
                let reply = format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                stream.write_all(reply.as_bytes()).unwrap();
            }
        });
        (url, rx)
    }

    fn account() -> Account {
        Account { api_key: "abc123".into(), user_id: 42, username: "ada".into() }
    }

    fn temp_file(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("kerntex-zotero-web-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("zotero-web.json")
    }

    #[test]
    fn connects_and_stores_the_key() {
        let (url, requests) =
            serve(vec![(200, r#"{"key":"abc123","userID":42,"username":"ada","access":{"user":{"library":true}}}"#.into())]);
        let file = temp_file("connect");
        assert_eq!(connect_at(&url, &file, " abc123 ").unwrap(), AccountInfo { username: "ada".into(), user_id: 42 });
        assert_eq!(load(&file), Some(account()));
        let head = requests.recv().unwrap();
        assert!(head.starts_with("GET /keys/current "), "{head}");
        assert!(head.to_ascii_lowercase().contains("zotero-api-key: abc123"), "{head}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        disconnect(&file).unwrap();
        assert_eq!(load(&file), None);
        disconnect(&file).unwrap();
    }

    #[test]
    fn refuses_bad_keys() {
        let file = temp_file("refuse");
        assert_eq!(connect_at("http://127.0.0.1:9", &file, "not a key!").unwrap_err().title, "That isn't a Zotero API key");
        let (url, _r) = serve(vec![(403, "Forbidden".into())]);
        assert_eq!(connect_at(&url, &file, "abc").unwrap_err().title, "zotero.org didn't accept the API key");
        let (url, _r) = serve(vec![(200, r#"{"userID":42,"access":{"user":{"library":false}}}"#.into())]);
        assert_eq!(connect_at(&url, &file, "abc").unwrap_err().title, "This key can't read your library");
        assert_eq!(load(&file), None);
    }

    const ITEMS: &str = r#"[
      {"key":"AAAA1111","meta":{"parsedDate":"1984-01-01"},"data":{"key":"AAAA1111","itemType":"book","title":"The TeXbook","creators":[{"creatorType":"author","firstName":"Donald","lastName":"Knuth"}],"date":"1984","extra":""}},
      {"key":"BBBB2222","data":{"key":"BBBB2222","itemType":"journalArticle","title":"Über Größen","creators":[{"creatorType":"author","lastName":"Müller"},{"creatorType":"translator","lastName":"X"}],"date":"May 2020","extra":"Citation Key: mueller2020\nother: x"}},
      {"key":"CCCC3333","data":{"key":"CCCC3333","itemType":"report","title":"Paper sizes","creators":[{"creatorType":"author","name":"ISO"}],"citationKey":"iso216"}},
      {"key":"DDDD4444","data":{"key":"DDDD4444","itemType":"note","note":"x"}}
    ]"#;

    #[test]
    fn searches_the_online_library() {
        let (url, requests) = serve(vec![(200, ITEMS.into())]);
        let found = search_at(&url, &account(), "tex").unwrap();
        let head = requests.recv().unwrap();
        assert!(head.starts_with("GET /users/42/items/top?q=tex&qmode=titleCreatorYear&limit=30&format=json "), "{head}");
        let keys: Vec<_> = found.iter().map(|f| (f.key.as_str(), f.item.as_deref().unwrap())).collect();
        assert_eq!(keys, [("knuth1984texbook", "AAAA1111"), ("mueller2020", "BBBB2222"), ("iso216", "CCCC3333")]);
        assert_eq!(found[0].year.as_deref(), Some("1984"));
        assert_eq!(found[1].authors, ["Müller"]);
        assert_eq!(found[1].year.as_deref(), Some("2020"));
        assert_eq!(found[2].authors, ["ISO"]);
        assert!(found.iter().all(|f| f.library == LIBRARY));
    }

    #[test]
    fn falls_back_only_when_zotero_is_away() {
        let away = || Err::<u8, _>(AppError::new(ErrorSource::Zotero, "Zotero isn't running").code(super::super::zotero::UNAVAILABLE));
        let a = account();
        assert_eq!(fall_back(away(), Some(&a), |_| Ok(2)).unwrap(), 2);
        assert!(fall_back(away(), None, |_| Ok(2)).is_err());
        assert_eq!(fall_back(Ok(1), Some(&a), |_| Ok(2)).unwrap(), 1);
        // Other failures of the local Zotero are reported, not hidden.
        let refused = Err::<u8, _>(AppError::new(ErrorSource::Zotero, "Zotero couldn't do it"));
        assert!(fall_back(refused, Some(&a), |_| Ok(2)).is_err());
    }

    #[test]
    fn makes_up_plain_keys() {
        assert_eq!(made_up_key(Some("Müller-Lüdenscheidt"), Some("2020"), Some("Über die Größe")), "mullerludenscheidt2020uber");
        assert_eq!(made_up_key(Some("Knuth"), Some("1984"), Some("The TeXbook")), "knuth1984texbook");
        assert_eq!(made_up_key(None, None, None), "anon");
    }

    #[test]
    fn resolves_stored_keys() {
        let (url, requests) = serve(vec![(200, ITEMS.into()), (200, "[]".into())]);
        let found = resolve_at(&url, &account(), &["iso216".into(), "nobody".into()]).unwrap();
        assert_eq!(found.iter().map(|f| f.key.as_str()).collect::<Vec<_>>(), ["iso216"]);
        assert!(requests.recv().unwrap().contains("q=iso216&qmode=everything"));
    }

    #[test]
    fn exports_under_the_shown_key() {
        let (url, requests) = serve(vec![
            (200, "\n@book{knuth_texbook_1984,\n  title = {The {TeXbook}},\n}\n".into()),
            (200, "@article{muller_uber_2020,\n  title = {Über},\n}".into()),
        ]);
        let wanted = [
            Wanted { key: "knuth1984texbook".into(), library: LIBRARY.into(), item: Some("AAAA1111".into()) },
            Wanted { key: "mueller2020".into(), library: LIBRARY.into(), item: Some("BBBB2222".into()) },
            Wanted { key: "knuth1984texbook".into(), library: LIBRARY.into(), item: Some("AAAA1111".into()) },
        ];
        let bib = export_at(&url, &account(), &wanted, true).unwrap();
        assert_eq!(bib, "@book{knuth1984texbook,\n  title = {The {TeXbook}},\n}\n\n@article{mueller2020,\n  title = {Über},\n}");
        assert!(requests.recv().unwrap().starts_with("GET /users/42/items/AAAA1111?format=biblatex "));
    }
}
