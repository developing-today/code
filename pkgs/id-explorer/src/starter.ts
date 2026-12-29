import { relayHosts } from "../player/club/iroh-relays.mjs";

import { hasOverride, withTarget } from "../community/target.mjs";
import { appPath } from "../community/recents.mjs";
import { bundled } from "./bundled.mjs";

const launches = new Set(bundled.map((app) => app.launch));

// This route runs only after the Worker's Access checks. Send no
// assertion, cookies, or query string to the static asset binding.
export async function starterResponse(request: Request, assets: Fetcher): Promise<Response> {
  if (request.method !== "GET" && request.method !== "HEAD") {
    return new Response("Method not allowed", { status: 405, headers: { Allow: "GET, HEAD" } });
  }
  const url = new URL(request.url);
  if (["/favicon.ico", "/try/super/favicon.ico", "/try/player/favicon.ico"].includes(url.pathname)) {
    return new Response(null, {
      status: 204,
      headers: {
        "cache-control": "public, max-age=86400",
        "referrer-policy": "no-referrer",
        "x-content-type-options": "nosniff",
      },
    });
  }

  if (url.pathname === "/try/super/index.html" || url.pathname === "/try/player/index.html") {
    url.pathname = url.pathname.slice(0, -"index.html".length);
    return Response.redirect(url, 308);
  }
  if (
    [
      "/try",
      "/try/live",
      "/try/sprites",
      "/try/reach",
      "/try/haven",
      "/try/crew",
      "/try/signal",
      "/try/flight",
      "/try/peers",
      "/try/super",
      "/try/store",
      "/try/pages",
      "/try/community",
      "/try/graph",
      "/try/player",
      "/try/tables",
      "/try/realms",
      "/try/platforms",
      "/try/system",
      "/try/warehouse-sim",
    ].includes(url.pathname) ||
    /^\/try\/system\/[a-z0-9-]+(?:\/cart\/[a-z0-9-]+)?$/.test(url.pathname)
  ) {
    url.pathname += "/";
    return Response.redirect(url, 308);
  }
  const app = appPath(url);
  const recordable = app && (!/^\/try\/(player|services|platforms)\//.test(app) || launches.has(app));
  url.search = "";
  const store = url.pathname.startsWith("/try/store/");
  const superPage = url.pathname === "/try/super/" || url.pathname === "/try/super/index.html";
  const embedded =
    [
      "/try/",
      "/try/super/",
      "/try/live/",
      "/try/live/races/",
      "/try/live/races/index.html",
      "/try/sprites/",
      "/try/reach/",
      "/try/haven/",
      "/try/crew/",
      "/try/signal/",
      "/try/peers/",
      "/try/flight/",
      "/try/graph/",
      "/try/pages/",
      "/try/community/",
      "/try/player/",
      "/try/player/replays/",
      "/try/tables/",
      "/try/realms/",
      "/try/warehouse-sim/",
    ].includes(url.pathname) ||
    [
      "/try/flight/recordings/",
      "/try/realms/expedition",
      "/try/realms/expedition.html",
      "/try/realms/hollow",
      "/try/realms/hollow.html",
    ].includes(url.pathname) ||
    url.pathname.startsWith("/try/services/") ||
    url.pathname.startsWith("/try/platforms/") ||
    url.pathname.startsWith("/try/system/");
  const assetUrl = new URL(url);
  if (/^\/try\/system\/[a-z0-9-]+(?:\/cart\/[a-z0-9-]+)?\/$/.test(assetUrl.pathname)) {
    assetUrl.pathname = "/try/system/index.html";
  }
  const result = await assets.fetch(new Request(assetUrl, { method: request.method }));
  const headers = new Headers(result.headers);
  headers.set("Cache-Control", "private, no-store");
  headers.set("Referrer-Policy", "no-referrer");
  headers.set("X-Content-Type-Options", "nosniff");
  headers.set(
    "Content-Security-Policy",
    [
      "default-src 'none'",
      "script-src 'self' 'wasm-unsafe-eval'",
      "style-src 'self'",
      // Keep all game pages same-origin. Only an explicitly launched
      // multiplayer worker needs n0's HTTPS latency checks and relay sockets.
      ...([
        "/try/super/",
        "/try/player/",
        "/try/player/replays/",
        "/try/realms/",
        "/try/reach/",
        "/try/live/",
        "/try/sprites/",
        "/try/flight/",
      ].includes(url.pathname)
        ? ["worker-src 'self'"]
        : []),
      superPage
        ? "connect-src 'self' " + (url.protocol === "https:" ? "wss://" : "ws://") + url.host + "/api/super/world"
        : ["/try/player/club/iroh-worker.mjs", "/try/reach/iroh.mjs"].includes(url.pathname)
          ? "connect-src 'self' " +
            relayHosts.map((name: string) => "https://" + name + "/ping wss://" + name + "/relay").join(" ")
          : url.pathname === "/try/live/"
            ? "connect-src 'self' " + (url.protocol === "https:" ? "wss://" : "ws://") + url.host + "/try/live/ws"
            : // Only the user-initiated import worker can read external HTTPS
              // bytes. The editor, game, API clients and graph remain same-origin.
              url.pathname === "/try/sprites/url-reader.mjs"
              ? "connect-src https:"
              : url.pathname === "/try/reach/"
                ? "connect-src 'self' " + (url.protocol === "https:" ? "wss://" : "ws://") + url.host + "/try/reach/ws"
                : "connect-src 'self'",
      store
        ? "img-src 'self' https:"
        : superPage || url.pathname.startsWith("/try/pages/")
          ? "img-src 'self' data:"
          : "img-src 'self'",
      "form-action 'none'",
      "base-uri 'none'",
      store || superPage ? "frame-src 'self'" : "frame-src 'none'",
      embedded ? "frame-ancestors 'self'" : "frame-ancestors 'none'",
    ].join("; "),
  );
  // Static host MIME tables differ on .mjs across releases.
  if (result.ok && url.pathname.endsWith(".wasm")) headers.set("Content-Type", "application/wasm");
  if (result.ok && url.pathname.endsWith(".mjs")) headers.set("Content-Type", "text/javascript");
  const downloads: Record<string, string> = {
    "/try/flight.download": "Flight",
    "/try/driftline.download": "Driftline",
    "/try/hollow.download": "Bell-Hollow",
    "/try/everyday.download": "Everyday",
    "/try/midway.download": "Midway",
    "/try/tables.download": "Tables",
    "/try/haven.download": "Sky-Courier",
    "/try/signal.download": "Signal-Loom",
    "/try/crew.download": "Crew-Calls",
  };
  const name = downloads[url.pathname];
  if (result.ok && name) {
    headers.set("Content-Disposition", `attachment; filename="ID-${name}.html"`);
    headers.set("Content-Type", "application/octet-stream");
  }
  const response = new Response(result.body, { status: result.status, headers });
  if (
    recordable &&
    typeof HTMLRewriter !== "undefined" &&
    request.method === "GET" &&
    result.status === 200 &&
    headers.get("content-type")?.startsWith("text/html")
  ) {
    return new HTMLRewriter()
      .on("body", {
        element(el) {
          el.append('<script type="module" src="/try/community/visit.mjs"></script>', { html: true });
        },
      })
      .transform(response);
  }
  return response;
}

// Keep every original deep link and the normal home page. Inject links
// only into the hosted shell, never the standalone ID binary.
export function linkStarter(request: Request, response: Response): Response {
  if (
    request.method !== "GET" ||
    response.status !== 200 ||
    !["/", "/default-home"].includes(new URL(request.url).pathname) ||
    !response.headers.get("content-type")?.startsWith("text/html")
  )
    return response;
  const url = new URL(request.url);
  const rewriter = new HTMLRewriter();
  for (const id of ["apps-launcher", "mobile-page-nav", "zero-js-nav"]) {
    rewriter.on("nav#" + id, {
      element(nav) {
        const link = (href: string, text: string) => {
          const target = withTarget(href, url).replaceAll("&", "&amp;").replaceAll('"', "&quot;");
          return '<a href="' + target + '">' + text + "</a>";
        };
        const activity = hasOverride(url.searchParams) ? "" : link("/try/store/#activity", "Activity");
        nav.prepend(link("/try/store/", "App store") + activity + link("/try/", "Try ID apps"), { html: true });
      },
    });
  }
  return rewriter.transform(response);
}
