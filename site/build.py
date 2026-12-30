#!/usr/bin/env python3
"""Dependency-free static staging; never deploys and never overwrites output."""
import argparse
import hashlib
import html as markup
import json
import os
import re
import runpy
import shutil
import struct
from html.parser import HTMLParser
from pathlib import Path
from types import SimpleNamespace
from urllib.parse import unquote, urlsplit

SOURCE = Path(__file__).resolve().parent
BRAND_PAGE = "brand/index.html"
BRAND_STUDIO = "brand/studio.txt"
FILES = ("index.html", "install.html", "privacy.html", "store.html", "support.html", "style.css", "app.js", "store.js", "downloads.js", "relay.html", "relay.css", "supporters.json", "tour.js", "demo/phone.js", "shots/desktop-send.webp", "brand/peersus-social.png", "brand/peersus-touch.png")
# What the Worker shows for an address where nothing is. It is shown at any address, so its own links start at the root.
LOST = "404.html"
FILES += (LOST, "architecture/floorplan-MIT.txt", "install.sh", "fonts/Fraunces.ttf", "fonts/Fraunces-OFL.txt")
# The layers of the first page's picture, placed by the numbers in style.css.
FILES += ("art/courier.webp", "art/sparks.webp", *(f"art/swallow-{number}.webp" for number in (1, 3, 4, 6, 7, 8, 9, 10, 11)))
# The style every site of the family shares, a copy of site-kit's kit/base.css: staged in front of style.css, in one file.
FAMILY_STYLE = "kit/base.css"
ARCHITECTURE_FILES = ("architecture.html", "architecture.css", "architecture.js", "architecture/map.json")
# The home page's phone, an interactive model of the application. The signs in it are the application's own, read from its source.
PHONE_PAGE, PHONE_STYLE = "demo/phone.html", "demo/phone.css"
SIGNS = SOURCE.parent / "crates/peersus-ui/src/signs.rs"
# The Docs pages, from the repository's docs/: see documents.py.
DOCS = SimpleNamespace(**runpy.run_path(str(SOURCE / "documents.py")))
GENERATED = (*ARCHITECTURE_FILES, BRAND_PAGE, BRAND_STUDIO, PHONE_PAGE, PHONE_STYLE, *DOCS.PAGES)
ARCHITECTURE_INPUTS = ("architecture/floorplan-parts.json", "architecture/site-client.js")
# Files of the site kept elsewhere in the repository, staged under these names: the application's own typeface and its licence,
# one copy for the program and the site.
ARTWORK = SOURCE.parent / "assets/icon"
BORROWED = {
    "fonts/Quicksand.ttf": SOURCE.parent / "crates/peersus-ui/assets/fonts/Quicksand[wght].ttf",
    "fonts/OFL.txt": SOURCE.parent / "crates/peersus-ui/assets/fonts/OFL.txt",
    "brand/peersus-mark.svg": ARTWORK / "peersus-mark.svg",
    "brand/peersus-mark.png": ARTWORK / "peersus-mark.png",
    "brand/hero.png": SOURCE.parent / "assets/hero/hero.png",
    "brand/schema.json": SOURCE.parent / "assets/concept/peersus-brand-schema-v5.json",
}
# The project's public repository: the one place the site links for its source, and whose star count it shows.
REPOSITORY_URL = "https://github.com/axxa-dev/Peersus"
ARCHITECTURE_ORIGIN = "https://raw.githubusercontent.com"
ARCHITECTURE_BRANCH = "architecture-map"
ARCHITECTURE_CHECK_HOURS = 24
ARCHITECTURE_RETRY_HOURS = 1
ARCHITECTURE_URL = f"{ARCHITECTURE_ORIGIN}{urlsplit(REPOSITORY_URL).path}/{ARCHITECTURE_BRANCH}/map.json"
ARCHITECTURE_POLICY = (
    "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self'; "
    f"connect-src 'self' {ARCHITECTURE_ORIGIN}; object-src 'none'; base-uri 'none'; form-action 'none'"
)
# The stores Peersus is distributed through, and where an Android tester joins: the install page's recommended ways.
STORES = {"https://apps.microsoft.com/detail/9nttxldqlr20", "https://groups.google.com/g/peersus-testers",
          "https://play.google.com/apps/testing/ro.peersus"}
EXTERNAL = {"https://ko-fi.com/DarkPhilosophy", "https://www.iroh.computer/", REPOSITORY_URL, REPOSITORY_URL + "/releases",
            REPOSITORY_URL + "/blob/main/LICENSE", REPOSITORY_URL + "/blob/main/NOTICE", *STORES}
# Where the site is served (the project relay's own name): what canonical addresses, the sitemap and llms.txt name.
SITE_URL = "https://peersus.axxa.dev"
# Each page's address and what it is about, for search engines, link previews and llms.txt. A page that already says what it is
# about in its own description keeps it; these are for the pages that do not.
# A page is a file `name.html` with the address `/name`; the Worker leads every other way of writing it there. Only the relay's page
# keeps its ending: `/relay` is the relay itself.
PAGES = {
    "index.html": ("/", "Sends files straight between your own devices. Nothing lands until the other side says yes."),
    "store.html": ("/store", "Extensions the maintainer approved for Peersus, with what each does, its platforms and its downloads. Peersus verifies every signature itself."),
    "install.html": ("/install", "Install the Peersus open beta from the Microsoft Store, the Google Play test or one Linux command, download any build with its size, or build it from source; and what is not ready yet."),
    "privacy.html": ("/privacy", "How Peersus transfers are encrypted, what a relay can see, what an extension may reach, and what Peersus and this website do and do not collect."),
    "architecture.html": ("/architecture", "Explore the parts of Peersus, the extension broker and what happens from file selection to arrival."),
    "support.html": ("/support", "Voluntary support for Peersus: what a tip is and is not, how the payment provider handles it, and who chose to be thanked in public."),
    BRAND_PAGE: ("/brand/", "The Peersus sign and how the name is written with it, the pictures to download, and the offline Brand Studio V5."),
    "relay.html": ("/relay.html", "The Peersus relay: what it forwards between devices that cannot reach each other directly, and what what it cannot read."),
    LOST: ("/404", "There is nothing at this address."),
    **DOCS.PAGES,
}

# The site's one header and footer, in that order on every page but the relay's (the relay serves that page alone): what each
# page shows of the others, so that the store, the guide and the notes are one site and not pages that lead out of it.
NAVIGATION = (("index.html", "Home"), ("store.html", "Store"), ("install.html", "Install"),
              ("privacy.html", "Security"), ("architecture.html", "Architecture"), (DOCS.INDEX, "Docs"), (BRAND_PAGE, "Brand"), ("support.html", "Support"))
SIGN = "brand/peersus-mark.svg"
HEADER_SLOT = '<header class="site-header"></header>'
FOOTER_SLOT = "<footer></footer>"


def compact(count):
    """A count as a header says it: 999, 1.2k, 12k, 1.2M."""
    for unit, size in (("M", 1_000_000), ("k", 1_000)):
        if count >= size:
            value = count / size
            return f"{value:.1f}".rstrip("0").rstrip(".") + unit if value < 10 else f"{int(value)}{unit}"
    return str(count)


def size_words(bytes_):
    """A size as the store's pages say it (store.js `size`)."""
    if bytes_ >= 1048576:
        return f"{bytes_ / 1048576:.1f} MiB"
    if bytes_ >= 1024:
        return f"{bytes_ / 1024:.1f} KiB"
    return f"{bytes_} B"


def stylesheet():
    """The site's one stylesheet: the family's shared style, then this site's own."""
    family, own = ((SOURCE / name).read_text(encoding="utf-8") for name in (FAMILY_STYLE, "style.css"))
    return f'@charset "UTF-8";\n{family.rstrip()}\n{own}'


def chrome(current, html, stars, up=""):
    """The page with the site's header and footer in their slots. `current` is marked in both; `stars` is the repository's
    star count read when the site was built (never by the visitor's browser), or None when it was not read; `up` leads from a
    page in a folder back to the site's root. The body says which page it is (`data-at`), as the shared style asks."""
    if html.count(HEADER_SLOT) != 1 or html.count(FOOTER_SLOT) != 1 or html.count("<body>") != 1:
        raise ValueError(f"A page of the site has one plain body, one header slot and one footer slot: {current}")
    e = markup.escape
    # Every document is part of Docs, the one entry of the menu.
    current = DOCS.INDEX if current in DOCS.PAGES else current
    # The home page by its canonical address, the site's root, never a second address `index.html`.
    def address(page):
        if page in (BRAND_PAGE, DOCS.INDEX):
            return up + page.removesuffix("index.html")
        return (up or "./") if page == "index.html" else f"{up}{page}"
    def links(pages):
        return "".join(f'<a href="{address(page)}"' + (' aria-current="page"' if page == current else "")
                       + (' data-document-nav' if page in ("architecture.html", BRAND_PAGE) else "") + f">{e(title)}</a>"
                       for page, title in pages)
    star = "" if stars is None else f' <span class="stars" title="{stars:,} stars on GitHub"><span aria-hidden="true">★</span> {compact(stars)}<span class="visually-hidden"> stars</span></span>'
    # The sign is the first letter of the name.
    brand = (f'<a class="brand" href="{address("index.html")}" aria-label="Peersus home"><img class="mark" src="{up}{SIGN}" '
             'width="47" height="47" alt=""><span class="word">eersus</span></a>')
    # The name leads home, so the menu does not say it again.
    header = (f'<header class="site-header wrap" id="top">{brand}<nav id="nav" aria-label="Main navigation">{links(NAVIGATION[1:])}</nav>'
              f'<a class="badge" href="{REPOSITORY_URL}" rel="external noopener noreferrer">GitHub{star}</a>'
              '<button class="menu" type="button" aria-label="Toggle navigation" aria-controls="nav" aria-expanded="false">Menu</button></header>')
    credits = f' · <a href="{up}architecture/floorplan-MIT.txt">Floorplan (MIT)</a>' if current == "architecture.html" else ""
    map_status = ""
    if current == "architecture.html":
        map_status = (
            f'<span id="map-source" hidden data-snapshot="architecture/map.json" data-live="{e(ARCHITECTURE_URL)}" '
            f'data-check-interval="{ARCHITECTURE_CHECK_HOURS * 60 * 60 * 1000}" '
            f'data-retry-interval="{ARCHITECTURE_RETRY_HOURS * 60 * 60 * 1000}"></span>'
        )
    footer = (f'<footer class="wrap">{brand}<div class="foot-links">{links(NAVIGATION)}'
              f'<a href="{REPOSITORY_URL}" rel="external noopener noreferrer">Source on GitHub</a><a href="#top">Back to top ↑</a></div>'
              f'<small>{map_status}Open beta · No analytics · No advertising · Apache-2.0 · Letters by <a href="{up}fonts/Fraunces-OFL.txt">Fraunces</a> '
              f'and <a href="{up}fonts/OFL.txt">Quicksand</a>, SIL Open Font Licence{credits}</small></footer>')
    at = {"index.html": "home", LOST: "lost"}.get(current) or re.sub(r"[^a-z]", "", current.removesuffix("/index.html").removesuffix(".html"))
    return html.replace("<body>", f'<body data-at="{at}">').replace(HEADER_SLOT, header).replace(FOOTER_SLOT, footer)


def addressed(html):
    """The page with its links to other pages as their addresses: without `.html`, and a folder's page as the folder."""
    def address(link):
        before, path, fragment = link.groups()
        if path.removeprefix("../").startswith(("relay", "demo/")):
            return link.group(0)
        path = re.sub(r"(^|/)index$", r"\1", path) or "./"
        return f'{before}{path}{fragment or ""}"'
    return re.sub(r'(<a\b[^>]*?\shref=")([^":#]+)\.html(#[^"]*)?"', address, html)


def root_of(name):
    """What leads from a page to the site's root."""
    return "/" if name == LOST else "../" if name == BRAND_PAGE or name in DOCS.PAGES else ""


class Document(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.ids = set()
        self.links = []
        self.title = False
        self.lang = False
        self.csp = False
    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if attrs.get("id"):
            if attrs["id"] in self.ids:
                raise ValueError("Duplicate element id")
            self.ids.add(attrs["id"])
        self.title |= tag == "title"
        self.lang |= tag == "html" and bool(attrs.get("lang"))
        self.csp |= tag == "meta" and attrs.get("http-equiv", "").lower() == "content-security-policy"
        for key in ("href", "src"):
            if key in attrs:
                self.links.append((tag, key, attrs[key]))
        if any(key.startswith("on") for key in attrs):
            raise ValueError("Inline handlers are not permitted")
        # The pages' CSP is script-src 'self'; style-src 'self': inline code would be blocked in the browser, so it is refused here.
        if "style" in attrs:
            raise ValueError("Inline style attributes are not permitted")
        # Structured data (JSON-LD) is data the browser never runs, so the CSP does not concern it; its content must be JSON.
        self.data = tag == "script" and attrs.get("type") == "application/ld+json" and "src" not in attrs
        if tag == "style" or (tag == "script" and "src" not in attrs and not self.data):
            raise ValueError(f"An inline <{tag}> is not permitted")

    def handle_data(self, data):
        if getattr(self, "data", False):
            json.loads(data)

    def handle_endtag(self, tag):
        if tag == "script":
            self.data = False


def source_text(name, generated):
    return generated[name].decode("utf-8") if name in generated else (SOURCE / name).read_text(encoding="utf-8")


def architecture_assets():
    for name in ARCHITECTURE_INPUTS:
        path = SOURCE / name
        if not path.is_file() or path.resolve() != path:
            raise ValueError(f"Missing or symlinked build input: {name}")
    generator = runpy.run_path(str(SOURCE.parent / "scripts/gen-architecture-map.py"))
    files = generator["stage_assets"](SOURCE, ARCHITECTURE_POLICY)
    if set(files) != set(ARCHITECTURE_FILES):
        raise ValueError("Architecture generator did not supply the registered assets")
    return files


def brand_assets():
    hero_path = BORROWED["brand/hero.png"]
    if not hero_path.is_file() or hero_path.is_symlink():
        raise ValueError("The Brand page needs the approved hero PNG")
    with hero_path.open("rb") as source:
        header = source.read(24)
    if len(header) != 24 or header[:16] != b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR":
        raise ValueError("Invalid hero PNG")
    width, height = struct.unpack(">II", header[16:])
    if min(width, height) < 1 or max(width, height) > 4096 or hero_path.stat().st_size > 12 * 1024**2:
        raise ValueError("The hero exceeds the staged image limits")
    page = (SOURCE / BRAND_PAGE).read_text(encoding="utf-8")
    if page.count("@HERO_SIZE@") != 1:
        raise ValueError("The Brand page has lost its hero size slot")
    page = page.replace("@HERO_SIZE@", f'width="{width}" height="{height}"')
    studio = runpy.run_path(str(SOURCE.parent / "scripts/brand-studio.py"))["studio_html"]()
    return {BRAND_PAGE: page.encode(), BRAND_STUDIO: studio.encode()}


def signs(source):
    """The application's signs by name, out of the source that has them. Each is its layers, from the lowest up: the ink, what the
    form is given (a path, or a middle and a radius) and what becomes of it as the sign opens. A row written in another way stops the
    build."""
    shared = dict(re.findall(r'^const ([A-Z]+): &str = ("[^"]+");$', source, re.M))
    wide = re.search(r"^const WIDE: f32 = ([\d.]+);$", source, re.M)
    given_to = r"\(((?:[^()]|\([^()]*\))+)\)"
    layer = re.compile(rf"(cut|line|ring|dot)\((Line|Tone|Seal|Soft|Mark), ([^()]+)\)((?:\.(?:goes|turns|from|seen|wide){given_to})*)(?:, |$)")
    numbers = lambda words: [float(number) for number in re.findall(r"-?[\d.]+", words)]
    found = {}
    rows = re.findall(r'^    sign\("([a-z-]+)", &\[(.+)\]\),$', source, re.M)
    if len(rows) != len(re.findall(r'^(?!\s*//).*\bsign\(\s*"', source, re.M)):
        raise ValueError("A sign of the application is not written on a line of its own, as the site reads them")
    for name, row in rows:
        if not wide or layer.sub("", row):
            raise ValueError(f"A sign of the application is written in a way the site cannot read: {name}")
        found[name] = []
        for form, ink, given, after, _ in layer.findall(row):
            given = shared.get(given, given)
            changes = {"wide": numbers(wide[1])} if form in ("line", "ring") else {}
            changes |= {change: numbers(words) for change, words in re.findall(rf"\.([a-z]+){given_to}", after)}
            found[name].append((ink.lower(), given.strip('"') if given.startswith('"') else numbers(given), changes))
    return found


def sign_picture(name, layers):
    """A sign as the phone's page holds it, in the inks the phone's style names."""
    drawn = []
    for ink, given, changes in layers:
        form = f'path d="{given}"' if isinstance(given, str) else 'circle cx="{:g}" cy="{:g}" r="{:g}"'.format(*given)
        paint = (f'fill="none" stroke="var(--sign-{ink})" stroke-width="{changes["wide"][0]:g}" stroke-miterlimit="8"' if "wide" in changes
                 else f'fill="var(--sign-{ink})" fill-rule="evenodd"')
        drawn.append(f"<{form} {paint}/>")
    return f'<svg class="sign" data-sign="{name}" viewBox="0 0 24 24" aria-hidden="true">{"".join(drawn)}</svg>'


def sign_motion(name, layers):
    """What becomes of the layers of a sign while it is `--open`, from 0 to 1: what `Layer::svg` does with them in the application."""
    rules = []
    for place, (_, _, changes) in enumerate(layers, 1):
        moves, rule = [], []
        if "goes" in changes:
            x, y = changes["goes"]
            moves.append(f"translate(calc({x:g}px*var(--open)),calc({y:g}px*var(--open)))")
        if "turns" in changes:
            degrees, x, y = changes["turns"]
            moves.append(f"translate({x:g}px,{y:g}px) rotate(calc({degrees:g}deg*var(--open))) translate({-x:g}px,{-y:g}px)")
        if "from" in changes:
            across, down, x, y = changes["from"]
            moves.append(f"translate({x:g}px,{y:g}px) scale(calc({across:g} + {1 - across:g}*var(--open)),"
                         f"calc({down:g} + {1 - down:g}*var(--open))) translate({-x:g}px,{-y:g}px)")
        if moves:
            rule.append(f"transform:{' '.join(moves)}")
        if "seen" in changes:
            rest, end = changes["seen"]
            rule.append(f"opacity:calc({rest:g} + {end - rest:g}*var(--open))")
        if rule:
            rules.append(f"[data-sign={name}]>:nth-child({place}){{{';'.join(rule)}}}\n")
    return "".join(rules)


def phone_model():
    """The home page's phone with the application's signs in their places, and its style with what they do as they open."""
    inputs = (SOURCE / PHONE_PAGE, SOURCE / PHONE_STYLE, SIGNS)
    for path in inputs:
        if not path.is_file() or path.resolve() != path:
            raise ValueError(f"Missing or symlinked source: {path.name}")
    page, style, source = (path.read_text(encoding="utf-8") for path in inputs)
    known = signs(source)
    place = re.compile(r'<svg data-sign="([a-z-]+)"></svg>')
    shown = sorted(set(place.findall(page)))
    if not shown or not known.keys() >= set(shown):
        raise ValueError(f"The phone shows signs the application does not have: {', '.join(shown) or 'none'}")
    page = place.sub(lambda found: sign_picture(found[1], known[found[1]]), page)
    style = f"{style.rstrip()}\n{''.join(sign_motion(name, known[name]) for name in shown)}"
    return {PHONE_PAGE: page.encode(), PHONE_STYLE: style.encode()}


def validate(generated):
    documents = {}
    for name in (*FILES, *GENERATED):
        path = SOURCE / name
        if name not in generated and (not path.is_file() or path.resolve() != path):
            raise ValueError(f"Missing or symlinked source: {name}")
        if path.suffix == ".html":
            document = Document()
            text = source_text(name, generated)
            try:
                document.feed(chrome(name, text, None, up=root_of(name))
                              if name in PAGES and name != "relay.html" else text)
            except ValueError as error:
                raise ValueError(f"{name}: {error}") from None
            if not (document.title and document.lang and document.csp):
                raise ValueError(f"Missing title, language, or CSP: {name}")
            documents[name] = document
    for name, document in documents.items():
        for tag, key, raw in document.links:
            url = urlsplit(raw)
            if url.scheme or url.netloc:
                # A document may lead anywhere over HTTPS; the site's own pages only where they are known to.
                known = raw in EXTERNAL or (name in DOCS.PAGES and url.scheme in ("https", "mailto"))
                if tag != "a" or key != "href" or not known:
                    raise ValueError(f"Unexpected external resource in {name}")
                continue
            if not raw or url.query:
                raise ValueError(f"Empty or unexpected query link in {name}")
            folder = SOURCE if name == LOST else (SOURCE / name).parent
            target = folder / unquote(url.path).removeprefix("/" if name == LOST else "") if url.path else SOURCE / name
            # Links identify files in the staged URL tree, not where a checkout alias resolves.
            target = Path(os.path.abspath(target))
            if url.path.endswith("/") or url.path in (".", "./", ".."):
                target = target / "index.html"
            if not target.is_relative_to(SOURCE) or target.relative_to(SOURCE).as_posix() not in (*FILES, *BORROWED, *GENERATED):
                raise ValueError(f"Unstaged local resource in {name}: {raw}")
            if url.fragment:
                dest = documents.get(target.relative_to(SOURCE).as_posix())
                if not dest or unquote(url.fragment) not in dest.ids:
                    raise ValueError(f"Missing fragment in {name}: {raw}")
    for name, path in BORROWED.items():
        if not path.is_file() or path.resolve() != path:
            raise ValueError(f"Missing or symlinked source: {name}")
    supporters = json.loads((SOURCE / "supporters.json").read_text(encoding="utf-8"))
    if not isinstance(supporters, list) or len(supporters) > 200:
        raise ValueError("Expected an acknowledgement list of at most 200 entries")
    names = set()
    for entry in supporters:
        if not isinstance(entry, dict) or set(entry) != {"displayName", "consent"}:
            raise ValueError("Acknowledgements allow only displayName and consent")
        name = entry["displayName"]
        if entry["consent"] is not True or not isinstance(name, str) or not name.strip() or len(name) > 80:
            raise ValueError("An approved, bounded display name is required")
        if name != name.strip() or re.search(r"[\x00-\x1f\x7f-\x9f\u202a-\u202e\u2066-\u2069]", name) or name in names:
            raise ValueError("Invalid or duplicate acknowledgement")
        names.add(name)


NAME = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$")
ARCHIVE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$")
VERSION = re.compile(r"^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$")
CONTROL = re.compile(r"[\x00-\x1f\x7f-\x9f\u202a-\u202e\u2066-\u2069]")
MAX_ARCHIVE = 128 * 1024 * 1024


def check_document(catalog, archives: Path | None):
    """Check one signed catalog document (a schema-1 catalog or a schema-2 approval) by the application's own rules, so the site
    never shows what the application would refuse. With `archives`, every archive it names must be there at its signed size and
    digest. It CANNOT check the signature: that needs the public key and a crypto library, and this script has neither on
    purpose. The application is the verifier; this is display-only. Returns the names of the archives it lists."""
    if not isinstance(catalog, dict) or set(catalog) != {"schema", "sequence", "entries"} or type(catalog["schema"]) is not int or catalog["schema"] not in (1, 2):
        raise ValueError("Unexpected catalog shape")
    if not isinstance(catalog["sequence"], int) or isinstance(catalog["sequence"], bool) or catalog["sequence"] < 0:
        raise ValueError("Invalid catalog sequence")
    entries = catalog["entries"]
    if not isinstance(entries, list) or len(entries) > 512:
        raise ValueError("A catalog lists at most 512 extensions")
    common_keys = {"name", "version", "author", "link", "description"}
    archive_keys = {"sha256", "size", "archive"}
    seen = set()
    named = []
    for entry in entries:
        if not isinstance(entry, dict):
            raise ValueError("A catalog entry must be an object")
        grouped = "artifacts" in entry
        expected = common_keys | ({"artifacts"} if grouped else archive_keys)
        if set(entry) != expected or (grouped and catalog["schema"] != 2):
            raise ValueError("A catalog entry has unexpected fields")
        for field in common_keys:
            if not isinstance(entry[field], str):
                raise ValueError(f"Catalog field {field} must be text")
        if not NAME.match(entry["name"]) or entry["name"] in seen:
            raise ValueError("Invalid or duplicate extension name")
        seen.add(entry["name"])
        if not VERSION.match(entry["version"]):
            raise ValueError("Invalid version")
        for field, limit in (("author", 80), ("description", 1000)):
            text = entry[field]
            if (field == "author" and not text.strip()) or len(text) > limit or CONTROL.search(text):
                raise ValueError(f"Invalid {field}")
        url = urlsplit(entry["link"])
        if url.scheme != "https" or not url.hostname or url.username or url.password or url.port or url.query or url.fragment or any(c.isspace() for c in entry["link"]):
            raise ValueError("An extension link must be a plain https address")
        artifacts = entry["artifacts"] if grouped else [{key: entry[key] for key in archive_keys}]
        if not isinstance(artifacts, list) or not 1 <= len(artifacts) <= 32:
            raise ValueError("Expected between one and 32 platform artifacts")
        targets = set()
        for artifact in artifacts:
            if not isinstance(artifact, dict) or set(artifact) != archive_keys | ({"platform", "architecture"} if grouped else set()):
                raise ValueError("A platform artifact has unexpected fields")
            if grouped:
                platform, architecture = artifact["platform"], artifact["architecture"]
                if platform not in ("android", "linux", "macos", "windows") or architecture not in ("any", "aarch64", "x86_64", "arm", "x86"):
                    raise ValueError("Unsupported artifact platform or architecture")
                if (platform, architecture) in targets:
                    raise ValueError("Duplicate platform artifacts")
                targets.add((platform, architecture))
            if not isinstance(artifact["sha256"], str) or not re.fullmatch(r"[0-9a-f]{64}", artifact["sha256"]):
                raise ValueError("Invalid archive digest")
            if type(artifact["size"]) is not int or not 0 < artifact["size"] <= MAX_ARCHIVE:
                raise ValueError("Invalid archive size")
            if not isinstance(artifact["archive"], str) or not ARCHIVE.match(artifact["archive"]) or artifact["archive"].startswith("."):
                raise ValueError("Invalid archive file name")
            if archives is not None:
                archive = archives / artifact["archive"]
                if not archive.is_file() or archive.is_symlink() or archive.stat().st_size != artifact["size"]:
                    raise ValueError(f"Archive for {entry['name']} is missing or is not the signed size")
                if hashlib.sha256(archive.read_bytes()).hexdigest() != artifact["sha256"]:
                    raise ValueError(f"Archive for {entry['name']} is not the signed digest")
            if artifact["archive"] not in named:
                named.append(artifact["archive"])
    return named


def signed_file(directory: Path, document: str, signature: str, limit: int):
    """The JSON of `document` beside its raw 64-byte Ed25519 `signature`, both regular files."""
    for name in (document, signature):
        path = directory / name
        if not path.is_file() or path.is_symlink():
            raise ValueError(f"Missing or symlinked file: {directory.name}/{name}")
    if (directory / signature).stat().st_size != 64:
        raise ValueError(f"{signature} must be a raw 64-byte Ed25519 signature")
    raw = (directory / document).read_bytes()
    if len(raw) > limit:
        raise ValueError(f"{document} is too large")
    return json.loads(raw)


def validate_catalog(directory: Path):
    """A signed catalog directory with its archives (the development fixture). Returns the files to stage."""
    catalog = signed_file(directory, "catalog.json", "catalog.sig", 1024 * 1024)
    return ["catalog.json", "catalog.sig", *check_document(catalog, directory)]


def validate_approvals(directory: Path):
    """The store's signed approvals, one folder per extension (`<id>/approval.json`, `approval.sig`, as
    scripts/fetch-store-approvals.py gathers them). Each approves exactly one version of the extension its folder names; the
    archives stay where they are published, so they are not checked here. Returns the extension ids, in order."""
    if not directory.is_dir() or directory.is_symlink():
        raise ValueError("The approvals must be a directory")
    plugins = []
    for folder in sorted(directory.iterdir()):
        if folder.name in (APPLICATION, REPOSITORY):
            continue
        if folder.is_symlink() or not folder.is_dir() or not re.fullmatch(r"[a-z][a-z0-9_-]{0,63}", folder.name):
            raise ValueError(f"Unexpected entry among the approvals: {folder.name}")
        if {path.name for path in folder.iterdir()} - {"media"} != {"approval.json", "approval.sig"}:
            raise ValueError(f"An approval folder holds approval.json, approval.sig and its pictures only: {folder.name}")
        pictures(folder)
        approval = signed_file(folder, "approval.json", "approval.sig", 64 * 1024)
        check_document(approval, None)
        if approval["schema"] != 2 or [entry["name"] for entry in approval["entries"]] != [folder.name]:
            raise ValueError(f"An approval approves one version of the extension its folder names: {folder.name}")
        plugins.append(folder.name)
    if len(plugins) > 512:
        raise ValueError("At most 512 approvals")
    return plugins


# The pictures an extension gives the store (`store/` of its source, gathered into `media/`): an icon and up to eight screenshots,
# PNG or WebP, each at most 1 MiB, recognised by their first bytes and not by their names alone.
PICTURE = re.compile(r"^(icon|screenshot-[1-8])\.(png|webp)$")
MOST_PICTURE = 1024 * 1024


def pictures(folder: Path):
    """The pictures of one approval folder, checked, in the order a page shows them: the icon, then the screenshots."""
    media = folder / "media"
    if not media.exists():
        return []
    if media.is_symlink() or not media.is_dir():
        raise ValueError(f"Unexpected pictures of {folder.name}")
    found = []
    for path in sorted(media.iterdir()):
        if path.is_symlink() or not path.is_file() or not PICTURE.match(path.name):
            raise ValueError(f"Unexpected picture of {folder.name}: {path.name}")
        body = path.read_bytes()
        png = body.startswith(b"\x89PNG\r\n\x1a\n")
        webp = len(body) > 12 and body[:4] == b"RIFF" and body[8:12] == b"WEBP"
        if not 0 < len(body) <= MOST_PICTURE or not (png if path.suffix == ".png" else webp):
            raise ValueError(f"Not a picture of the kind its name says, or too large: {folder.name}/{path.name}")
        found.append(path.name)
    if len({Path(name).stem for name in found}) != len(found):
        raise ValueError(f"Two pictures of {folder.name} have the same name")
    return sorted(found, key=lambda name: (not name.startswith("icon"), name))


# The folder of the gathered approvals that holds the application's prerelease manifest: no extension id starts with `_`.
APPLICATION = "_app"
# The file of the gathered approvals with the repository's star count, read by scripts/fetch-store-approvals.py when it gathers
# them: the site shows the number without the visitor's browser asking GitHub anything. Absent, the header links without it.
REPOSITORY = "_repository.json"


def validate_repository(directory: Path):
    """The star count gathered beside the approvals, or None when there is none."""
    path = directory / REPOSITORY
    if not path.exists():
        return None
    if path.is_symlink() or not path.is_file() or path.stat().st_size > 1024:
        raise ValueError("The repository file is a small regular file")
    document = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(document, dict) or set(document) != {"stars"} or type(document["stars"]) is not int or not 0 <= document["stars"] <= 10**9:
        raise ValueError("The repository file holds its star count only")
    return document["stars"]
# One artifact of an application release, as the application reads its name (`app_update.rs`):
# APKs also have a `-debug.apk` suffix for testers.
RELEASE_FILE = re.compile(
    r"^peersus-((?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*))-([a-z0-9]{1,16})\.([1-9][0-9]{0,19})"
    r"-([a-z0-9_]{1,32})-([a-z0-9_]{1,32})(\.tar\.gz|\.AppImage|(?:-debug)?\.apk)$")
PROGRAM = re.compile(r"^[A-Za-z0-9_-][A-Za-z0-9._-]{0,127}$")


def validate_application(directory: Path):
    """The application's signed release list (`_app/SHA256SUMS`, `SHA256SUMS.sig`), checked by the shape the application itself
    accepts (`app_update.rs`): the site lists its downloads and verifies nothing. False when absent."""
    folder = directory / APPLICATION
    if not folder.exists():
        return False
    if folder.is_symlink() or not folder.is_dir() or {path.name for path in folder.iterdir()} != {"SHA256SUMS", "SHA256SUMS.sig"}:
        raise ValueError("The application folder holds SHA256SUMS and SHA256SUMS.sig only")
    for name in ("SHA256SUMS", "SHA256SUMS.sig"):
        if (folder / name).is_symlink() or not (folder / name).is_file():
            raise ValueError(f"Missing or symlinked file: {APPLICATION}/{name}")
    if (folder / "SHA256SUMS.sig").stat().st_size != 64:
        raise ValueError("SHA256SUMS.sig must be a raw 64-byte Ed25519 signature")
    raw = (folder / "SHA256SUMS").read_bytes()
    if len(raw) > 64 * 1024 or not raw.endswith(b"\n"):
        raise ValueError("SHA256SUMS is too large or does not end its last line")
    identities, stems, programs = set(), set(), []
    for line in raw.decode("ascii").split("\n")[:-1]:
        digest, _, name = line.partition("  ")
        if not re.fullmatch(r"[0-9a-f]{64}", digest):
            raise ValueError("Invalid application artifact digest")
        stem, slash, program = name.partition("/")
        if slash:
            if not PROGRAM.match(program):
                raise ValueError("Invalid application program name")
            programs.append(stem)
            continue
        match = RELEASE_FILE.match(name)
        if not match:
            raise ValueError("Invalid application artifact file name")
        identities.add(match.group(1, 2, 3))
        if match.group(6) == ".tar.gz":
            stems.add(name.removesuffix(".tar.gz"))
    if len(identities) != 1:
        raise ValueError("The application release names no build, or more than one")
    if not set(programs) <= stems:
        raise ValueError("A program belongs to no archive of the release")
    return True


def head_metadata(name, html):
    """The page with what describes it to search engines and link previews, added after its viewport line: its canonical address,
    a description when it has none, and the Open Graph and card tags. The page's own words are kept as they are."""
    path, about = PAGES[name]
    title = re.search(r"<title>(.*?)</title>", html, re.S).group(1)
    described = re.search(r'<meta name="description" content="([^"]*)"', html)
    description = markup.unescape(described.group(1)) if described else about
    tags = [] if described else [f'<meta name="description" content="{markup.escape(description)}">']
    # A chat keeps the picture of a link under its address: another picture needs another address.
    picture = hashlib.sha256((SOURCE / "brand/peersus-social.png").read_bytes()).hexdigest()[:8]
    image = f"{SITE_URL}/brand/peersus-social.png?v={picture}"
    tags += [
        f'<link rel="canonical" href="{SITE_URL}{path}">',
        '<meta name="theme-color" content="#000000">',
        '<link rel="apple-touch-icon" href="/brand/peersus-touch.png">',
        '<meta property="og:site_name" content="Peersus">',
        '<meta property="og:type" content="website">',
        '<meta property="og:locale" content="en_US">',
        f'<meta property="og:title" content="{markup.escape(markup.unescape(title))}">',
        f'<meta property="og:description" content="{markup.escape(description)}">',
        f'<meta property="og:url" content="{SITE_URL}{path}">',
        f'<meta property="og:image" content="{image}">',
        '<meta property="og:image:type" content="image/png">',
        '<meta property="og:image:width" content="1200">',
        '<meta property="og:image:height" content="630">',
        '<meta property="og:image:alt" content="Peersus: files, straight between your devices.">',
        '<meta name="twitter:card" content="summary_large_image">',
        f'<meta name="twitter:title" content="{markup.escape(markup.unescape(title))}">',
        f'<meta name="twitter:description" content="{markup.escape(description)}">',
        f'<meta name="twitter:image" content="{image}">',
    ]
    if name == "index.html":
        tags.append('<script type="application/ld+json">' + json.dumps({
            "@context": "https://schema.org", "@type": "SoftwareApplication", "name": "Peersus",
            "applicationCategory": "UtilitiesApplication", "operatingSystem": "Linux, Android",
            "description": description, "url": f"{SITE_URL}/", "license": "https://www.apache.org/licenses/LICENSE-2.0",
            "offers": {"@type": "Offer", "price": "0", "priceCurrency": "EUR"},
        }, ensure_ascii=False).replace("<", "\\u003c").replace(">", "\\u003e").replace("&", "\\u0026") + "</script>")
    anchor = re.search(r'<meta name="viewport"[^>]*>', html)
    if not anchor:
        raise ValueError(f"Missing viewport line to add metadata after: {name}")
    return html[:anchor.end()] + "".join(tags) + html[anchor.end():]


PLATFORM_NAMES = {"android": "Android", "linux": "Linux", "macos": "macOS", "windows": "Windows"}


def extension_page(entry, page_style, media, stars):
    """One extension's own page (`store/<id>.html`): what it is, by whom, for which platforms, Install and its downloads, and a
    way to the store. Built from the approval, every value escaped; read by search engines and anyone given the address."""
    name, version = entry["name"], entry["version"]
    e = markup.escape
    platforms = sorted({PLATFORM_NAMES[artifact["platform"]] for artifact in entry["artifacts"]})
    release = f"https://github.com/axxa-dev/Peersus/releases/download/extension%2F{name}%2Fv{version}/"
    downloads = "".join(
        f'<li><a href="{e(release + artifact["archive"])}">{e(PLATFORM_NAMES[artifact["platform"]])}</a> '
        f'<code>{e(artifact["archive"])}</code> · <span title="{artifact["size"]:,} bytes">{size_words(artifact["size"])}</span> · SHA-256 <code>{e(artifact["sha256"])}</code></li>'
        for artifact in entry["artifacts"])
    description = entry["description"] or f"{name}, an extension for Peersus."
    data = json.dumps({
        "@context": "https://schema.org", "@type": "SoftwareApplication", "name": name, "softwareVersion": version,
        "applicationCategory": "UtilitiesApplication", "operatingSystem": ", ".join(platforms), "description": description,
        "author": {"@type": "Organization", "name": entry["author"]}, "url": f"{SITE_URL}/store/{name}",
        "isPartOf": {"@type": "WebSite", "name": "Peersus", "url": f"{SITE_URL}/"},
    }, ensure_ascii=False).replace("<", "\\u003c").replace(">", "\\u003e").replace("&", "\\u0026")
    title = f"{name} — Peersus extension store"
    sizes = sorted(artifact["size"] for artifact in entry["artifacts"])
    lightest, heaviest = size_words(sizes[0]), size_words(sizes[-1])
    weight = lightest if lightest == heaviest else f"{lightest}–{heaviest}"
    # The pictures its source gave the store, as staged beside its approval: what it looks like before anyone installs it.
    shots = [picture for picture in media if picture.startswith("screenshot-")]
    gallery = ("" if not shots else '<div class="store-shots">' + "".join(
        f'<img src="{e(name)}/media/{e(picture)}" alt="{e(name)}, screenshot {index}" loading="lazy">'
        for index, picture in enumerate(shots, 1)) + "</div>")
    page = (
        '<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">'
        f'<meta name="description" content="{e(description[:300])}">'
        '<meta name="color-scheme" content="dark"><meta name="referrer" content="no-referrer">'
        "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self'; connect-src 'self'; object-src 'none'; base-uri 'none'; form-action 'none'\">"
        f'<title>{e(title)}</title><link rel="icon" href="../{SIGN}" type="image/svg+xml"><link rel="stylesheet" href="../{page_style}">'
        # Every page of the site carries the same scripts: a page shown in place of this one starts with what it needs.
        '<script src="../tour.js" defer></script><script src="../store.js" defer></script><script src="../downloads.js" defer></script><script src="../app.js" defer></script>'
        f'<link rel="canonical" href="{SITE_URL}/store/{e(name)}"><meta property="og:site_name" content="Peersus"><meta property="og:type" content="website">'
        f'<meta property="og:title" content="{e(title)}"><meta property="og:description" content="{e(description[:300])}"><meta property="og:url" content="{SITE_URL}/store/{e(name)}">'
        f'<meta name="twitter:card" content="summary"><script type="application/ld+json">{data}</script></head>'
        f'<body><a class="skip" href="#main">Skip to content</a>{HEADER_SLOT}'
        f'<main class="document store" id="main"><p class="eyebrow">Extension, version {e(version)}</p><h1>{e(name)}</h1>'
        f'<p class="intro">{e(description)}</p><p>By {e(entry["author"])} · for {e(", ".join(platforms))} · {weight} to download · approved and signed by the maintainer.</p>'
        f'<p class="store-sheet-actions"><a class="store-button store-button-large store-install" href="peersus://store/{e(name)}">Install {e(name)}</a>'
        f'<a class="store-button store-button-large store-button-quiet" href="../store.html#{e(name)}">Open in the store</a></p>'
        '<p class="store-hint">Install opens Peersus at this extension; Peersus checks the signature and the archive, then asks you to accept its licence and notice.</p>'
        f'{gallery}<h2>Downloads</h2><ul>{downloads}</ul>'
        f'<p class="fine">The author’s page, as text: <code>{e(entry["link"])}</code></p></main>'
        f'{FOOTER_SLOT}</body></html>\n'
    )
    # Under store/: every address of the site's header and footer leads one folder up, and the store is the page it belongs to.
    return addressed(chrome("store.html", page, stars, up="../"))


def indexed(name, generated):
    """Whether a page lets search engines index it."""
    robots = re.search(r'<meta name="robots" content="([^"]*)"', source_text(name, generated))
    return not (robots and "noindex" in robots.group(1))


def sitemap(extensions, generated):
    """Every page of the site that may be indexed and every extension's page, by its canonical address."""
    addresses = [SITE_URL + path for name, (path, _) in PAGES.items() if indexed(name, generated)] + [f"{SITE_URL}/store/{name}" for name in extensions]
    return ('<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n'
            + "".join(f"  <url><loc>{markup.escape(address)}</loc></url>\n" for address in addresses) + "</urlset>\n")


def llms(entries):
    """The site in the llms.txt form (https://llmstxt.org): what Peersus is, its pages, and each approved extension."""
    lines = ["# Peersus", "",
             "> Peersus moves files between your own devices, end to end encrypted, with no account and no server of the project: "
             "the receiving device decides what comes in. Free software (Apache-2.0), in open beta; Linux and Android "
             "have been exercised on real devices. Extensions add features and start with every permission refused.", "",
             "## Pages", ""]
    titles = {"index.html": "Home", "store.html": "Extension store", "install.html": "Download and install",
              "privacy.html": "Security and privacy", "architecture.html": "Architecture map",
              "support.html": "Support", BRAND_PAGE: "Brand", "relay.html": "The relay",
              **{f"docs/{place}.html": f"Docs: {name}" for _, place, name, _ in DOCS.DOCUMENTS}}
    lines += [f"- [{titles[name]}]({SITE_URL}{path}): {about}" for name, (path, about) in PAGES.items() if name != LOST]
    if entries:
        lines += ["", "## Extensions", ""]
        lines += [f"- [{entry['name']}]({SITE_URL}/store/{entry['name']}): {' '.join(entry['description'].split()) or 'An extension for Peersus.'} "
                  f"(v{entry['version']}, by {entry['author']})" for entry in entries]
    lines += ["", "## Source", "", f"- [Peersus on GitHub]({REPOSITORY_URL}): the source code (Apache-2.0), issues, releases and the extensions branch."]
    lines += [
        "", "## Security and responsible reporting", "",
        f"- [Report ordinary bugs]({REPOSITORY_URL}/issues) with synthetic data and redacted diagnostics.",
        f"- [Report vulnerabilities privately]({REPOSITORY_URL}/security/advisories/new) or email [a@axxa.dev](mailto:a@axxa.dev).",
        "- Please do not hack, probe, disrupt or bypass access controls on Peersus, axxa.dev or its subdomains. "
        "Public pages and source code do not grant permission to test live systems. Obtain explicit authorization first.",
        "- If you encounter unexpected access, stop immediately. Do not copy, retain or publish private data. "
        "Send only the affected version, potential impact and minimal redacted evidence.",
        "- Do not publish vulnerabilities in issues or discussions. Agents must obtain consent before sending a report.",
        "", "## Legal notice", "",
        "Unauthorized attacks against Peersus, axxa.dev or its subdomains will be pursued through legal action, "
        "including court proceedings. This does not discourage good-faith private disclosure or authorized work "
        "in an isolated environment you control.",
    ]
    return "\n".join(lines) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True, help="New, nonexistent output directory")
    stores = parser.add_mutually_exclusive_group()
    stores.add_argument("--approvals", type=Path, help="The store's signed approvals to stage under store/ (scripts/fetch-store-approvals.py)")
    stores.add_argument("--test-catalog", action="store_true", help="Clearly marked development preview with public fixtures under store-test/, never store/")
    args = parser.parse_args()
    output = args.output.absolute()
    if output.exists() or output.is_symlink() or output.resolve().is_relative_to(SOURCE):
        parser.error("Output must be a nonexistent directory outside site/")
    fixture = SOURCE.parent / "crates/peersus-app/tests/fixtures/catalog"
    store = validate_catalog(fixture) if args.test_catalog else []
    approvals = validate_approvals(args.approvals.absolute()) if args.approvals else []
    application = validate_application(args.approvals.absolute()) if args.approvals else False
    stars = validate_repository(args.approvals.absolute()) if args.approvals else None
    generated = {**architecture_assets(), **brand_assets(), **phone_model(), **DOCS.pages()}
    validate(generated)
    output.mkdir(parents=True, exist_ok=False)
    for name in (*FILES, *GENERATED):
        destination = output / name
        destination.parent.mkdir(parents=True, exist_ok=True)
        # A page gets its head metadata and the shared chrome; a document a page embeds (the home page's phone) gets neither.
        if name.endswith(".html") and name in PAGES:
            html = head_metadata(name, source_text(name, generated))
            if name != "relay.html":
                html = chrome(name, html, stars, up=root_of(name))
                html = addressed(html)
            if not args.test_catalog:
                destination.write_text(html, encoding="utf-8")
                continue
            marker = r'<body\1 data-test-catalog="true"><aside class="preview-banner" role="note">Development testing preview · Unpublished prerelease · Public test fixtures only, not production approvals.</aside>'
            html, marked = re.subn(r'<body( data-at="[a-z]+")?>', marker, html, count=1)
            if not marked:
                raise ValueError(f"Missing preview annotation point: {name}")
            destination.write_text(html, encoding="utf-8")
        elif name in generated:
            destination.write_bytes(generated[name])
        elif name == "style.css":
            destination.write_text(stylesheet(), encoding="utf-8")
        else:
            shutil.copyfile(SOURCE / name, destination)
    for name, path in BORROWED.items():
        (output / name).parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(path, output / name)
    entries = [json.loads((args.approvals.absolute() / plugin / "approval.json").read_text(encoding="utf-8"))["entries"][0] for plugin in approvals]
    for entry in entries:
        page = extension_page(entry, "style.css", pictures(args.approvals.absolute() / entry["name"]), stars)
        document = Document()
        document.feed(page)
        (output / "store").mkdir(parents=True, exist_ok=True)
        (output / "store" / f"{entry['name']}.html").write_text(page, encoding="utf-8")
    (output / "sitemap.xml").write_text(sitemap([entry["name"] for entry in entries], generated), encoding="utf-8")
    (output / "llms.txt").write_text(llms(entries), encoding="utf-8")
    (output / "robots.txt").write_text(f"User-agent: *\nAllow: /\nSitemap: {SITE_URL}/sitemap.xml\n", encoding="utf-8")
    for name in store:
        destination = output / "store-test" / name
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(fixture / name, destination)
    media = {}
    for plugin in approvals:
        (output / "store" / plugin).mkdir(parents=True)
        for name in ("approval.json", "approval.sig"):
            shutil.copyfile(args.approvals.absolute() / plugin / name, output / "store" / plugin / name)
        media[plugin] = pictures(args.approvals.absolute() / plugin)
        if media[plugin]:
            (output / "store" / plugin / "media").mkdir()
            for name in media[plugin]:
                shutil.copyfile(args.approvals.absolute() / plugin / "media" / name, output / "store" / plugin / "media" / name)
    if approvals:
        (output / "store" / "index.json").write_text(json.dumps({"schema": 2, "plugins": approvals, "media": media}) + "\n", encoding="utf-8")
    if application:
        (output / "app").mkdir()
        for name in ("SHA256SUMS", "SHA256SUMS.sig"):
            shutil.copyfile(args.approvals.absolute() / APPLICATION / name, output / "app" / name)
    print(f"Staged {len(FILES) + len(BORROWED) + len(GENERATED)} static files, {len(store)} test store files, {len(approvals)} approvals and {'the' if application else 'no'} application prerelease. No deployment performed.")

if __name__ == "__main__":
    main()
