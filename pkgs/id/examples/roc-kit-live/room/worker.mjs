/**
 * Cloudflare Worker and `GameRoom` Durable Object entry point for `roc-kit-live`
 * (configured by `wrangler.jsonc`; see `README.md`).
 *
 * `GameRoom.fetch` passes the bundled import-free `wasm32` guest compiled from
 * `../web/main.roc` against `../../roc-web-wasm/platform.roc` (implementing
 * `../../roc-web-wasm/ABI.md`: linear `memory` plus the 14 `web_*` exports with
 * `web_abi_version() -> 1`) into `serveLive`, while the Worker serves static
 * `.wasm` assets (`application/wasm`, `'wasm-unsafe-eval'` CSP) for browser
 * execution via `../../roc-web-wasm/web/runtime.mjs`.
 */
import { path, routeLive, serveLive } from "./live-room.mjs";
import game from "./public/try/live/game.wasm";
import { relayHosts } from "./public/try/player/club/iroh-relays.mjs";

const appId = "__KIT_APP_ID__";
const home = "/try/live/";
const relays = relayHosts.map(host => `https://${host}/ping wss://${host}/relay`).join(" ");

function sanitizeDownloadFilename(id) {
  const clean = String(id ?? "")
    .replace(/[^A-Za-z0-9._-]+/g, "-")
    .replace(/^[.-]+|[.-]+$/g, "");
  return clean || "app";
}

const downloadFilename = `${sanitizeDownloadFilename(appId)}.html`;

export class GameRoom {
  fetch(request) {
    return serveLive(this, request, game);
  }
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (url.pathname === path) {
      if (!env?.ROOMS) return new Response("Room service unavailable", { status: 503 });
      return routeLive(request, env.ROOMS, appId);
    }
    if (!["GET", "HEAD"].includes(request.method)) {
      return new Response("Method not allowed", { status: 405, headers: { Allow: "GET, HEAD" } });
    }
    if (["/", "/try", "/try/", "/try/live", "/try/live/index.html"].includes(url.pathname)) {
      return Response.redirect(new URL(home, url), 308);
    }
    if (!env?.ASSETS) return new Response("Asset service unavailable", { status: 503 });
    // Never forward invite parameters, credentials or cookies to static assets.
    url.search = "";
    const result = await env.ASSETS.fetch(new Request(url, { method: request.method }));
    const headers = new Headers(result.headers);
    headers.set("Cache-Control", "private, no-store");
    headers.set("Referrer-Policy", "no-referrer");
    headers.set("X-Content-Type-Options", "nosniff");
    if (result.ok && url.pathname.endsWith(".mjs")) headers.set("Content-Type", "text/javascript");
    if (result.ok && url.pathname.endsWith(".wasm")) headers.set("Content-Type", "application/wasm");
    if (result.ok && url.pathname === "/try/live/solo.download") {
      headers.set("Content-Disposition", `attachment; filename="${downloadFilename}"`);
      headers.set("Content-Type", "application/octet-stream");
    }
    const page = url.pathname === home;
    const worker = url.pathname === "/try/player/club/iroh-worker.mjs";
    const socket = (url.protocol === "https:" ? "wss://" : "ws://") + url.host + path;
    headers.set("Content-Security-Policy", [
      "default-src 'none'", "script-src 'self' 'wasm-unsafe-eval'", "style-src 'self'",
      "img-src 'self'", "form-action 'none'", "base-uri 'none'", "frame-src 'none'",
      page ? "worker-src 'self'" : "worker-src 'none'",
      page ? "frame-ancestors 'self'" : "frame-ancestors 'none'",
      "connect-src 'self'" + (worker ? " " + relays : page ? " " + socket : ""),
    ].join("; "));
    return new Response(result.body, { status: result.status, headers });
  },
};
