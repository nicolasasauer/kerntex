//! “Sign in with GitHub” without creating an access token by hand: GitHub's
//! OAuth device flow. KernTeX asks GitHub for a short code, the user confirms
//! it on github.com in their browser, and KernTeX fetches the token GitHub
//! then hands out. No client secret, no server and no redirect back into the
//! app are involved.
//!
//! Used where KernTeX keeps the Git sign-ins itself (Android, see
//! `git::credentials_file`); the token ends up in the same store as a token
//! typed in by hand.

use super::error::{AppError, ErrorSource, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Client ID of KernTeX's OAuth app on GitHub (Settings → Developer settings
/// → OAuth Apps, with “Enable Device Flow” ticked). It is public by design:
/// it only names the app on GitHub's confirmation page. Empty = the feature
/// is switched off.
pub const CLIENT_ID: &str = "Ov23liHdDXsnS55aOBiK";

/// Read and write access to the user's repositories, private ones included:
/// the smallest OAuth scope that allows pushing.
const SCOPE: &str = "repo";

pub const HOST: &str = "github.com";
const DEVICE_CODE_URL: &str = "https://github.com/login/device/code";
const TOKEN_URL: &str = "https://github.com/login/oauth/access_token";
const USER_URL: &str = "https://api.github.com/user";

/// `AppError::code` of a request that didn't get through to GitHub.
const OFFLINE: &str = "offline";

pub fn available() -> bool {
    !CLIENT_ID.is_empty()
}

/// What the user needs to confirm the sign-in in the browser.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UserCode {
    /// Shown to the user, e.g. `WDJB-MJHT`.
    pub user_code: String,
    /// The page to open: `https://github.com/login/device`, with the code
    /// attached so that GitHub can fill it in.
    pub verification_uri: String,
}

#[derive(Deserialize)]
struct DeviceCode {
    device_code: String,
    user_code: String,
    verification_uri: String,
    #[serde(default)]
    verification_uri_complete: Option<String>,
    /// Seconds to wait between polls.
    #[serde(default)]
    interval: u64,
    /// Seconds until the code stops working.
    #[serde(default)]
    expires_in: u64,
}

/// A finished sign-in. The token goes to the credential store only.
pub struct Granted {
    pub username: String,
    pub token: String,
}

/// One look at whether the user has confirmed the code.
pub enum Progress {
    /// Not yet. `offline`: GitHub couldn't be reached this time.
    Waiting {
        offline: bool,
    },
    Granted(Granted),
}

/// A code GitHub handed out that isn't confirmed yet. Kept in a file next to
/// the sign-ins: the user leaves the app for the browser, and Android may end
/// the app meanwhile.
#[derive(Clone, Serialize, Deserialize)]
struct Pending {
    device_code: String,
    user_code: String,
    verification_uri: String,
    /// Seconds between polls.
    interval: u64,
    /// Unix seconds.
    expires_at: u64,
}

impl Pending {
    fn expired(&self) -> bool {
        now() >= self.expires_at
    }

    fn user_code(&self) -> UserCode {
        UserCode { user_code: self.user_code.clone(), verification_uri: self.verification_uri.clone() }
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

#[derive(Default)]
struct State {
    /// The file was read (once per app start).
    loaded: bool,
    pending: Option<Pending>,
    /// GitHub wants a pause between polls.
    not_before: Option<Instant>,
}

/// The sign-in in progress, if any. Every method takes the file that keeps
/// it across app restarts.
#[derive(Default)]
pub struct SignIn {
    state: Mutex<State>,
}

impl SignIn {
    fn lock(&self, file: &Path) -> MutexGuard<'_, State> {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if !s.loaded {
            s.loaded = true;
            s.pending = std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok());
        }
        s
    }

    fn set(s: &mut State, file: &Path, pending: Option<Pending>) {
        // Best effort: without the file the sign-in still works while the app stays open.
        match &pending {
            Some(p) => {
                if let Some(dir) = file.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let _ = std::fs::write(file, serde_json::to_string(p).unwrap_or_default());
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o600));
                }
            }
            None => {
                let _ = std::fs::remove_file(file);
            }
        }
        s.pending = pending;
        s.not_before = None;
    }

    /// Asks GitHub for a code. The previous attempt, if any, is dropped.
    pub fn start(&self, file: &Path) -> Result<UserCode> {
        if !available() {
            return Err(AppError::new(ErrorSource::Git, "Sign in with GitHub isn't set up in this build")
                .hint("Add the sign-in with your user name and an access token instead."));
        }
        let json = post(DEVICE_CODE_URL, &[("client_id", CLIENT_ID), ("scope", SCOPE)])?;
        let code: DeviceCode = serde_json::from_value(json.clone()).map_err(|_| refused(&json))?;
        let verification_uri =
            code.verification_uri_complete.unwrap_or_else(|| format!("{}?user_code={}", code.verification_uri, code.user_code));
        let pending = Pending {
            device_code: code.device_code,
            user_code: code.user_code,
            verification_uri,
            interval: code.interval.max(1),
            expires_at: now() + if code.expires_in > 0 { code.expires_in } else { 900 },
        };
        let user_code = pending.user_code();
        Self::set(&mut self.lock(file), file, Some(pending));
        Ok(user_code)
    }

    /// The code that still waits for the user's confirmation, if any.
    pub fn pending(&self, file: &Path) -> Option<UserCode> {
        let mut s = self.lock(file);
        if s.pending.as_ref().is_some_and(Pending::expired) {
            Self::set(&mut s, file, None);
        }
        s.pending.as_ref().map(Pending::user_code)
    }

    pub fn cancel(&self, file: &Path) {
        Self::set(&mut self.lock(file), file, None);
    }

    /// Forgets `device_code` unless a newer attempt has replaced it; false then.
    fn finish(&self, file: &Path, device_code: &str) -> bool {
        let mut s = self.lock(file);
        let current = s.pending.as_ref().is_some_and(|p| p.device_code == device_code);
        if current {
            Self::set(&mut s, file, None);
        }
        current
    }

    /// Asks GitHub once whether the user has confirmed the code from `start`.
    /// Called every few seconds and when the app comes back to the screen;
    /// calls that come sooner than GitHub allows answer `Waiting` right away.
    /// An error ends the attempt (declined, expired, canceled).
    pub fn poll(&self, file: &Path) -> Result<Progress> {
        let pending = {
            let mut s = self.lock(file);
            let Some(p) = s.pending.clone() else { return Err(canceled()) };
            if p.expired() {
                Self::set(&mut s, file, None);
                return Err(expired());
            }
            if s.not_before.is_some_and(|t| Instant::now() < t) {
                return Ok(Progress::Waiting { offline: false });
            }
            s.not_before = Some(Instant::now() + Duration::from_secs(p.interval));
            p
        };
        let form = [
            ("client_id", CLIENT_ID),
            ("device_code", pending.device_code.as_str()),
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
        ];
        let outcome = match post(TOKEN_URL, &form) {
            Ok(json) => poll_outcome(&json),
            // No network for a moment (often right after switching back from the browser): keep waiting.
            Err(e) if e.code == Some(OFFLINE) => return Ok(Progress::Waiting { offline: true }),
            Err(e) => Poll::Failed(e),
        };
        match outcome {
            Poll::Pending => Ok(Progress::Waiting { offline: false }),
            Poll::SlowDown(secs) => {
                let mut s = self.lock(file);
                if let Some(p) = s.pending.as_mut().filter(|p| p.device_code == pending.device_code) {
                    p.interval = secs.unwrap_or(p.interval + 5);
                    let next = p.clone();
                    Self::set(&mut s, file, Some(next));
                    s.not_before = Some(Instant::now() + Duration::from_secs(pending.interval.max(secs.unwrap_or(0))));
                }
                Ok(Progress::Waiting { offline: false })
            }
            Poll::Granted(token) => {
                if !self.finish(file, &pending.device_code) {
                    return Err(canceled());
                }
                // Git on GitHub accepts any user name with a token; the real
                // one is only nicer to read in the list of sign-ins.
                let username = username(&token).unwrap_or_else(|_| "x-access-token".into());
                Ok(Progress::Granted(Granted { username, token }))
            }
            Poll::Failed(e) => {
                self.finish(file, &pending.device_code);
                Err(e)
            }
        }
    }
}

#[derive(Debug)]
enum Poll {
    /// The user hasn't confirmed yet.
    Pending,
    /// Polling too fast; wait this many seconds between polls from now on.
    SlowDown(Option<u64>),
    Granted(String),
    Failed(AppError),
}

/// Reads an answer of GitHub's token endpoint.
fn poll_outcome(json: &serde_json::Value) -> Poll {
    if let Some(token) = json["access_token"].as_str().filter(|t| !t.is_empty()) {
        return Poll::Granted(token.to_string());
    }
    match json["error"].as_str().unwrap_or("") {
        "authorization_pending" => Poll::Pending,
        "slow_down" => Poll::SlowDown(json["interval"].as_u64()),
        "expired_token" => Poll::Failed(expired()),
        "access_denied" => Poll::Failed(
            AppError::new(ErrorSource::Git, "The sign-in was canceled on GitHub")
                .hint("Nothing was changed. Start again if that wasn't intended."),
        ),
        _ => Poll::Failed(refused(json)),
    }
}

fn expired() -> AppError {
    AppError::new(ErrorSource::Git, "The code has expired")
        .hint("Codes are valid for 15 minutes. Start the sign-in again to get a new one.")
}

fn canceled() -> AppError {
    AppError::new(ErrorSource::Git, "Sign-in canceled")
}

/// GitHub answered, but not with what was asked for.
fn refused(json: &serde_json::Value) -> AppError {
    let detail =
        json["error_description"].as_str().or_else(|| json["error"].as_str()).unwrap_or("Unexpected answer from GitHub").to_string();
    AppError::new(ErrorSource::Git, "GitHub didn't accept the sign-in")
        .detail(detail)
        .hint("Try again in a moment. If it keeps failing, add the sign-in with your user name and an access token instead.")
}

fn unreachable(detail: String) -> AppError {
    AppError::new(ErrorSource::Git, "Couldn't reach GitHub")
        .detail(detail)
        .hint("Check your internet connection and try again.")
        .code(OFFLINE)
}

fn agent() -> Result<ureq::Agent> {
    let tls = native_tls::TlsConnector::new().map_err(|e| unreachable(e.to_string()))?;
    Ok(ureq::AgentBuilder::new().tls_connector(Arc::new(tls)).timeout(Duration::from_secs(20)).user_agent("KernTeX").build())
}

fn json(result: std::result::Result<ureq::Response, ureq::Error>) -> Result<serde_json::Value> {
    match result {
        Ok(r) => r.into_json().map_err(|e| unreachable(e.to_string())),
        // GitHub explains refusals in the body.
        Err(ureq::Error::Status(code, r)) => Err(match r.into_json::<serde_json::Value>() {
            Ok(body) => refused(&body),
            Err(_) => refused(&serde_json::json!({ "error": format!("HTTP {code}") })),
        }),
        Err(e) => Err(unreachable(e.to_string())),
    }
}

fn post(url: &str, form: &[(&str, &str)]) -> Result<serde_json::Value> {
    json(agent()?.post(url).set("Accept", "application/json").send_form(form))
}

/// The account a token belongs to.
fn username(token: &str) -> Result<String> {
    let user =
        json(agent()?.get(USER_URL).set("Accept", "application/vnd.github+json").set("Authorization", &format!("Bearer {token}")).call())?;
    user["login"].as_str().filter(|l| !l.is_empty()).map(str::to_string).ok_or_else(|| refused(&user))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_token_endpoint_answers() {
        assert!(matches!(poll_outcome(&json!({ "error": "authorization_pending" })), Poll::Pending));
        assert!(matches!(poll_outcome(&json!({ "error": "slow_down", "interval": 10 })), Poll::SlowDown(Some(10))));
        assert!(matches!(poll_outcome(&json!({ "error": "slow_down" })), Poll::SlowDown(None)));
        match poll_outcome(&json!({ "access_token": "gho_abc", "token_type": "bearer", "scope": "repo" })) {
            Poll::Granted(t) => assert_eq!(t, "gho_abc"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn explains_failures() {
        let title = |v| match poll_outcome(&v) {
            Poll::Failed(e) => e.title,
            other => panic!("{other:?}"),
        };
        assert_eq!(title(json!({ "error": "expired_token" })), "The code has expired");
        assert_eq!(title(json!({ "error": "access_denied" })), "The sign-in was canceled on GitHub");
        assert_eq!(title(json!({})), "GitHub didn't accept the sign-in");
        match poll_outcome(
            &json!({ "error": "device_flow_disabled", "error_description": "Device Flow must be explicitly enabled for this App" }),
        ) {
            Poll::Failed(e) => assert_eq!(e.detail.as_deref(), Some("Device Flow must be explicitly enabled for this App")),
            other => panic!("{other:?}"),
        }
    }

    fn state_file(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("kerntex-github-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("github-sign-in.json")
    }

    fn pending(expires_at: u64) -> Pending {
        Pending {
            device_code: "dev".into(),
            user_code: "WDJB-MJHT".into(),
            verification_uri: "https://github.com/login/device?user_code=WDJB-MJHT".into(),
            interval: 5,
            expires_at,
        }
    }

    #[test]
    fn polling_without_a_code_is_a_cancel() {
        let file = state_file("none");
        let s = SignIn::default();
        assert_eq!(s.pending(&file), None);
        assert_eq!(s.poll(&file).err().map(|e| e.title).as_deref(), Some("Sign-in canceled"));
    }

    #[test]
    fn a_pending_code_survives_an_app_restart() {
        let file = state_file("restart");
        let first = SignIn::default();
        SignIn::set(&mut first.lock(&file), &file, Some(pending(now() + 600)));
        // A new process: nothing in memory, only the file.
        let second = SignIn::default();
        assert_eq!(second.pending(&file).map(|c| c.user_code).as_deref(), Some("WDJB-MJHT"));
        second.cancel(&file);
        assert!(!file.exists());
        assert_eq!(SignIn::default().pending(&file), None);
    }

    #[test]
    fn an_expired_code_is_dropped() {
        let file = state_file("expired");
        let s = SignIn::default();
        SignIn::set(&mut s.lock(&file), &file, Some(pending(now() - 1)));
        assert_eq!(s.poll(&file).err().map(|e| e.title).as_deref(), Some("The code has expired"));
        assert_eq!(s.pending(&file), None);
        assert!(!file.exists());
    }
}
