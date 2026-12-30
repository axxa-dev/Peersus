#!/usr/bin/env bash
set -euo pipefail

usage() {
    printf 'Usage: ./website.sh [--empty-store]\n       ./website.sh --stage-live NEW_DIRECTORY\n\nThe first form serves a fresh loopback-only preview. Fixtures go under store-test/, never the public store/.\nThe second fetches the real release inputs anonymously and stages one publishable copy for Wrangler and the relay. It never deploys. The destination must not exist.\n'
}
if [[ $# -eq 2 && $1 == --stage-live && -n $2 ]]; then
    root="$(CDPATH= cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
    exec python3 -B - "$root" "$2" <<'PY'
import os
from pathlib import Path
import subprocess
import sys
import tempfile

root = Path(sys.argv[1])
requested = Path(sys.argv[2])
if requested.exists() or requested.is_symlink():
    sys.exit("Choose a nonexistent website stage directory.")
destination = requested.resolve()
with tempfile.TemporaryDirectory(prefix="peersus-release-inputs-") as scratch:
    approvals = str(Path(scratch) / "approvals")
    # GITHUB_TOKEN lifts GitHub's 60 anonymous requests an hour (see fetch-store-approvals.py); it is only read there.
    keys = ("PATH", "LANG", "LC_ALL", "SSL_CERT_FILE", "SSL_CERT_DIR", "GITHUB_TOKEN")
    env = {key: os.environ[key] for key in keys if key in os.environ}
    subprocess.run([sys.executable, "-B", "scripts/fetch-store-approvals.py", "--out", approvals],
                   cwd=root, env=env, check=True)
    subprocess.run([sys.executable, "-B", "site/build.py", "--output", destination,
                    "--approvals", approvals], cwd=root, check=True)
PY
fi
if [[ $# -gt 1 ]]; then usage >&2; exit 2; fi
catalog=(--test-catalog)
case "${1:-}" in
    -h|--help) usage; exit 0 ;;
    --empty-store) catalog=() ;;
    '') if [[ $# -ne 0 ]]; then usage >&2; exit 2; fi ;;
    *) usage >&2; exit 2 ;;
esac
root="$(CDPATH= cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
cd -- "$root"
mkdir -p -- target/site-preview
session="$(mktemp -d "$root/target/site-preview/session-XXXXXXXX")"
python3 site/build.py --output "$session/site" "${catalog[@]}"
printf 'Offline development preview only. Use the local address printed by the server.\n'
# A page is asked for without its ending, as on the website (packaging/cloudflare/worker.js).
exec python3 -u - "$session/site" <<'PY'
import functools
import http.server
import os
import sys


class Pages(http.server.SimpleHTTPRequestHandler):
    def translate_path(self, path):
        file = super().translate_path(path)
        return file + ".html" if os.path.isfile(file + ".html") else file


http.server.test(functools.partial(Pages, directory=sys.argv[1]), port=0, bind="127.0.0.1")
PY
