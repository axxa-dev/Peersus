#!/usr/bin/env python3
"""Upload a signed Play bundle to Google Play testing tracks.

Usage: play-upload.py BUNDLE.aab RELEASE_NAME TRACK [TRACK ...]

Reads the service-account JSON from the PLAY_SERVICE_ACCOUNT_JSON environment
variable (never from disk, never printed). Uses only the standard library and
`openssl` to sign the OAuth assertion. One edit: upload the bundle, assign its
version code to every TRACK as a completed release, commit. Production is
refused: it stays a separate, manual step.
"""

import base64
import json
import os
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request

PACKAGE = "ro.peersus"
API = f"https://androidpublisher.googleapis.com/androidpublisher/v3/applications/{PACKAGE}"
UPLOAD = f"https://androidpublisher.googleapis.com/upload/androidpublisher/v3/applications/{PACKAGE}"
SCOPE = "https://www.googleapis.com/auth/androidpublisher"


def b64url(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode()


def access_token(account: dict) -> str:
    now = int(time.time())
    header = b64url(json.dumps({"alg": "RS256", "typ": "JWT"}).encode())
    claims = b64url(json.dumps({
        "iss": account["client_email"],
        "scope": SCOPE,
        "aud": account["token_uri"],
        "iat": now,
        "exp": now + 3600,
    }).encode())
    unsigned = f"{header}.{claims}".encode()
    with tempfile.NamedTemporaryFile("w", delete=True) as key:
        os.chmod(key.name, 0o600)
        key.write(account["private_key"])
        key.flush()
        signature = subprocess.run(
            ["openssl", "dgst", "-sha256", "-sign", key.name],
            input=unsigned, capture_output=True, check=True,
        ).stdout
    body = urllib.parse.urlencode({
        "grant_type": "urn:ietf:params:oauth:grant-type:jwt-bearer",
        "assertion": f"{unsigned.decode()}.{b64url(signature)}",
    }).encode()
    with urllib.request.urlopen(urllib.request.Request(account["token_uri"], data=body), timeout=60) as r:
        return json.load(r)["access_token"]


def call(token: str, method: str, url: str, body=None, data=None, content_type="application/json", timeout=120):
    headers = {"Authorization": f"Bearer {token}"}
    if body is not None:
        data = json.dumps(body).encode()
    if data is not None:
        headers["Content-Type"] = content_type
        if not isinstance(data, (bytes, bytearray)):
            headers["Content-Length"] = str(os.fstat(data.fileno()).st_size)
    request = urllib.request.Request(url, data=data, method=method, headers=headers)
    try:
        with urllib.request.urlopen(request, timeout=timeout) as r:
            payload = r.read()
    except urllib.error.HTTPError as error:
        detail = error.read().decode(errors="replace")[:2000]
        sys.exit(f"Google Play API {method} {url.split('?')[0]} failed: {error.code} {detail}")
    return json.loads(payload) if payload else {}


def main() -> None:
    if len(sys.argv) < 4:
        sys.exit(__doc__)
    bundle, name, tracks = sys.argv[1], sys.argv[2], sys.argv[3:]
    if "production" in tracks:
        sys.exit("production is not uploaded automatically")
    raw = os.environ.get("PLAY_SERVICE_ACCOUNT_JSON", "")
    if not raw:
        sys.exit("PLAY_SERVICE_ACCOUNT_JSON is not set")
    token = access_token(json.loads(raw))

    edit = call(token, "POST", f"{API}/edits", body={})["id"]
    with open(bundle, "rb") as file:
        uploaded = call(token, "POST", f"{UPLOAD}/edits/{edit}/bundles?uploadType=media",
                        data=file, content_type="application/octet-stream", timeout=1800)
    code = str(uploaded["versionCode"])
    print(f"Bundle uploaded: version code {code}, sha256 {uploaded.get('sha256', '?')}")
    for track in tracks:
        call(token, "PUT", f"{API}/edits/{edit}/tracks/{track}", body={
            "track": track,
            "releases": [{"name": name, "versionCodes": [code], "status": "completed"}],
        })
        print(f"Assigned to {track}")
    call(token, "POST", f"{API}/edits/{edit}:commit")
    check = call(token, "POST", f"{API}/edits", body={})["id"]
    for track in tracks:
        state = call(token, "GET", f"{API}/edits/{check}/tracks/{track}")
        codes = [c for release in state.get("releases", []) for c in release.get("versionCodes", [])]
        if code not in codes:
            sys.exit(f"{track} does not list version code {code} after commit: {codes}")
        print(f"Verified on Google Play: {track} -> {codes}")
    call(token, "DELETE", f"{API}/edits/{check}")


if __name__ == "__main__":
    main()
