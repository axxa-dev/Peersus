#!/usr/bin/env python3
"""Skia and everything its build reads, pinned to exact commits, for a build with no network.

The Skia bindings normally download Skia (tag `skia` of `vendor/freya-skia-bindings/Cargo.toml` [package.metadata]) and let
Skia's `tools/git-sync-deps` clone its `DEPS` and `bin/fetch-gn` download a prebuilt `gn`. A distribution that builds with
the network off (F-Droid, Flatpak) instead gets the same sources here, every one at the commit `packaging/skia-sources.json`
names, and points the bindings at them (`SKIA_SOURCE_DIR`, `SKIA_GN_COMMAND`): they then run neither step. `gn` is built from
source, not downloaded.

  pin              write packaging/skia-sources.json from the tag the bindings name (needs the network; run on a Skia move)
  check            verify the pin still matches the bindings' tag and DEPS (needs the network)
  fetch DIR        clone every source at its commit into DIR, build gn, print the environment for the build
  flatpak          print the sources as Flatpak manifest entries (JSON list)
"""
import json
import os
import re
import subprocess
import sys
import tempfile
import tomllib
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PIN = ROOT / "packaging/skia-sources.json"
BINDINGS = ROOT / "vendor/freya-skia-bindings/Cargo.toml"
SKIA_REPO = "https://github.com/marc2332/skia.git"
GN_REPO = "https://gn.googlesource.com/gn"
SHA1 = re.compile(r"^[0-9a-f]{40}$")


def run(*args, cwd=None, capture=False):
    # What a step prints goes to stderr: stdout carries only what `fetch` exports, so it can be sourced.
    result = subprocess.run(args, cwd=cwd, check=True, text=True, stdout=subprocess.PIPE if capture else sys.stderr)
    return result.stdout if capture else None


def bindings_tag():
    return tomllib.loads(BINDINGS.read_text())["package"]["metadata"]["skia"]


def resolve_tag(tag):
    out = run("git", "ls-remote", SKIA_REPO, f"refs/tags/{tag}", f"refs/tags/{tag}^{{}}", capture=True).split()
    # A peeled annotated tag (`^{}`) names the commit; a lightweight tag is the commit itself.
    pairs = dict(zip(out[1::2], out[0::2]))
    commit = pairs.get(f"refs/tags/{tag}^{{}}") or pairs.get(f"refs/tags/{tag}")
    if not commit:
        raise SystemExit(f"Skia tag {tag} not found in {SKIA_REPO}")
    return commit


def raw(commit, path):
    url = f"https://raw.githubusercontent.com/marc2332/skia/{commit}/{path}"
    with urllib.request.urlopen(url, timeout=60) as response:
        return response.read().decode()


def deps_at(commit):
    """The DEPS entries `git-sync-deps` clones: plain `url@commit` strings (dictionary entries are CIPD packages or
    conditional, and it skips them)."""
    scope = {}
    exec("def Var(x): return vars[x]\n" + raw(commit, "DEPS"), scope)
    entries = []
    for path, value in sorted(scope["deps"].items()):
        if not isinstance(value, str):
            continue
        url, _, pinned = value.partition("@")
        if not SHA1.match(pinned):
            raise SystemExit(f"DEPS entry {path} is not pinned to a full commit: {value}")
        entries.append({"path": path, "url": url, "commit": pinned})
    return entries


def gn_at(commit):
    match = re.search(r"rev\s*=\s*'([0-9a-f]{40})'", raw(commit, "bin/fetch-gn"))
    if not match:
        raise SystemExit("bin/fetch-gn names no gn revision")
    return match.group(1)


def computed():
    tag = bindings_tag()
    commit = resolve_tag(tag)
    return {
        "tag": tag,
        "skia": {"url": SKIA_REPO, "commit": commit},
        "gn": {"url": GN_REPO, "commit": gn_at(commit)},
        "deps": deps_at(commit),
    }


def load():
    pin = json.loads(PIN.read_text())
    for entry in [pin["skia"], pin["gn"], *pin["deps"]]:
        if not SHA1.match(entry["commit"]):
            raise SystemExit(f"{entry['url']} is not pinned to a full commit")
    if pin["tag"] != bindings_tag():
        raise SystemExit(f"{PIN.name} pins Skia {pin['tag']}, the bindings name {bindings_tag()}: run `pin`")
    return pin


def clone(url, commit, dest):
    """Exactly `commit`, nothing else: a fetch of that one object, then a check that it is what was asked for."""
    dest.mkdir(parents=True, exist_ok=True)
    run("git", "init", "-q", cwd=dest)
    run("git", "fetch", "-q", "--depth=1", url, commit, cwd=dest)
    run("git", "checkout", "-q", "--detach", "FETCH_HEAD", cwd=dest)
    head = run("git", "rev-parse", "HEAD", cwd=dest, capture=True).strip()
    if head != commit:
        raise SystemExit(f"{url}: got {head}, pinned {commit}")


def fetch(directory):
    pin = load()
    directory = Path(directory).resolve()
    skia = directory / "skia"
    clone(pin["skia"]["url"], pin["skia"]["commit"], skia)
    for dep in pin["deps"]:
        clone(dep["url"], dep["commit"], skia / dep["path"])
    gn = directory / "gn"
    clone(pin["gn"]["url"], pin["gn"]["commit"], gn)
    build_gn(gn)
    print(f"export SKIA_SOURCE_DIR={skia}")
    print(f"export SKIA_GN_COMMAND={gn / 'out/gn'}")


def build_gn(gn):
    """gn from its own source: its generator writes a ninja file, ninja builds the one binary."""
    run(sys.executable, "build/gen.py", "--no-last-commit-position", cwd=gn)
    # gen.py without the commit position needs this header, which the last-commit step would have written.
    header = gn / "out/last_commit_position.h"
    if not header.exists():
        header.write_text('#ifndef OUT_LAST_COMMIT_POSITION_H_\n#define OUT_LAST_COMMIT_POSITION_H_\n'
                          '#define LAST_COMMIT_POSITION_NUM 0\n#define LAST_COMMIT_POSITION "pinned"\n#endif\n')
    run("ninja", "-C", "out", "gn", cwd=gn)


def flatpak():
    pin = load()
    sources = [{"type": "git", "url": pin["skia"]["url"], "commit": pin["skia"]["commit"], "dest": "skia"}]
    sources += [{"type": "git", "url": d["url"], "commit": d["commit"], "dest": f"skia/{d['path']}"} for d in pin["deps"]]
    sources.append({"type": "git", "url": pin["gn"]["url"], "commit": pin["gn"]["commit"], "dest": "gn"})
    print(json.dumps(sources, indent=2))


def main(argv):
    if len(argv) < 2 or argv[1] not in ("pin", "check", "fetch", "flatpak"):
        print(__doc__)
        return 2
    task = argv[1]
    if task == "pin":
        PIN.write_text(json.dumps(computed(), indent=2) + "\n")
        print(f"wrote {PIN.relative_to(ROOT)}")
    elif task == "check":
        if load() != computed():
            raise SystemExit(f"{PIN.name} no longer matches the bindings' Skia tag and its DEPS: run `pin`")
        print("pinned Skia sources match the bindings")
    elif task == "fetch":
        if len(argv) != 3:
            raise SystemExit("fetch DIR")
        fetch(argv[2])
    else:
        flatpak()
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
