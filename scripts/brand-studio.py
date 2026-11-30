#!/usr/bin/env python3
"""Package the Peersus V5 editor without the browser wrapper in the saved source."""
import argparse
import base64
import hashlib
import json
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]
STUDIO = ROOT / 'assets/concept/peersus-brand-studio-v5.html'
SCHEMA = ROOT / 'assets/concept/peersus-brand-schema-v5.json'
FONT = ROOT / 'crates/peersus-ui/assets/fonts/Quicksand[wght].ttf'
MARKS = {
    'peersus': 'cu-fundal-dark', 'peersus-light': 'cu-fundal-light',
    'peersus-mark': 'transparent-dark', 'peersus-mark-light': 'transparent-light',
}


def studio_html():
    original = STUDIO.read_text(encoding='utf-8')
    styles = re.search(r'(<style id="art-css">.*?</style>)\s*(<style>.*?</style>)', original, re.S)
    project = re.search(r'<script id="project-data" type="application/json">(.+?)</script>', original, re.S)
    if not styles or not project or json.loads(project[1]).get('custom') != {}:
        raise ValueError('Expected the saved editor with no imported private artwork')
    schema = json.loads(SCHEMA.read_text(encoding='utf-8'))
    if schema.get('version') != 3 or schema.get('custom') != {}:
        raise ValueError('Expected the original V5 schema with no imported private artwork')
    header = original.index('<header class="topbar">', styles.end())
    opening = original.index('<script>', project.end()) + len('<script>')
    closing = original.index('</script>', opening)
    ui = (original[header:project.start(1)]
          + json.dumps(schema, ensure_ascii=False).replace('<', '\\u003c')
          + original[project.end(1):opening - len('<script>')])
    app = original[opening:closing]
    if not all(marker in app for marker in ('function exportHTML()', 'const EMBEDDED_PROJECT', "new ResizeObserver(fit)")):
        raise ValueError('Could not identify the complete V5 editor script')
    if re.search(r'skybridge|__codex|/home/|/Users/|<iframe|<script\s+src', ui + app, re.I):
        raise ValueError('A capture wrapper or a local reference was found inside the editor')
    start = re.search(r'\bconst ASSETS\s*=\s*', app)
    if not start:
        raise ValueError('Expected the V5 artwork table')
    old, end = json.JSONDecoder().raw_decode(app[start.end():])
    if not set(MARKS) <= old.keys():
        raise ValueError('The V5 artwork roles changed')
    assets = {}
    for role, variant in MARKS.items():
        data = (ROOT / 'assets/icon' / f'peersus-{variant}-preview.svg').read_bytes()
        git_blob = hashlib.sha1(f'blob {len(data)}\0'.encode() + data).hexdigest()
        assets[role] = {'svg': data.decode(), 'sha': git_blob}
    app = app[:start.end()] + json.dumps(assets, ensure_ascii=False).replace('<', '\\u003c') + app[start.end() + end:]
    font = base64.b64encode(FONT.read_bytes()).decode('ascii')
    art_css, replacements = re.subn(r'@font-face\s*\{[^{}]+\}',
        "@font-face{font-family:Quicksand;src:url(data:font/ttf;base64," + font
        + ") format('truetype');font-weight:300 700;font-display:swap}", styles[1])
    if replacements != 1 or re.search(r'@import|url\([\'\"]?https?://', art_css + styles[2], re.I):
        raise ValueError('The editor stylesheet must not load remote assets')
    script_hash = base64.b64encode(hashlib.sha256(app.encode()).digest()).decode('ascii')
    policy = (f"default-src 'none'; script-src 'sha256-{script_hash}'; style-src 'unsafe-inline'; "
              "img-src data: blob:; font-src data:; connect-src 'none'; base-uri 'none'; form-action 'none'")
    return ('<!doctype html>\n<html lang="en"><head><meta charset="utf-8">'
            '<meta name="viewport" content="width=device-width,initial-scale=1">'
            '<meta name="referrer" content="no-referrer">'
            f'<meta http-equiv="Content-Security-Policy" content="{policy}">'
            f'<title>Peersus — Brand Studio V5</title>{art_css}{styles[2]}</head>'
            f'<body>{ui}<script>{app}</script></body></html>\n')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, default=ROOT / 'target/brand-studio/peersus-brand-studio.html')
    args = parser.parse_args()
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(studio_html(), encoding='utf-8')
    schema = args.out.with_name(SCHEMA.name)
    if schema.resolve() != SCHEMA:
        schema.write_bytes(SCHEMA.read_bytes())
    print(args.out)
    print(schema)


if __name__ == '__main__':
    main()
