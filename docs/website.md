# Website

`site/` is a static, dependency-free website. Its build is separate from desktop binaries, Android packages, extension signing and publication. All local commands below stage or validate files; they do not deploy them.

## Stage a preview

For a completely local development sample, run `./website.sh` from the checkout. It stages a fresh directory under `target/site-preview/` and serves only on loopback, using an automatically selected port printed by the server. Ctrl-C stops it. No external hosting or build dependencies beyond Python are required. `./website.sh --empty-store` exercises the unpublished empty-store state instead.

The default helper uses `--test-catalog`. This marks every page as an unpublished development preview and places the existing public signed Echo fixtures under **`store-test/`**, never the production **`store/`** path. The website labels them as test fixtures and does not represent them as maintainer production approvals. For real isolated application install/remove testing, use `./store-demo.sh`; a web preview cannot enable the normal application's trust key.

The same test preview can be staged without starting a server:

```sh
python3 site/build.py --output /path/to/new-preview --test-catalog
```

For the local empty-store stage, omit `--test-catalog`:

```sh
python3 site/build.py --output /path/to/new-preview
```

Choose a nonexistent directory outside `site/`. The builder refuses to overwrite output. It validates the allowlisted files, internal links/fragments, basic HTML metadata, resource policy and consented supporter entries before copying anything. Serve the result through a local HTTP server for browser inspection; opening HTML through `file:` is not equivalent because JSON fetches depend on an HTTP origin.

For a stage with real release inputs, run `./website.sh --stage-live NEW_DIRECTORY`. It makes anonymous read-only GitHub requests for the inputs and writes one fresh stage for the relay and Cloudflare. Unlike the local fixture preview it needs network access; it starts no server and never deploys.

Check wide and narrow layouts, the menu of a narrow screen, keyboard navigation, Pause, reduced-motion behavior, readable text and the empty/unavailable catalog states. Static validation cannot establish that the page looks correct.

## One site, no reloads for ordinary pages

The pages are Home (`index.html`), Store (`store.html` and one `store/<id>.html` per approved extension), Install (`install.html`), Security & privacy (`privacy.html`), Architecture (`architecture.html`), Docs (`docs/` and one `docs/<name>.html` per document), Brand (`brand/`) and Support (`support.html`). A page is a staged file `name.html` with the one address `/name` (a folder's page is `/docs/`, `/brand/`): the build writes every link, canonical address and sitemap entry that way, and the Worker leads `/name.html` and `/name/` to it, so addresses given out before still work. `relay.html` is the relay's own page, served by the relay alone (`noindex`).

Every page but the relay's has one header slot (`<header class="site-header"></header>`) and one footer slot (`<footer></footer>`); `build.py` fills both from `chrome()`, so the navigation, the GitHub link and the footer are written once. The body gets `data-at`, the page's own name, which the shared style asks for. Ordinary pages load the shared stylesheet and scripts (`tour.js`, `store.js`, `downloads.js`, then `app.js`). Staging generates Architecture's viewer assets and a bundled `architecture/map.json`; the page can refresh the snapshot from the `architecture-map` publication branch. Brand stages the artwork, a downloadable Brand Studio V5 and its project JSON. The relay's page has its own stylesheet and no script.

`app.js` changes ordinary pages in place: it fetches the page, swaps its main part, header, footer, title and description, and pushes its address; Back and Forward use the same swap. If the fetch fails or the response lacks the expected page structure, it falls back to a normal document load. Navigation into and out of Architecture and Brand loads a full document on purpose: Architecture allows the map fetch, while Brand disallows network connections from the page. External links and downloads are not swapped. Each shared page script gives `window.peersusPages` one function, run on every page shown with an `AbortSignal` that ends its document listeners and timers when the next page comes; it does nothing where its elements are absent. Each page is still a whole document, for search engines, readers without JavaScript and links opened directly.

## Pictures of the application

The home page phone is `site/demo/phone.html`, an interactive model with made-up devices and data. Its own frame isolates its styles and script. `tour.js` uses same-origin `postMessage` to request a screen and learn when a visitor takes control; the tour pauses after a visitor's choice. Its pictures are the application's signs: a place in the page is an empty `<svg data-sign="NAME"></svg>`, and `site/build.py` puts the layers of `crates/peersus-ui/src/signs.rs` in it and what they do as the sign opens into the style, so a sign is changed in one file. A sign that file writes in a way the build cannot read stops the build.

The desktop picture on Install comes from Peersus itself. `python3 scripts/site-shots.py` runs the `demo_shots` example with `--features demo` and `--site`, then encodes the PNGs as `site/shots/*.webp` with `cwebp`. Xen renders the dark synthetic fixture on the CPU at twice the logical resolution, advancing virtual time past the update toast. This produces desktop Send, five phone views (Send, Receive, Peers, Transfers and Store) and the three pictures of the Android listing (`fastlane/metadata/android/en-US/images/phoneScreenshots`: Send, Peers and Themes), which are not twice as high as they are wide or higher. The interactive home page does not use the phone captures. No desktop display or connected phone is required.

The home page shows what only Peersus does instead of a generic download page: the application itself in the page, consent before anything lands, and pairing by a number both people read, drawn as the two screens show it (the same three numbers, turned on one side; `core::pairing`). What can go wrong is on it in full, never folded away. Other file-sharing projects are named only on the Related tools line of the marketing plan, never imitated in copy or layout.

## The look

The site is dark only and shares its frame with the maintainer's other projects: `site/kit/base.css` is a copy of the common style (header, first picture, chapters, steps, questions, footer), changed at its origin and never here. `site/style.css` gives that frame its colours and draws what only this site has. `build.py` puts the two together (`stylesheet()`) and stages them as one `style.css`; the offline architecture map carries the same text.

The first picture is made of layers in `site/art/`: the sparks, the swallows, the courier, and one swallow ahead of the others, joined to the seal on his chest by a thread. Each is placed by its numbers on a board of 2032 by 1152, written in `style.css`, so the picture keeps its shape at every width. It moves by its style alone; `app.js` only says when it may: it stands still after Pause, in a hidden tab, scrolled out of sight, or when the reader asks for less motion. On a narrow screen the courier is above and the words are below him.

The headings are set in Fraunces (SIL OFL 1.1), one weight with only the characters needed, as `site/fonts/Fraunces.ttf` with its licence beside it. It is a TTF because the relay serves that kind of file. Everything else uses the reader's system font. The phone in the page keeps the application's own typeface, Quicksand, staged with its licence from `crates/peersus-ui/assets/fonts/`. The footer links both licences.

## Search engines and LLMs

Every staged page gets its canonical address, a description, Open Graph and card tags (`head_metadata`); the home page and every extension page carry JSON-LD. `sitemap.xml` lists every page that may be indexed (a page whose robots tag says `noindex` stays out) and every extension page; `robots.txt` names it; `llms.txt` describes the site, its pages, each approved extension and the source.

## The Docs pages

Docs is made from this repository's `docs/` when the site is built (`site/documents.py`), so no text is written twice. `GROUPS` there names the documents that are published, their order and their descriptions; logs, plans and assessments are not among them, and a link to one leads to GitHub. The renderer knows the Markdown these documents use, escapes everything else, and stops the build at a link to a file or heading that is not there. Architecture and Docs are two pages on purpose: the map needs the whole width, the text needs its list beside it, and each leads to the other.

## Include the store's approvals and the prerelease

```sh
python3 scripts/fetch-store-approvals.py --out /path/to/approvals
python3 site/build.py --output /path/to/new-preview --approvals /path/to/approvals
```

`fetch-store-approvals.py` makes read-only, anonymous GitHub requests: for each extension source on the `extensions` branch, the signed approval of the version it names (`<id>/approval.json`, `approval.sig`) and any pictures in its source `store/` directory (collected as `<id>/media/`); the newest `dev` release's signed list (`_app/SHA256SUMS`, `SHA256SUMS.sig`), not the `pre` tester channel; and the repository's star count (`_repository.json`), so the header can show it without the visitor's browser asking GitHub. `build.py` checks the inputs' shape, stages approvals and media under `store/<id>/` and the release list under `app/`, and builds `store/<id>.html`; without `_repository.json` the header links to GitHub without a count.

**The builder does not cryptographically verify any signature.** It has no verification key. The first-install script and application independently verify the relevant signature and artifact digests before installation or update. The website's lists are display-only and cannot approve an extension.

## Where the site is served

The project's delivery configuration serves the site alongside the relay, from a staged folder: the stock
`iroh-relay` with one patch that reads the folder named by `PEERSUS_SITE_DIR` at start. Building that relay, trying it
locally and updating the server are in [packaging/relay/README.md](../packaging/relay/README.md). The relay serves only
known kinds of file (the site's HTML, CSS, scripts, JSON, pictures, typeface, `.txt`, `.xml` and `.sig`) under its own
Content-Security-Policy. GitHub Pages is not used. Staging never deploys; deploying is a separate, explicitly authorized
step, `scripts/deploy-site.py`, which gives the same stage to the server and then to Cloudflare and checks both.

The Cloudflare configuration puts a Worker in front of that origin: it asks the relay for each page and answers from
Cloudflare's copy of the same stage when the origin does not answer within three seconds or fails, with the relay's
response headers either way. The relay's endpoints have zone routes without a Worker, so they reach the relay through
Cloudflare's proxy as they are. See [packaging/cloudflare/README.md](../packaging/cloudflare/README.md) for the delivery
configuration; staging does not establish what is live.

## Store activation checklist

1. If establishing or rotating the maintainer trust key, create and protect the signing seed through an approved procedure; never commit it.
2. Verify that the intended application build carries the matching public verification key. This tree already compiles the maintainer's development key for versioned extension approvals; choosing a final-release key is separate.
3. Review and approve the exact extension artifact digests through the protected workflow (`extension-approve.yml`); it signs one approval record per plugin version.
4. Publish the release `extension/<id>/v<version>` with its archives, `approval.json`, `approval.sig` and `review.json`, as a separate authorized action.
5. Gather the approvals (`fetch-store-approvals.py`) and stage the website with them (`build.py --approvals`).
6. Review the staged site, then obtain separate authorization before deploying it.
7. Verify the deployed approval bytes and that the download links reach the release archives, then use a matching application build to refresh and install a test extension.

A build without a trust key refuses Store operations. The website can stage an empty catalog regardless of the application's key; that stage does not activate the app's Store. Do not use fabricated packages, a throwaway trust key or an unsigned fallback to hide missing approvals. See [the extension-store contract](extension-store.md) for the verification and platform limits.
