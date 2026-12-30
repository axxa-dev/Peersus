#!/usr/bin/env python3
"""Test staged site behavior and the separation of fixture and production catalogs."""
from html.parser import HTMLParser
from pathlib import Path
import json
import os
import posixpath
import re
import runpy
import shutil
import socket
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parent.parent
FIXTURES = ROOT / "crates/peersus-app/tests/fixtures/catalog"
ARCHITECTURE_FILES = {
    "architecture.html", "architecture.css", "architecture.js",
    "architecture/map.json", "architecture/floorplan-MIT.txt",
}
SITE_NAV = ("index.html", "store.html", "install.html", "privacy.html", "architecture.html", "support.html")
DOCUMENTS = runpy.run_path(str(ROOT / "site/documents.py"))
RELAY_SUFFIXES = {".html", ".css", ".js", ".json", ".svg", ".png", ".webp", ".ico", ".txt", ".xml", ".sig", ".ttf"}
POLICY = ("default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self'; "
          "connect-src 'self'; object-src 'none'; base-uri 'none'; form-action 'none'")
PUBLICATION_ORIGIN = "https://raw.githubusercontent.com"
PUBLICATION_URL = PUBLICATION_ORIGIN + "/axxa-dev/Peersus/architecture-map/map.json"


class SiteDocument(HTMLParser):
    def __init__(self, text):
        super().__init__()
        self.policy = None
        self.inline = []
        self.scripts = []
        self.styles = []
        self.header = []
        self.footer = []
        self.canonical = None
        self.region = None
        self.map_source = None
        self.map_source_region = None
        self.headings = []
        self.board_title = None
        self.feed(text)

    def handle_starttag(self, tag, attrs):
        a = dict(attrs)
        if tag in ("header", "footer"):
            self.region = tag
        if tag == "meta" and a.get("http-equiv", "").lower() == "content-security-policy":
            self.policy = a.get("content")
        if tag == "script" and a.get("src"):
            self.scripts.append(a["src"])
        if tag == "link" and a.get("rel") == "stylesheet":
            self.styles.append(a.get("href"))
        if tag == "link" and a.get("rel") == "canonical":
            self.canonical = a.get("href")
        if tag == "style" or tag == "script" and not a.get("src") or "style" in a or any(k.startswith("on") for k in a):
            self.inline.append(tag)
        if a.get("id") == "map-source":
            self.map_source = a
            self.map_source_region = self.region
        if tag == "h1":
            self.headings.append(a.get("class", "").split())
        if a.get("id") == "board-title":
            self.board_title = tag
        if tag == "a" and self.region:
            getattr(self, self.region).append((a.get("href"), a.get("aria-current")))

    def handle_endtag(self, tag):
        if tag == self.region:
            self.region = None


def approval(name, version="0.1.2"):
    """A schema-2 approval of one version, shaped as the store publishes it. The site never checks the signature."""
    return {
        "schema": 2,
        "sequence": 3,
        "entries": [{
            "name": name,
            "version": version,
            "author": "Peersus",
            "link": "https://github.com/axxa-dev/Peersus",
            "description": "A test extension.",
            "artifacts": [{
                "platform": "android",
                "architecture": "aarch64",
                "archive": f"{name}-{version}-android-aarch64.tar.gz",
                "sha256": "0" * 64,
                "size": 1024,
            }],
        }],
    }


class Markers(HTMLParser):
    def __init__(self, text):
        super().__init__()
        self.body = {}
        self.notes = 0
        self.feed(text)

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if tag == "body":
            self.body = attrs
        if tag == "aside" and attrs.get("role") == "note":
            self.notes += 1


class SitePreview(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory(prefix="site-preview-test-")
        self.addCleanup(self.temporary.cleanup)
        self.directory = Path(self.temporary.name)
        self.output = self.directory / "site"

    def build(self, *args):
        return subprocess.run([sys.executable, str(ROOT / "site/build.py"), "--output", str(self.output), *map(str, args)], capture_output=True, text=True, timeout=20)

    def test_fixture_catalog_never_populates_production_store_and_annotates_every_page(self):
        result = self.build("--test-catalog")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertFalse((self.output / "store").exists())
        files = {p.name for p in (self.output / "store-test").iterdir()}
        self.assertEqual(files, {"catalog.json", "catalog.sig", "echo.tar.gz"})
        for name in files:
            self.assertEqual((self.output / "store-test" / name).read_bytes(), (FIXTURES / name).read_bytes())
        for page in self.output.glob("*.html"):
            with self.subTest(page=page.name):
                markers = Markers(page.read_text())
                self.assertEqual(markers.body.get("data-test-catalog"), "true")
                self.assertEqual(markers.notes, 1)

    def test_preview_contains_the_architecture_page_and_csp_compatible_assets(self):
        result = self.build("--test-catalog")
        self.assertEqual(result.returncode, 0, result.stderr)
        files = [p for p in self.output.rglob("*") if p.is_file()]
        paths = {p.relative_to(self.output).as_posix() for p in files}
        self.assertEqual(ARCHITECTURE_FILES - paths, set())
        page = SiteDocument((self.output / "architecture.html").read_text())
        self.assertEqual(page.policy, POLICY.replace("connect-src 'self'", f"connect-src 'self' {PUBLICATION_ORIGIN}"))
        self.assertEqual(page.map_source["data-live"], PUBLICATION_URL)
        self.assertEqual(page.map_source["data-snapshot"], "architecture/map.json")
        self.assertEqual(page.map_source_region, "footer")
        self.assertEqual(page.headings, [["visually-hidden"]])
        self.assertEqual(page.board_title, "h2")
        self.assertEqual(int(page.map_source["data-check-interval"]), 24 * 60 * 60 * 1000)
        self.assertEqual(int(page.map_source["data-retry-interval"]), 60 * 60 * 1000)
        for name in SITE_NAV:
            if name != "architecture.html":
                # Navigation changed; every original document still carries its own original policy.
                original = SiteDocument((ROOT / "site" / name).read_text())
                self.assertEqual(SiteDocument((self.output / name).read_text()).policy, original.policy)
        self.assertEqual(page.inline, [])
        self.assertIn("architecture.js", page.scripts)
        self.assertIn("app.js", page.scripts)
        self.assertEqual(page.styles, ["style.css", "architecture.css"])
        self.assertIn(("architecture/floorplan-MIT.txt", None), page.footer)
        self.assertIn(("fonts/OFL.txt", None), page.footer)
        # The test archive and the public installer are staged for the website, not
        # served by the project relay. Every architecture asset must be relay-readable.
        self.assertEqual({p.relative_to(self.output).as_posix() for p in files if p.suffix not in RELAY_SUFFIXES},
                         {"store-test/echo.tar.gz", "install.sh"})
        self.assertEqual((self.output / "install.sh").read_bytes(), (ROOT / "site/install.sh").read_bytes())
        self.assertLessEqual(len(files) + 1, 512)  # / also occupies a relay route
        self.assertLessEqual(sum(p.stat().st_size for p in files), 32 * 1024 * 1024)
        self.assertTrue(all(len(p.relative_to(self.output).parts) - 1 <= 8 for p in files))
        self.assertFalse(any(p.is_symlink() for p in self.output.rglob("*")))
        graph = json.loads((self.output / "architecture/map.json").read_bytes())
        self.assertEqual(graph["schema"], "peersus/architecture-view@1")
        self.assertRegex(graph["source"]["commit"], r"^[a-f0-9]{40}$")
        self.assertRegex(graph["source"]["date"], r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$")
        self.assertEqual([ref for ref, _ in graph["peersus"]["views"]],
                         ["root", "n:code", "n:extensions", "n:send", "n:delivery"])
        self.assertEqual({f["id"] for f in graph["flows"]},
                         {"send", "control-visit", "extension-install", "pairing"})

    def test_architecture_navigation_is_shared_by_site_pages(self):
        result = self.build("--approvals", self.approvals({"test": approval("test")}))
        self.assertEqual(result.returncode, 0, result.stderr)
        for name in (*SITE_NAV, "store/test.html"):
            with self.subTest(page=name):
                page = SiteDocument((self.output / name).read_text())
                architecture_href = posixpath.relpath("architecture", posixpath.dirname(name) or ".")
                link = (architecture_href, "page" if name == "architecture.html" else None)
                self.assertEqual([a for a in page.header if a[0] == architecture_href], [link])
                self.assertEqual([a for a in page.footer if a[0] == architecture_href], [link])
        architecture = SiteDocument((self.output / "architecture.html").read_text())
        self.assertEqual(architecture.canonical, "https://peersus.axxa.dev/architecture")
        self.assertIn(f"<loc>{architecture.canonical}</loc>", (self.output / "sitemap.xml").read_text())
        self.assertIn(f"]({architecture.canonical})", (self.output / "llms.txt").read_text())

    def test_docs_are_made_from_the_repository_and_lead_to_the_map_and_back(self):
        result = self.build("--approvals", self.approvals({"test": approval("test")}))
        self.assertEqual(result.returncode, 0, result.stderr)
        for name, (address, _) in DOCUMENTS["PAGES"].items():
            with self.subTest(page=name):
                page = SiteDocument((self.output / name).read_text())
                self.assertEqual((page.policy, page.inline), (POLICY, []))
                self.assertEqual(page.canonical, DOCUMENTS["SITE_URL"] + address)
                # One entry of the menu, marked on every document.
                self.assertEqual([a for a in page.header if a[1]], [("../docs/", "page")])
                self.assertIn(f"<loc>{page.canonical}</loc>", (self.output / "sitemap.xml").read_text())
        self.assertIn(("docs/", None), SiteDocument((self.output / "index.html").read_text()).header)
        self.assertIn('href="docs/architecture"', (self.output / "architecture.html").read_text())
        self.assertIn('href="../architecture"', (self.output / "docs/architecture.html").read_text())
        # Logs, plans and assessments stay in the repository.
        text = "".join(path.read_text() for path in (self.output / "docs").iterdir())
        self.assertIn("/blob/main/docs/engineering-log.md", text)
        self.assertEqual({path.name for path in (self.output / "docs").iterdir()}, {name.removeprefix("docs/") for name in DOCUMENTS["PAGES"]})

    def test_a_document_is_words_and_never_markup_of_its_own(self):
        render, anchors = DOCUMENTS["render"], DOCUMENTS["anchors"]
        def made(text):
            return render("README", text.split("\n"), anchors(), [])
        self.assertEqual(made("a <script>x</script> & `<b>` **c**"), "<p>a &lt;script&gt;x&lt;/script&gt; &amp; <code>&lt;b&gt;</code> <strong>c</strong></p>")
        self.assertEqual(made("```sh\n<i> **a**\n```"), '<pre tabindex="0"><code>&lt;i&gt; **a**</code></pre>')
        self.assertEqual(made("- a\n  b\n  - c\n- d"), "<ul><li>a b\n<ul><li>c</li></ul></li><li>d</li></ul>")
        self.assertEqual(made("1. a\n\n2. b\n\nc"), "<ol><li>a</li><li>b</li></ol>\n<p>c</p>")
        self.assertEqual(made("## A `b` c\n## A b c"), '<h2 id="a-b-c">A <code>b</code> c</h2>\n<h2 id="a-b-c-1">A b c</h2>')
        self.assertEqual(made("| a | b |\n|---|---|\n| `x\\|y` | [z](architecture.md#networking) |").count("<td>"), 2)
        for refused in ("[a](javascript:alert(1))", "[a](nowhere.md)", "[a](../../etc/passwd)", "[a](http://example.org/)", "```\nopen", "| a | b |\n|---|---|\n| c |"):
            with self.subTest(text=refused):
                try:
                    self.assertNotIn("<a ", made(refused))
                except ValueError:
                    pass

    def test_published_architecture_contains_only_public_structural_data(self):
        result = self.build()
        self.assertEqual(result.returncode, 0, result.stderr)
        tracked = set(subprocess.check_output(["git", "ls-files", "-z"], cwd=ROOT).decode().split("\0"))
        # The handful of approved extension evidence paths are structural only.
        extension_evidence = {
            f"plugins/peersus-{slug}/wasm/plugin.json"
            for slug in ("clipboard", "control", "location", "monitor", "test", "upload")
        } | {"plugins/peersus-control/wasm/src/remote.rs"}
        personal = {os.environ.get("USER", ""), os.environ.get("LOGNAME", ""), socket.gethostname()}
        personal -= {"", "root", "runner", "test"}
        local_text = re.compile(
            r"\b(?:file|ssh|sftp|ws|wss)://|(?:(?<![\w\\:])[a-z]:[\\/](?=[a-z0-9\\])|/(?:Users|home|root|var|tmp|etc|run|mnt|Volumes)/)"
            r"|\b(?:\d{1,3}\.){3}\d{1,3}\b|\[(?:[0-9a-f]{0,4}:){2,}[0-9a-f:]*\]"
            r"|\b[\w.+-]+@[\w.-]+\.[a-z]{2,}\b|\b(?:localhost|[\w-]+\.(?:local|lan|internal))(?::\d+)?\b"
            r"|\badb-[a-z0-9-]+\b", re.I)
        for name in sorted(ARCHITECTURE_FILES):
            with self.subTest(asset=name):
                text = (self.output / name).read_text()
                if name == "architecture.html":
                    # The normal chrome and the single configured publisher have fixed public addresses.
                    text = text.replace("https://peersus.axxa.dev/architecture", "")
                    text = text.replace("https://peersus.axxa.dev/brand/peersus-social.png", "")
                    text = text.replace("https://github.com/axxa-dev/Peersus", "")
                    text = text.replace(PUBLICATION_URL, "").replace(PUBLICATION_ORIGIN, "")
                self.assertFalse(local_text.search(text), "private address, path, email or serial")
                self.assertFalse(re.search(r"https?://", text, re.I), "unexpected public URL")
                self.assertFalse(any(re.search(r"(?<![\w-])" + re.escape(value) + r"(?![\w-])", text, re.I)
                                     for value in personal), "local user or machine name")
        graph = json.loads((self.output / "architecture/map.json").read_bytes())
        refs = set()
        for n in graph["nodes"]:
            refs.add(n["source"]["path"])
            if n.get("doc"):
                refs.add(n["doc"]["path"])
        refs.update(v["source"]["path"] for v in graph["peersus"]["violations"])
        self.assertEqual(refs - tracked - extension_evidence, set())
        for ref in refs:
            self.assertTrue(all(part not in ("", ".", "..") for part in ref.split("/")))
            self.assertNotIn("\\", ref)

    def test_empty_preview_contains_no_test_or_production_catalog(self):
        result = self.build()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertFalse((self.output / "store").exists())
        self.assertFalse((self.output / "store-test").exists())
        self.assertNotIn("data-test-catalog", Markers((self.output / "index.html").read_text()).body)

    def approvals(self, documents):
        directory = self.directory / "approvals"
        directory.mkdir()
        for folder, document in documents.items():
            (directory / folder).mkdir()
            (directory / folder / "approval.json").write_text(json.dumps(document))
            (directory / folder / "approval.sig").write_bytes(bytes(64))
        return directory

    def test_approvals_are_staged_under_store_with_their_index(self):
        directory = self.approvals({"test": approval("test"), "echo": approval("echo", "1.0.0")})
        result = self.build("--approvals", directory)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertFalse((self.output / "store-test").exists())
        index = json.loads((self.output / "store/index.json").read_text())
        self.assertEqual(index, {"schema": 2, "plugins": ["echo", "test"], "media": {"echo": [], "test": []}})
        for plugin in ("echo", "test"):
            for name in ("approval.json", "approval.sig"):
                self.assertEqual((self.output / "store" / plugin / name).read_bytes(), (directory / plugin / name).read_bytes())
        self.assertNotIn("data-test-catalog", Markers((self.output / "store.html").read_text()).body)

    def test_approval_of_another_extension_than_its_folder_is_rejected_before_output_is_created(self):
        self.assertNotEqual(self.build("--approvals", self.approvals({"test": approval("echo")})).returncode, 0)
        self.assertFalse(self.output.exists())

    def test_approval_with_a_short_signature_or_an_extra_file_is_rejected(self):
        directory = self.approvals({"test": approval("test")})
        (directory / "test" / "approval.sig").write_bytes(bytes(63))
        self.assertNotEqual(self.build("--approvals", directory).returncode, 0)
        (directory / "test" / "approval.sig").write_bytes(bytes(64))
        (directory / "test" / "notes.txt").write_text("extra")
        self.assertNotEqual(self.build("--approvals", directory).returncode, 0)
        self.assertFalse(self.output.exists())

    def application(self, directory, name="peersus-0.1.0-dev.14-android-aarch64.apk", extra=""):
        (directory / "_app").mkdir()
        (directory / "_app" / "SHA256SUMS").write_text(f"{'a' * 64}  {name}\n{extra}")
        (directory / "_app" / "SHA256SUMS.sig").write_bytes(bytes(64))

    def test_the_application_release_list_is_staged_under_app_beside_the_store(self):
        directory = self.approvals({"test": approval("test")})
        self.application(directory, extra=f"{'b' * 64}  peersus-0.1.0-dev.14-android-aarch64-debug.apk\n")
        result = self.build("--approvals", directory)
        self.assertEqual(result.returncode, 0, result.stderr)
        for name in ("SHA256SUMS", "SHA256SUMS.sig"):
            self.assertEqual((self.output / "app" / name).read_bytes(), (directory / "_app" / name).read_bytes())
        self.assertEqual(json.loads((self.output / "store/index.json").read_text())["plugins"], ["test"])

    def test_an_application_list_the_application_would_refuse_is_rejected(self):
        stem = "peersus-0.1.0-dev.14-linux-x86_64"
        for index, change in enumerate((
                {"name": "peersus-0.1.0-dev.14-android-aarch64.exe"},
                {"name": "../peersus-0.1.0-dev.14-android-aarch64.apk"},
                {"name": "peersus-0.1.0-dev.014-android-aarch64.apk"},
                {"extra": f"{'b' * 64}  peersus-0.1.0-dev.15-linux-x86_64.tar.gz\n"},
                {"extra": f"{'b' * 64}  {stem}/peersus\n"},
        )):
            with self.subTest(change=change):
                directory = self.directory / f"case-{index}"
                directory.mkdir()
                self.application(directory, **change)
                self.assertNotEqual(self.build("--approvals", directory).returncode, 0)
                self.assertFalse(self.output.exists())

    def test_every_page_and_extension_is_described_for_search_engines_and_llms(self):
        hostile = approval("test")
        hostile["entries"][0]["description"] = 'Says <script>alert("x")</script> & more.'
        result = self.build("--approvals", self.approvals({"test": hostile}))
        self.assertEqual(result.returncode, 0, result.stderr)
        page = (self.output / "store/test.html").read_text()
        self.assertNotIn("<script>alert", page)
        self.assertIn("&lt;script&gt;alert", page)
        self.assertIn('<link rel="canonical" href="https://peersus.axxa.dev/store/test">', page)
        self.assertIn('href="peersus://store/test"', page)
        sitemap = (self.output / "sitemap.xml").read_text()
        for path in ("/", "/store", "/install", "/privacy", "/store/test"):
            self.assertIn(f"<loc>https://peersus.axxa.dev{path}</loc>", sitemap)
        # The relay page says noindex in its own robots tag: a sitemap that listed it would ask for what the page refuses.
        self.assertNotIn("/relay.html", sitemap)
        self.assertIn("(https://peersus.axxa.dev/store/test)", (self.output / "llms.txt").read_text())
        self.assertIn("Sitemap: https://peersus.axxa.dev/sitemap.xml", (self.output / "robots.txt").read_text())
        for name in ("index.html", "store.html", "install.html", "privacy.html", "relay.html"):
            with self.subTest(page=name):
                html = (self.output / name).read_text()
                self.assertEqual(html.count('<link rel="canonical"'), 1)
                self.assertEqual(html.count('name="description"'), 1)

    def test_pictures_are_staged_icon_first_and_a_disguised_or_unknown_file_is_refused(self):
        png = b"\x89PNG\r\n\x1a\n" + bytes(32)
        webp = b"RIFF" + bytes(4) + b"WEBP" + bytes(16)
        directory = self.approvals({"test": approval("test")})
        media = directory / "test" / "media"
        media.mkdir()
        (media / "screenshot-2.webp").write_bytes(webp)
        (media / "screenshot-1.png").write_bytes(png)
        (media / "icon.png").write_bytes(png)
        result = self.build("--approvals", directory)
        self.assertEqual(result.returncode, 0, result.stderr)
        index = json.loads((self.output / "store/index.json").read_text())
        self.assertEqual(index["media"]["test"], ["icon.png", "screenshot-1.png", "screenshot-2.webp"])
        self.assertEqual((self.output / "store/test/media/icon.png").read_bytes(), png)
        for name, body in (("screenshot-3.png", webp), ("screenshot-9.png", png), ("banner.png", png)):
            with self.subTest(name=name):
                trial = self.directory / f"trial-{name}"
                shutil.copytree(directory, trial)
                (trial / "test" / "media" / name).write_bytes(body)
                output = self.directory / f"out-{name}"
                refused = subprocess.run([sys.executable, str(ROOT / "site/build.py"), "--output", str(output), "--approvals", str(trial)], capture_output=True, text=True, timeout=20)
                self.assertNotEqual(refused.returncode, 0)
                self.assertFalse(output.exists())

    def test_test_catalog_and_approvals_cannot_be_combined(self):
        self.assertEqual(self.build("--test-catalog", "--approvals", self.approvals({})).returncode, 2)
        self.assertFalse(self.output.exists())

    def test_existing_output_is_not_overwritten(self):
        self.output.mkdir()
        sentinel = self.output / "keep"
        sentinel.write_bytes(b"existing work")
        self.assertNotEqual(self.build("--test-catalog").returncode, 0)
        self.assertEqual(sentinel.read_bytes(), b"existing work")
        self.assertEqual(list(self.output.iterdir()), [sentinel])

    def test_the_phone_shows_the_applications_signs_and_moves_them_the_same_way(self):
        build = runpy.run_path(str(ROOT / "site/build.py"))
        table = ('/// As in `sign("one", ..)`.\nconst LID: &str = "M2 13Z";\nconst WIDE: f32 = 1.8;\n'
                 '    sign("one", &[cut(Line, LID), ring(Mark, 8.4, 12., 6.2).wide(2.3), dot(Seal, 5., 6., 2.)'
                 '.goes(3., -1.).turns(90., 12., 12.).from((0.5, 1.), (5., 6.)).seen(0.2, 1.)]),\n')
        layers = build["signs"](table)["one"]
        self.assertEqual(
            build["sign_picture"]("one", layers),
            '<svg class="sign" data-sign="one" viewBox="0 0 24 24" aria-hidden="true">'
            '<path d="M2 13Z" fill="var(--sign-line)" fill-rule="evenodd"/>'
            '<circle cx="8.4" cy="12" r="6.2" fill="none" stroke="var(--sign-mark)" stroke-width="2.3" stroke-miterlimit="8"/>'
            '<circle cx="5" cy="6" r="2" fill="var(--sign-seal)" fill-rule="evenodd"/></svg>')
        # The order `Layer::svg` has: it goes, turns, then grows from where it stays.
        self.assertEqual(
            build["sign_motion"]("one", layers),
            "[data-sign=one]>:nth-child(3){transform:translate(calc(3px*var(--open)),calc(-1px*var(--open))) "
            "translate(12px,12px) rotate(calc(90deg*var(--open))) translate(-12px,-12px) "
            "translate(5px,6px) scale(calc(0.5 + 0.5*var(--open)),calc(1 + 0*var(--open))) translate(-5px,-6px);"
            "opacity:calc(0.2 + 0.8*var(--open))}\n")
        with self.assertRaisesRegex(ValueError, "cannot read: one"):
            build["signs"](table.replace(".goes(", ".jumps("))
        for wrapped in ('    sign(\n        "two",\n        &[cut(Line, LID)],\n    ),\n', '    sign("two",\n        &[cut(Line, LID)]),\n'):
            with self.assertRaisesRegex(ValueError, "line of its own"):
                build["signs"](table + wrapped)
        page, style = (body.decode() for body in build["phone_model"]().values())
        self.assertNotRegex(page, r"<svg[^>]*></svg>")
        shown = set(re.findall(r'data-sign="([a-z-]+)"', page))
        self.assertLessEqual(set(re.findall(r"\[data-sign=([a-z-]+)\]", style)), shown)

    def test_cloudflare_worker_sends_the_relays_policy(self):
        # The Worker answers for the server when it is down; a policy that drifted from the relay's would weaken that copy.
        # The patch of the relay version the application uses, as packaging/relay/build.sh picks it.
        version = re.search(r'^name = "iroh-relay"\nversion = "([^"]+)"', (ROOT / "Cargo.lock").read_text(), re.M)[1]
        patch = (ROOT / f"packaging/relay/iroh-relay-{version}-peersus-site.patch").read_text()
        relay = re.search(r'^\+\s*"(default-src[^"]*)"', patch, re.M)[1]
        worker = (ROOT / "packaging/cloudflare/worker.js").read_text()
        value = re.search(r'"Content-Security-Policy":\s*((?:"[^"]*"\s*\+?\s*)+),', worker)[1]
        self.assertEqual("".join(re.findall(r'"([^"]*)"', value)), relay)

    @unittest.skipUnless(shutil.which("node"), "node runs the Worker")
    def test_cloudflare_worker_answers_head_as_get_and_folders_without_a_slash(self):
        # The relay behind it answers only GET, so a link checker's HEAD was told that no page of the site exists.
        module = self.directory / "worker.mjs"
        shutil.copyfile(ROOT / "packaging/cloudflare/worker.js", module)
        script = """
            const worker = (await import(process.argv[1])).default;
            let down = false;
            globalThis.fetch = async ({ method, url }) => down ? new Response("", { status: 503 })
              : new Response("page", { status: method === "GET" && !url.endsWith("/nothing.html") ? 200 : 404 });
            const env = { ASSETS: { fetch: async ({ url }) => new Response(url.endsWith("/404") ? "lost" : "copy") } };
            const ask = async (method, path) => {
              const answer = await worker.fetch(new Request("https://x.test" + path, { method }), env);
              return [answer.status, answer.headers.get("location") ?? await answer.text()];
            };
            const seen = [await ask("HEAD", "/"), await ask("HEAD", "/docs/api"), await ask("GET", "/docs/"),
              await ask("GET", "/nothing"), await ask("GET", "/docs"), await ask("GET", "/brand"),
              await ask("GET", "/install/"), await ask("GET", "/docs/api/"), await ask("GET", "//else.test/"),
              await ask("GET", "/install.html?a=1"), await ask("GET", "/index.html"), await ask("GET", "/docs/index.html"),
              await ask("GET", "/relay.html"), await ask("GET", "/demo/phone.html"), await ask("GET", "/install.sh")];
            down = true;
            seen.push(await ask("GET", "/docs/"));
            console.log(JSON.stringify(seen));
        """
        result = subprocess.run(["node", "--input-type=module", "-e", script, module.as_uri()], capture_output=True, text=True, timeout=20)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout), [[200, ""], [200, ""], [200, "page"], [404, "lost"], [308, "https://x.test/docs/"],
                                                     [308, "https://x.test/brand/"], [308, "https://x.test/install"], [308, "https://x.test/docs/api"],
                                                     [308, "https://x.test//else.test"], [308, "https://x.test/install?a=1"], [308, "https://x.test/"],
                                                     [308, "https://x.test/docs/"], [200, "page"], [200, "page"], [200, "page"], [200, "copy"]])

    def test_a_page_has_one_address_and_every_link_uses_it(self):
        result = self.build("--approvals", self.approvals({"test": approval("test")}))
        self.assertEqual(result.returncode, 0, result.stderr)
        for path in self.output.rglob("*.html"):
            name = path.relative_to(self.output).as_posix()
            if name == "relay.html" or name.startswith("demo/"):
                continue
            with self.subTest(page=name):
                for link in re.findall(r'<a\b[^>]*?\shref="([^"]*)"', path.read_text()):
                    if ":" in link:
                        continue
                    link = link.removeprefix("/") if name == "404.html" else link
                    self.assertNotIn(".html", link)
                    # What the Worker does with an address leads to a staged file.
                    file = posixpath.normpath(posixpath.join(posixpath.dirname(name), link.split("#")[0])) if link.split("#")[0] else name if name != "404.html" or link else "index.html"
                    staged = self.output / file
                    self.assertTrue(staged.with_name(staged.name + ".html").is_file() or (staged / "index.html").is_file() or staged.is_file(), link)
        self.assertNotIn(".html</loc>", (self.output / "sitemap.xml").read_text())


if __name__ == "__main__":
    unittest.main()
