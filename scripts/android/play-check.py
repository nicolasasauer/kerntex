"""Checks that the Google Play service account can release KernTeX, without
changing anything: opens an edit, lists the tracks, and deletes the edit.

    PLAY_SERVICE_ACCOUNT_JSON='{...}' python3 scripts/android/play-check.py io.github.nicolasasauer.kerntex

Needs `pip install google-auth requests`.
"""

import json
import os
import sys

import google.auth.transport.requests
import requests
from google.oauth2 import service_account

API = "https://androidpublisher.googleapis.com/androidpublisher/v3/applications"


def fail(msg: str) -> None:
    print(f"::error::{msg}")
    sys.exit(1)


def main() -> None:
    package = sys.argv[1]
    raw = os.environ.get("PLAY_SERVICE_ACCOUNT_JSON", "").strip()
    if not raw:
        fail("PLAY_SERVICE_ACCOUNT_JSON is empty")
    try:
        info = json.loads(raw)
    except json.JSONDecodeError as e:
        fail(f"PLAY_SERVICE_ACCOUNT_JSON isn't valid JSON ({e.msg}); paste the whole key file")
    if info.get("type") != "service_account":
        fail("PLAY_SERVICE_ACCOUNT_JSON isn't a service account key (\"type\" must be \"service_account\")")
    print(f"Service account: {info.get('client_email')} (project {info.get('project_id')})")

    creds = service_account.Credentials.from_service_account_info(
        info, scopes=["https://www.googleapis.com/auth/androidpublisher"]
    )
    try:
        creds.refresh(google.auth.transport.requests.Request())
    except Exception as e:  # noqa: BLE001 - shown to the user
        fail(f"Google didn't accept the key (deleted or disabled?): {e}")
    headers = {"Authorization": f"Bearer {creds.token}"}

    r = requests.post(f"{API}/{package}/edits", headers=headers, timeout=30)
    if r.status_code != 200:
        msg = r.json().get("error", {}).get("message", r.text) if r.headers.get("content-type", "").startswith("application/json") else r.text
        hints = {
            401: "the key isn't valid",
            403: "the service account has no permission for this app: Play Console → Users and permissions → the service account → App permissions → add the app with release permissions (it can take a few minutes to apply). Also check that the Google Play Android Developer API is enabled in the Cloud project.",
            404: "Google Play doesn't know this app yet, or the service account can't see it",
        }
        fail(f"Opening an edit failed ({r.status_code}): {msg} — {hints.get(r.status_code, 'see the message')}")
    edit = r.json()["id"]
    try:
        t = requests.get(f"{API}/{package}/edits/{edit}/tracks", headers=headers, timeout=30)
        t.raise_for_status()
        for track in t.json().get("tracks", []):
            releases = ", ".join(
                f"{rel.get('name', '?')} ({rel.get('status')}, codes {','.join(rel.get('versionCodes', []))})"
                for rel in track.get("releases", [])
            )
            print(f"  track {track['track']}: {releases or 'no releases'}")
    finally:
        requests.delete(f"{API}/{package}/edits/{edit}", headers=headers, timeout=30)
    print(f"OK: the service account can release {package} (nothing was changed).")


if __name__ == "__main__":
    main()
