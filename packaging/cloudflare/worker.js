// The project's one name, peersus.axxa.dev, with Cloudflare in front of it: each page is asked of the project's server
// first, which serves the staged site beside the relay, and Cloudflare's own copy of that stage answers when the server does
// not answer in time or fails. The relay's endpoints always go to the server as they are (its WebSocket included): there is
// no copy of the relay to fall back to.
const WAIT_MS = 3000;
const RELAY_PATHS = new Set(["/relay", "/ping", "/generate_204", "/healthz"]);
// Folders with a page of their own, asked for without the slash.
const FOLDERS = new Set(["/brand", "/docs"]);
const RELEASE_FILES = new Set(["/install.sh", "/app/SHA256SUMS"]);

// A subrequest to the Worker's own name goes to the server behind it, not back through this Worker.
async function fromOrigin(request) {
  if (request.method !== "GET" && request.method !== "HEAD") {
    return null;
  }
  try {
    // The server knows only GET: a link checker that asks with HEAD would be told that no page exists.
    const response = await fetch(new Request(request, { method: "GET" }), {
      redirect: "manual",
      signal: AbortSignal.timeout(WAIT_MS),
    });
    if (response.status >= 500) {
      return null;
    }
    if (request.method === "HEAD") {
      await response.body?.cancel();
      return new Response(null, response);
    }
    return response;
  } catch {
    return null;
  }
}

// The headers the project relay sends with the site (packaging/relay/iroh-relay-*-peersus-site.patch), on every page whichever
// side gave it: with the Worker answering first, Cloudflare applies no `_headers` file of its own.
const HEADERS = {
  "Content-Security-Policy":
    "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self'; " +
    "connect-src 'self' https://raw.githubusercontent.com; frame-src 'self'; frame-ancestors 'self'; form-action 'none'; " +
    "base-uri 'self'; block-all-mixed-content",
  "X-Content-Type-Options": "nosniff",
  "Referrer-Policy": "no-referrer",
  "Cache-Control": "public, max-age=300",
};

function marked(response, source) {
  const copy = new Response(response.body, response);
  for (const [name, value] of Object.entries(HEADERS)) {
    copy.headers.set(name, value);
  }
  copy.headers.set("X-Peersus-Source", source);
  return copy;
}

// The origin serves only literal staged paths. A page asked without its extension (`/install`) or as a folder (`/brand/`)
// is asked of it as the staged file, as Cloudflare's copy resolves it (`html_handling`).
function stagedPath(pathname) {
  if (pathname.endsWith("/")) {
    return pathname === "/" ? pathname : `${pathname}index.html`;
  }
  const name = pathname.slice(pathname.lastIndexOf("/") + 1);
  return name.includes(".") ? pathname : `${pathname}.html`;
}

// The relay's own page keeps its ending, because `/relay` is the relay; the phone inside the home page is not a page.
function oneAddress(pathname) {
  if (pathname === "/" || pathname === "/relay.html" || pathname.startsWith("/demo/")) {
    return pathname;
  }
  const bare = pathname.replace(/\/index\.html$/, "/").replace(/\.html$/, "").replace(/\/+$/, "") || "/";
  return FOLDERS.has(bare) ? `${bare}/` : pathname.endsWith("/") || pathname.endsWith(".html") ? bare : pathname;
}

// A page says that nothing is there; a missing file (a picture, a script) is told in the status alone.
async function lost(url, env) {
  const file = url.pathname.slice(url.pathname.lastIndexOf("/") + 1).includes(".");
  const said = file ? null : await env.ASSETS.fetch(new Request(new URL("/404", url)));
  const answer = new Response(said?.body ?? null, { status: 404, headers: said ? said.headers : {} });
  return marked(answer, "cloudflare");
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (RELAY_PATHS.has(url.pathname)) {
      return fetch(request);
    }
    const page = request.method === "GET" || request.method === "HEAD";
    // The policy can change independently of the relay's startup snapshot.
    if (page && url.pathname === "/llms.txt") {
      return marked(await env.ASSETS.fetch(request), "cloudflare");
    }
    // A page has one address, `/install`. Written with its file's ending, as the site did before, or with a slash too many, it
    // leads there.
    const address = page ? oneAddress(url.pathname) : url.pathname;
    if (address !== url.pathname) {
      url.pathname = address;
      return Response.redirect(url.href, 308);
    }
    if (page && url.pathname === "/404") {
      return lost(url, env);
    }
    const originUrl = new URL(url);
    if (page && !RELEASE_FILES.has(url.pathname)) {
      originUrl.pathname = stagedPath(url.pathname);
    }
    const origin = await fromOrigin(originUrl.href === request.url ? request : new Request(originUrl, request));
    // Older relays skip these two exact paths. Keep release downloads working without hiding other 404s.
    const missing = origin?.status === 404;
    if (origin && !(missing && RELEASE_FILES.has(url.pathname))) {
      return missing && page ? lost(url, env) : marked(origin, "server");
    }
    const copy = await env.ASSETS.fetch(request);
    return copy.status === 404 && page ? lost(url, env) : marked(copy, "cloudflare");
  },
};
