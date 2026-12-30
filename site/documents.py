"""The Docs pages, made from the repository's own `docs/` when the site is built, so that nothing is written twice.

Only the documents named here are published; a link to any other file of the repository leads to it on GitHub. The renderer knows
the Markdown these documents use and nothing more, puts no HTML of theirs into a page, and stops the build at a link to a file
that is not there. `build.py` then checks every address and anchor of the pages like those of the rest of the site.
"""
import html
import posixpath
import re
from pathlib import Path
from urllib.parse import urlsplit

ROOT = Path(__file__).resolve().parent.parent
REPOSITORY_URL = "https://github.com/axxa-dev/Peersus"
SITE_URL = "https://peersus.axxa.dev"
INDEX = "docs/index.html"
# In the order of the list beside them: the file under docs/, its page, its name there, and what it is about.
GROUPS = (
    ("How it works", (
        ("README", "index", "Overview", "What is documented about Peersus, where to start, and which source each page speaks for."),
        ("architecture", "architecture", "Architecture", "Which part of Peersus is responsible for what: the owner, pairing, the network, transfers, extensions and the window."),
        ("nearby-send", "nearby", "Devices nearby", "How Peersus finds devices close to you, what it announces, and what stays off until you turn it on."),
        ("app-update", "updates", "Updates", "How Peersus replaces itself, the key and channel it trusts, and what each platform does."),
        ("privileged-providers", "android-providers", "Android providers", "What Android opens only to its shell, how Athena or Shizuku lend it, and what uses it."),
    )),
    ("Make an extension", (
        ("extension-store", "extension-store", "Extension store", "How an extension is built, submitted, approved, signed and installed."),
        ("api/README", "api", "API reference", "Where each part of the extension contract is described, and what a version promises."),
        ("api/manifests", "manifests", "Manifests", "Every field of an extension's manifest: what it exports, what it needs and what it shows."),
        ("api/service-messages", "services", "Services", "The messages an extension exchanges with Peersus, service by service, with the permission each one needs."),
        ("api/module-abi", "abi", "Module ABI", "How Peersus calls a WebAssembly or native extension, and what the extension may call."),
        ("api/contract-index", "contract", "Contract index", "Every service, method and type of the extension contract in one list."),
    )),
    ("Run and build", (
        ("api/local-control", "control", "Command line", "How a program on the same computer speaks to a running Peersus, and the commands it takes."),
        ("development", "development", "Development", "The toolchain, the builds for each platform, the checks and how a release is made."),
    )),
)
DOCUMENTS = tuple(entry for _, entries in GROUPS for entry in entries)
PLACES = {f"docs/{file}.md": f"docs/{page}.html" for file, page, _, _ in DOCUMENTS}
PAGES = {f"docs/{page}.html": ("/docs/" if page == "index" else f"/docs/{page}", about) for _, page, _, about in DOCUMENTS}

ITEM = re.compile(r"^( *)(?:[-*]|(\d+)\.) +(.*)$")
FENCE = re.compile(r"^( *)```")


def plain(text):
    """The words of one line, without its marks."""
    return re.sub(r"[`*]|\[([^\]]*)\]\([^)]*\)", lambda mark: mark.group(1) or "", text)


def anchors():
    """Names headings as GitHub does, so a link to a heading holds in both places."""
    seen = {}

    def anchor(text):
        name = re.sub(r"[^\w\- ]", "", plain(text).strip().lower()).replace(" ", "-")
        seen[name] = seen.get(name, -1) + 1
        return f"{name}-{seen[name]}" if seen[name] else name
    return anchor


def destination(file, target):
    """Where a link of `file` leads from a page under docs/."""
    if target.startswith("#"):
        return target
    url = urlsplit(target)
    if target.startswith(SITE_URL + "/") or target == SITE_URL:
        # As the file it is, like every link before the build makes addresses of them.
        file_ = url.path if not url.path or url.path.endswith("/") or "." in url.path else url.path + ".html"
        return ".." + (file_ or "/") + (f"#{url.fragment}" if url.fragment else "")
    if url.scheme or url.netloc:
        if url.scheme not in ("https", "mailto"):
            raise ValueError(f"docs/{file}.md links to {target}")
        return target
    path = posixpath.normpath(posixpath.join("docs", posixpath.dirname(file), url.path))
    fragment = f"#{url.fragment}" if url.fragment else ""
    if path in PLACES:
        page = PLACES[path].removeprefix("docs/")
        return ("./" if page == "index.html" else page) + fragment
    if path.startswith("..") or not (ROOT / path).exists():
        raise ValueError(f"docs/{file}.md links to a file that is not there: {target}")
    return f"{REPOSITORY_URL}/{'tree' if (ROOT / path).is_dir() else 'blob'}/main/{path}{fragment}"


def inline(file, text):
    kept = []

    def keep(markup):
        kept.append(markup)
        return f"\0{len(kept) - 1}\0"

    def link(match):
        place = destination(file, match.group(2))
        outside = ' rel="external noopener noreferrer"' if place.startswith("https:") else ""
        # Pages with styles and programs of their own are loaded whole, as from the header (site/build.py).
        whole = " data-document-nav" if urlsplit(place).path in ("../architecture.html", "../brand/") else ""
        return keep(f'<a href="{html.escape(place)}"{outside}{whole}>') + match.group(1) + keep("</a>")
    text = re.sub(r"(`+)(.+?)(?<!`)\1(?!`)", lambda code: keep(f"<code>{html.escape(code.group(2).strip())}</code>"), text)
    text = re.sub(r"\\([\\`*_{}\[\]()#+.!|<>-])", lambda mark: keep(html.escape(mark.group(1))), text)
    text = re.sub(r"\[([^\]]+)\]\(([^()\s]+)\)", link, text)
    text = re.sub(r"<(https://[^>\s]+)>", lambda address: link(re.match(r"(.*)\n(.*)", f"{address.group(1)}\n{address.group(1)}")), text)
    text = html.escape(text, quote=False)
    text = re.sub(r"\*\*(.+?)\*\*", r"<strong>\1</strong>", text)
    text = re.sub(r"(?<![\w*])\*([^*\s](?:[^*]*[^*\s])?)\*(?![\w*])", r"<em>\1</em>", text)
    while "\0" in text:
        text = re.sub(r"\0(\d+)\0", lambda place: kept[int(place.group(1))], text)
    return text


def cells(line):
    return [cell.strip().replace("\\|", "|") for cell in re.split(r"(?<!\\)\|", line.strip().strip("|"))]


def render(file, lines, anchor, sections):
    """The blocks of `lines`, one after the other."""
    made, at = [], 0
    while at < len(lines):
        line = lines[at]
        # A comment of one line; anything else in angle brackets is escaped as words.
        if not line.strip() or (line.strip().startswith("<!--") and line.strip().endswith("-->")):
            at += 1
        elif fence := FENCE.match(line):
            indent, start = len(fence.group(1)), at + 1
            at = next((index for index in range(start, len(lines)) if FENCE.match(lines[index])), None)
            if at is None:
                raise ValueError(f"docs/{file}.md has a code block without an end")
            code = "\n".join(row[indent:] if not row[:indent].strip() else row for row in lines[start:at])
            made.append(f'<pre tabindex="0"><code>{html.escape(code, quote=False)}</code></pre>')
            at += 1
        elif heading := re.match(r"^(#{1,6}) +(.*?)#*$", line):
            level, words = len(heading.group(1)), heading.group(2).strip()
            name = anchor(words)
            if level == 2:
                sections.append((name, plain(words)))
            made.append(f'<h{level} id="{html.escape(name)}">{inline(file, words)}</h{level}>')
            at += 1
        elif line.lstrip().startswith("|") and at + 1 < len(lines) and re.fullmatch(r"\s*\|?[\s:|-]+\|[\s:|-]*", lines[at + 1]):
            head, at = cells(line), at + 2
            rows = []
            while at < len(lines) and lines[at].lstrip().startswith("|"):
                rows.append(cells(lines[at]))
                at += 1
            if any(len(row) != len(head) for row in rows):
                raise ValueError(f"docs/{file}.md has a table with uneven rows, under {head}")
            made.append('<div class="scroll-table" tabindex="0"><table><thead><tr>' + "".join(f"<th>{inline(file, cell)}</th>" for cell in head) + "</tr></thead><tbody>"
                        + "".join("<tr>" + "".join(f"<td>{inline(file, cell)}</td>" for cell in row) + "</tr>" for row in rows) + "</tbody></table></div>")
        elif line.startswith(">"):
            start = at
            while at < len(lines) and lines[at].startswith(">"):
                at += 1
            made.append(f"<blockquote>{render(file, [re.sub('^> ?', '', row) for row in lines[start:at]], anchor, sections)}</blockquote>")
        elif item := ITEM.match(line):
            indent, numbered = len(item.group(1)), item.group(2)
            items = []
            while at < len(lines):
                item = ITEM.match(lines[at])
                if not item or len(item.group(1)) != indent or bool(item.group(2)) != bool(numbered):
                    break
                body, inner = [item.group(3)], len(lines[at]) - len(item.group(3))
                at += 1
                # What belongs to the item: its lines, and after an empty one only what is set in under it.
                while at < len(lines):
                    set_in = len(lines[at]) - len(lines[at].lstrip())
                    if not lines[at].strip():
                        after = next((row for row in lines[at:] if row.strip()), "")
                        if len(after) - len(after.lstrip()) <= indent:
                            break
                        body.append("")
                    elif set_in > indent:
                        body.append(lines[at][min(set_in, inner):])
                    elif ITEM.match(lines[at]) or not body[-1] or re.match(r"[#|>]|```", lines[at]):
                        break
                    else:
                        body.append(lines[at])
                    at += 1
                items.append(render(file, body, anchor, sections))
                following = next((index for index in range(at, len(lines)) if lines[index].strip()), None)
                if following is not None and (next_item := ITEM.match(lines[following])) and len(next_item.group(1)) == indent and bool(next_item.group(2)) == bool(numbered):
                    at = following
            tag = "ol" if numbered else "ul"
            first = f' start="{numbered}"' if numbered and numbered != "1" else ""
            # An item of one paragraph is its words alone.
            words = [re.sub(r"^<p>(.*?)</p>", r"\1", one, count=1, flags=re.S) if one.count("<p>") == 1 else one for one in items]
            made.append(f"<{tag}{first}>" + "".join(f"<li>{one}</li>" for one in words) + f"</{tag}>")
        else:
            start = at
            at += 1
            while at < len(lines) and lines[at].strip() and not (ITEM.match(lines[at]) or FENCE.match(lines[at]) or re.match(r"#{1,6} |>|\||\s*<!--", lines[at])):
                at += 1
            made.append(f"<p>{inline(file, ' '.join(row.strip() for row in lines[start:at]))}</p>")
    return "\n".join(made)


def page(file, name, about):
    sections = []
    words = render(file, (ROOT / f"docs/{file}.md").read_text(encoding="utf-8").split("\n"), anchors(), sections)
    if words.count("<h1") != 1:
        raise ValueError(f"docs/{file}.md has one title")
    e = html.escape
    beside = ""
    for group, entries in GROUPS:
        beside += f"<strong>{e(group)}</strong>"
        for other, place, title, _ in entries:
            here = other == file
            beside += f'<a href="{"./" if place == "index" else place + ".html"}"' + (' aria-current="page"' if here else "") + f">{e(title)}</a>"
    inside = ("" if len(sections) < 3 else '<details class="inside"><summary>On this page</summary><ul>'
              + "".join(f'<li><a href="#{e(anchor)}">{e(title)}</a></li>' for anchor, title in sections) + "</ul></details>")
    words = words.replace("</h1>", "</h1>" + inside, 1)
    title = "Peersus documentation" if file == "README" else f"{name} — Peersus docs"
    return (
        '<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">'
        '<meta name="color-scheme" content="dark"><meta name="referrer" content="no-referrer">'
        "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self'; connect-src 'self'; object-src 'none'; base-uri 'none'; form-action 'none'\">"
        f'<title>{e(title)}</title><link rel="icon" href="../brand/peersus-mark.svg" type="image/svg+xml"><link rel="stylesheet" href="../style.css">'
        '<script src="../tour.js" defer></script><script src="../store.js" defer></script><script src="../downloads.js" defer></script><script src="../app.js" defer></script></head>'
        '<body><a class="skip" href="#main">Skip to content</a><header class="site-header"></header>'
        f'<main class="document docs" id="main"><div class="manual"><aside aria-label="Documents">{beside}</aside><article class="prose">{words}'
        f'<p class="fine">This page is made from <a href="{REPOSITORY_URL}/blob/main/docs/{file}.md" rel="external noopener noreferrer">docs/{file}.md</a>.</p></article></div></main>'
        "<footer></footer></body></html>\n"
    ).encode()


def pages():
    return {f"docs/{place}.html": page(file, name, about) for file, place, name, about in DOCUMENTS}
