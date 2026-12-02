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
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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

/// How many polls in a row may fail to reach GitHub before giving up. The
/// phone is often offline for a moment when switching back from the browser.
const MAX_NETWORK_FAILURES: u32 = 5;

pub fn available() -> bool {
    !CLIENT_ID.is_empty()
}

/// What the user needs to confirm the sign-in in the browser.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UserCode {
    /// Shown to the user, e.g. `WDJB-MJHT`.
    pub user_code: String,
    /// Where to enter it: `https://github.com/login/device`.
    pub verification_uri: String,
}

#[derive(Deserialize)]
struct DeviceCode {
    device_code: String,
    user_code: String,
    verification_uri: String,
    /// Seconds to wait between polls.
    #[serde(default)]
    interval: u64,
}

/// A finished sign-in. The token goes to the credential store only.
pub struct Granted {
    pub username: String,
    pub token: String,
}

struct Pending {
    device_code: String,
    interval: Duration,
}

/// The sign-in in progress, if any. `cancel` (or a new `start`) ends a
/// running `wait`.
#[derive(Default)]
pub struct SignIn {
    pending: Mutex<Option<Pending>>,
}

impl SignIn {
    /// Asks GitHub for a code. The previous attempt, if any, is dropped.
    pub fn start(&self) -> Result<UserCode> {
        if !available() {
            return Err(AppError::new(ErrorSource::Git, "Sign in with GitHub isn't set up in this build")
                .hint("Add the sign-in with your user name and an access token instead."));
        }
        self.cancel();
        let json = post(DEVICE_CODE_URL, &[("client_id", CLIENT_ID), ("scope", SCOPE)])?;
        let code: DeviceCode = serde_json::from_value(json.clone()).map_err(|_| refused(&json))?;
        *self.pending.lock().unwrap() =
            Some(Pending { device_code: code.device_code, interval: Duration::from_secs(code.interval.max(1)) });
        Ok(UserCode { user_code: code.user_code, verification_uri: code.verification_uri })
    }

    /// Stops waiting; a running `wait` returns with an error soon after.
    pub fn cancel(&self) {
        *self.pending.lock().unwrap() = None;
    }

    fn is_current(&self, device_code: &str) -> bool {
        self.pending.lock().unwrap().as_ref().is_some_and(|p| p.device_code == device_code)
    }

    /// Polls GitHub until the user confirmed (or declined) the code from
    /// `start`, the code expired, or the sign-in was canceled.
    pub fn wait(&self) -> Result<Granted> {
        let (device_code, mut interval) = match self.pending.lock().unwrap().as_ref() {
            Some(p) => (p.device_code.clone(), p.interval),
            None => return Err(canceled()),
        };
        let mut failures = 0;
        let token = loop {
            let until = Instant::now() + interval;
            while Instant::now() < until {
                std::thread::sleep(Duration::from_millis(200));
                if !self.is_current(&device_code) {
                    return Err(canceled());
                }
            }
            let form =
                [("client_id", CLIENT_ID), ("device_code", &device_code), ("grant_type", "urn:ietf:params:oauth:grant-type:device_code")];
            let outcome = match post(TOKEN_URL, &form) {
                Ok(json) => {
                    failures = 0;
                    poll_outcome(&json)
                }
                Err(e) => {
                    failures += 1;
                    if failures < MAX_NETWORK_FAILURES {
                        continue;
                    }
                    Poll::Failed(e)
                }
            };
            match outcome {
                Poll::Pending => {}
                Poll::SlowDown(secs) => interval = Duration::from_secs(secs.unwrap_or(interval.as_secs() + 5)),
                Poll::Granted(token) => break token,
                Poll::Failed(e) => {
                    if self.is_current(&device_code) {
                        self.cancel();
                    }
                    return Err(e);
                }
            }
        };
        if !self.is_current(&device_code) {
            return Err(canceled());
        }
        self.cancel();
        // Git on GitHub accepts any user name with a token; the real one is
        // only nicer to read in the list of sign-ins.
        let username = username(&token).unwrap_or_else(|_| "x-access-token".into());
        Ok(Granted { username, token })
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
        "expired_token" => Poll::Failed(
            AppError::new(ErrorSource::Git, "The code has expired")
                .hint("Codes are valid for 15 minutes. Start the sign-in again to get a new one."),
        ),
        "access_denied" => Poll::Failed(
            AppError::new(ErrorSource::Git, "The sign-in was canceled on GitHub")
                .hint("Nothing was changed. Start again if that wasn't intended."),
        ),
        _ => Poll::Failed(refused(json)),
    }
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
    AppError::new(ErrorSource::Git, "Couldn't reach GitHub").detail(detail).hint("Check your internet connection and try again.")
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

    #[test]
    fn waiting_without_a_code_is_a_cancel() {
        let s = SignIn::default();
        assert_eq!(s.wait().err().map(|e| e.title).as_deref(), Some("Sign-in canceled"));
    }
}
