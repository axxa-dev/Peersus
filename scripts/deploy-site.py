#!/usr/bin/env python3
"""Deploy one staged website to both hosts, the project server (relay) and Cloudflare, and check that both serve it."""
import argparse
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import re
import shlex
import subprocess
import sys
import urllib.error
import urllib.request

ROOT = Path(__file__).resolve().parent.parent
WRANGLER = ROOT / "packaging/cloudflare/wrangler.jsonc"
REQUIRED = ("index.html", "install.sh", "app/SHA256SUMS", "store/index.json", "privacy.html")
# The relay's own limits (packaging/relay/README.md); a stage over them is not served whole.
MAX_FILES, MAX_BYTES = 512, 32 << 20
# What the Worker answers for an address that is not there: from its own copy, and with that status.
NOT_FOUND = "404.html"
# Zone routes send these prefixes to the server without the Worker (packaging/cloudflare/README.md): no source header there.
RELAY_PREFIXES = ("relay", "ping", "generate_204", "healthz")

# Runs on the server: fetches each staged path from the relay itself and prints its status and digest.
REMOTE_CHECK = r"""
import hashlib, json, subprocess, sys
name, paths = json.load(sys.stdin)
out = {}
for path in paths:
    r = subprocess.run(["curl", "-sk", "--max-time", "10", "--resolve", name + ":443:127.0.0.1", "-o", "-",
                        "-w", "\n%{http_code}", "https://" + name + "/" + path], capture_output=True)
    body, _, code = r.stdout.rpartition(b"\n")
    out[path] = [code.decode(), hashlib.sha256(body).hexdigest()]
r = subprocess.run(["curl", "-skI", "--max-time", "10", "--resolve", name + ":443:127.0.0.1", "https://" + name + "/"],
                   capture_output=True, text=True)
csp = [l.split(":", 1)[1].strip() for l in r.stdout.splitlines() if l.lower().startswith("content-security-policy:")]
json.dump({"files": out, "csp": csp[0] if csp else None}, sys.stdout)
"""


class Failure(Exception):
    pass


def run(*args, stdin=None, check=True):
    r = subprocess.run(args, input=stdin, capture_output=True, text=True)
    if check and r.returncode:
        raise Failure(f"{args[0]} failed ({r.returncode}): {(r.stderr or r.stdout).strip()[-400:]}")
    return r


def ssh(server, command, stdin=None, check=True):
    return run("ssh", "-o", "BatchMode=yes", server, command, stdin=stdin, check=check)


def locked_relay_version():
    return re.search(r'^name = "iroh-relay"\nversion = "([^"]+)"', (ROOT / "Cargo.lock").read_text(), re.M)[1]


def relay_policy(version):
    patch = ROOT / f"packaging/relay/iroh-relay-{version}-peersus-site.patch"
    if not patch.is_file():
        raise Failure(f"No relay patch for iroh-relay {version}")
    return re.search(r'^\+\s*"(default-src[^"]*)"', patch.read_text(), re.M)[1]


def site_name():
    return re.search(r'"pattern":\s*"([^/"]+)/\*"', WRANGLER.read_text())[1]


def manifest(stage):
    """Every staged file and its digest; refuses a preview, a symlink, a missing release path or a stage over the relay's limits."""
    if not stage.is_dir():
        raise Failure(f"Not a stage directory: {stage}")
    files, total = {}, 0
    for path in sorted(stage.rglob("*")):
        rel = path.relative_to(stage).as_posix()
        if path.is_symlink():
            raise Failure(f"Symbolic link in stage: {rel}")
        if rel.startswith("store-test") or (path.suffix == ".html" and b"data-test-catalog" in path.read_bytes()):
            raise Failure(f"Preview stage (test catalog): {rel}")
        if path.is_file():
            data = path.read_bytes()
            total += len(data)
            files[rel] = hashlib.sha256(data).hexdigest()
    missing = [p for p in REQUIRED if p not in files]
    if missing:
        raise Failure(f"Stage lacks {', '.join(missing)}")
    if len(files) > MAX_FILES or total > MAX_BYTES:
        raise Failure(f"Stage over the relay's limits: {len(files)} files, {total} bytes")
    files[""] = files["index.html"]
    return files


def remote_state(server):
    version = ssh(server, "/usr/local/bin/iroh-relay --version").stdout.split()[-1]
    env = ssh(server, "systemctl show -p Environment --value iroh-relay").stdout
    site = re.search(r"PEERSUS_SITE_DIR=(\S+)", env)
    if not site:
        raise Failure("The relay unit names no PEERSUS_SITE_DIR")
    return version, site[1]


def check_origin(server, name, files, policy):
    report = json.loads(ssh(server, "python3 -c " + shlex.quote(REMOTE_CHECK), stdin=json.dumps([name, list(files)])).stdout)
    bad = [f"/{p} {code}" for p, (code, digest) in report["files"].items() if code != "200" or digest != files[p]]
    if report["csp"] != policy:
        bad.append("Content-Security-Policy differs from the relay patch")
    return bad


def public_digest(stage, path):
    """What the public name serves for a staged file: Cloudflare removes the markers that keep an address out of its email
    obfuscation (site/privacy.html), and changes nothing else."""
    data = (stage / (path or "index.html")).read_bytes()
    return hashlib.sha256(data.replace(b"<!--email_off-->", b"").replace(b"<!--/email_off-->", b"")).hexdigest()


def answer_of(request, status):
    """The answer when it has the `status` it should have: the page for an address that is not there is itself answered so."""
    try:
        answer = urllib.request.urlopen(request, timeout=20)
    except urllib.error.HTTPError as error:
        answer = error
    if answer.status != status:
        answer.close()
        raise OSError(f"HTTP {answer.status}")
    return answer


def check_public(name, stage, files):
    bad = []
    for path in files:
        request = urllib.request.Request(f"https://{name}/{path}", headers={"User-Agent": "peersus-deploy-site"})
        try:
            with answer_of(request, 404 if path == NOT_FOUND else 200) as r:
                source = r.headers.get("X-Peersus-Source")
                expected = None if path.startswith(RELAY_PREFIXES) else "server"
                if path in ("llms.txt", NOT_FOUND):
                    expected = "cloudflare"
                if hashlib.sha256(r.read()).hexdigest() != public_digest(stage, path) or source != expected:
                    bad.append(f"/{path} source={source}")
        except OSError as error:
            bad.append(f"/{path} {error}")
    return bad


def deploy(stage, server, relay, dry_run):
    files = manifest(stage)
    name, version = site_name(), locked_relay_version()
    policy = relay_policy(version)
    if relay:
        built = run(str(relay), "--version").stdout.split()[-1]
        if built != version:
            raise Failure(f"--relay is iroh-relay {built}, Cargo.lock uses {version}")
    installed, site = remote_state(server)
    print(f"Stage: {len(files) - 1} files. Server relay {installed}, site {site}. Locked relay {version}.")
    if installed != version and not relay:
        raise Failure(f"Server relay is {installed}, not {version}: build it (packaging/relay/build.sh) and pass --relay")
    wrangler = ["wrangler", "deploy", "--config", str(WRANGLER), "--assets", str(stage)]
    if dry_run:
        run(*wrangler, "--dry-run")
        print("Dry run: stage valid, wrangler dry run passed; nothing changed.")
        return
    stamp = datetime.now(timezone.utc).strftime("%Y%m%d-%H%M%S")
    incoming = ssh(server, "mktemp -d").stdout.strip()
    try:
        run("rsync", "-a", "--delete", f"{stage}/", f"{server}:{incoming}/site/")
        if relay:
            run("scp", "-q", "-o", "BatchMode=yes", str(relay), f"{server}:{incoming}/iroh-relay")
        q = shlex.quote
        # The relay runs as its own user: the copy is root's and readable by all, whatever modes the stage was made with.
        steps = [f"sudo cp -a {q(site)} {q(site + '.backup.' + stamp)}",
                 f"sudo rsync -a --delete --chown=root:root --chmod=D755,F644 {q(incoming + '/site/')} {q(site + '/')}"]
        if relay:
            steps += [f"sudo cp -a /usr/local/bin/iroh-relay /usr/local/bin/iroh-relay.backup.{stamp}",
                      f"sudo install -m 0755 {q(incoming + '/iroh-relay')} /usr/local/bin/iroh-relay"]
        # The relay reads the site once, at start.
        steps += ["sudo systemctl restart iroh-relay", "sleep 3", "systemctl is-active --quiet iroh-relay"]
        ssh(server, " && ".join(steps))
    finally:
        ssh(server, f"rm -rf {shlex.quote(incoming)}", check=False)
    print(f"Server updated; backups end in .backup.{stamp}.")
    bad = check_origin(server, name, files, policy)
    if bad:
        undo = [f"sudo rsync -a --delete {q(site + '.backup.' + stamp + '/')} {q(site + '/')}"]
        if relay:
            undo.append(f"sudo install -m 0755 /usr/local/bin/iroh-relay.backup.{stamp} /usr/local/bin/iroh-relay")
        ssh(server, " && ".join(undo + ["sudo systemctl restart iroh-relay"]), check=False)
        raise Failure("The server does not serve the stage, restored the backup: " + "; ".join(bad[:10]))
    print("Server serves every staged file byte for byte, with the patch's policy.")
    run(*wrangler)
    print("Cloudflare copy deployed.")
    bad = check_public(name, stage, files)
    if bad:
        raise Failure("Public address differs: " + "; ".join(bad[:10]))
    print(f"https://{name}/ serves every staged file from the server.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage", type=Path, help="Directory made by ./website.sh --stage-live")
    parser.add_argument("--server", required=True, help="SSH destination of the project server")
    parser.add_argument("--relay", type=Path, help="Relay built by packaging/relay/build.sh, installed with the site")
    parser.add_argument("--dry-run", action="store_true", help="Check the stage, the server and wrangler; change nothing")
    args = parser.parse_args()
    try:
        deploy(args.stage.resolve(), args.server, args.relay, args.dry_run)
    except Failure as error:
        sys.exit(f"deploy-site: {error}")


if __name__ == "__main__":
    main()
