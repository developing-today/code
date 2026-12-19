import { path as livePath, routeLive, serveLive } from "./live-room.mjs";
import { path as reachPath, routeReach, serveReach } from "./reach.mjs";
import { routeHaven, serveHaven } from "./haven.mjs";
import { progressPath, progressInternal, routeProgress, serveProgress } from "./progress.mjs";
import { routeSaves, savePath, saveInternal, serveSaves, sweepSaves } from "./save-objects.mjs";
import { runsInternal, runsPath, routeRuns, serveRuns, sweepRuns } from "./runs.mjs";
import { sessionPath, saveActor, saveSession } from "./save-session.mjs";
import { leagueResponse } from "./league.mjs";
import { gardenResponse, gardenShard } from "./garden.mjs";
import { routeRealm, serveRealm } from "./realms.mjs";
import { pagesPath, pagesResponse } from "./pages.mjs";
import { peoplePath, peopleResponse } from "./people.mjs";
import { circleResponse } from "./circles.mjs";
import { kenneyThumbnail } from "../graph/kenney/worker.mjs";
import { graphResponse } from "./graph.mjs";
import { chatPath, chatInternal, routeChat, serveChat, notifyChat, closeReader } from "./chat-stream.mjs";
import { pairRelayPath, pairRelayInternal, routePairRelay, servePairRelay } from "./pair-relay.mjs";
import {
  privateStreamPath,
  privateStreamInternal,
  privateStreamNotifyInternal,
  routePrivateStream,
  servePrivateStream,
  deliverPrivateNotice,
  notifyPrivateActors,
} from "./private-stream.mjs";
import { hasOverride, withTarget } from "../community/target.mjs";
import { validClientId } from "./google.mjs";
import { PublisherAccounts } from "./identity.mjs";
import { starterResponse } from "./starter";
import { authenticateStoreToken, storeResponse } from "./store.mjs";
import { sweepPackages } from "./r2.mjs";

import { superRequest } from "../super/world.mjs";

interface Env {
  SUPER_WORLD?: DurableObjectNamespace;
  STORE: DurableObjectNamespace;
  PACKAGES: R2Bucket;
  GRAPH: D1Database;
  GRAPH_HISTORY?: string;
  GRAPH_BLOBS: R2Bucket;
  STARTER: Fetcher;
  VERSION?: string;
  GOOGLE_CLIENT_ID?: string;
  GOOGLE_ANDROID_CLIENT_ID?: string;
}

export class PublicLaunchpad {
  accounts: PublisherAccounts;
  liveModule?: WebAssembly.Module;
  realmModule?: WebAssembly.Module;
  gardenModule?: WebAssembly.Module;
  constructor(
    private state: DurableObjectState,
    private env: Env,
  ) {
    this.accounts = new PublisherAccounts(state.storage, env.GOOGLE_CLIENT_ID, env.GOOGLE_ANDROID_CLIENT_ID);
  }
  // Bound write attempts before hashing, storage or remote I/O. An expired
  // window is reusable even after hibernation. Quotas remain provisional.
  admitGraph(actor: string, max = 30) {
    const sql = this.state.storage.sql;
    sql.exec("CREATE TABLE IF NOT EXISTS graph_limits(actor TEXT PRIMARY KEY, window_start INTEGER, n INTEGER)");
    sql.exec("CREATE INDEX IF NOT EXISTS graph_limits_window ON graph_limits(window_start)");
    const minute = Math.floor(Date.now() / 60000);
    sql.exec("DELETE FROM graph_limits WHERE window_start < ?", minute);
    return (
      sql
        .exec(
          `INSERT INTO graph_limits VALUES(?,?,1)
      ON CONFLICT(actor) DO UPDATE SET n=n+1 WHERE n<? RETURNING n`,
          actor,
          minute,
          max,
        )
        .toArray().length === 1
    );
  }
  async alarm() {
    if (await sweepSaves(this.state, this.env.GRAPH_BLOBS)) return;
    if (await sweepRuns(this.state, this.env.GRAPH_BLOBS)) return;
    await sweepPackages(this.state.storage, this.env.PACKAGES);
  }
  // Only chat accepts hibernating sockets. Existing game actors use
  // ordinary WebSocket listeners with their own input protocols.
  webSocketMessage(socket: WebSocket) {
    closeReader(socket, 1008);
  }
  webSocketError(socket: WebSocket) {
    closeReader(socket, 1011);
  }
  webSocketClose(socket: WebSocket) {
    closeReader(socket);
  }
  async fetch(request: Request) {
    const path = new URL(request.url).pathname;
    if (path === chatInternal) return serveChat(this.state, this.env.STORE, request);
    if (path === livePath) return serveLive(this, request, this.liveModule);
    if (path === pairRelayInternal) return servePairRelay(this, request);
    if (path === privateStreamInternal) return servePrivateStream(this.state, request);
    if (path === privateStreamNotifyInternal) return deliverPrivateNotice(this.state, request);
    if (path === reachPath) return serveReach(this, this.state, request);
    if (path.startsWith("/internal/drift-haven/")) return serveHaven(this.state, this.env.STORE, request);
    if (path === "/try/haven/api") {
      const actor = await this.accounts.actor(request);
      if (request.method === "POST" && !actor.guest && !this.admitGraph("haven:" + actor.id))
        return Response.json({ error: "Take a short break and try again in a minute." }, { status: 429 });
      return routeHaven(request, this.env.STORE, actor);
    }
    if (path === "/try/garden/api") return gardenShard(request, this.state.storage, this.accounts, this.gardenModule);
    const notify = (actorIds: string[], event: unknown) =>
      notifyPrivateActors(this.env.STORE, actorIds, event, (p: Promise<unknown>) => this.state.waitUntil(p));
    if (path === pagesPath)
      return pagesResponse(
        request,
        this.state.storage,
        this.accounts,
        (id: string) => this.admitGraph("pages:" + id),
        notify,
      );
    if (path === peoplePath)
      return peopleResponse(
        request,
        this.state.storage,
        this.accounts,
        (id: string) => this.admitGraph("people:" + id),
        this.env.GRAPH,
        notify,
      );
    if (path === "/try/community/circles")
      return circleResponse(
        request,
        this.state.storage,
        await this.accounts.actor(request),
        (id: string) => this.admitGraph("circles:" + id),
        notify,
      );
    if (path === sessionPath)
      return saveSession(request, this.accounts, () =>
        this.admitGraph("save-login:" + (request.headers.get("x-save-admission") || "other")),
      );
    if (path === saveInternal) return serveSaves(this.state, this.env.STORE, request, this.env.GRAPH_BLOBS);
    if (path === savePath) return routeSaves(request, this.env.STORE, await saveActor(request, this.accounts));
    if (path === progressInternal)
      return serveProgress(this.state, this.env.STORE, request, () => this.admitGraph("progress"));
    if (path === progressPath) return routeProgress(request, this.env.STORE, await saveActor(request, this.accounts));
    if (path === runsInternal) return serveRuns(this.state, this.env, request);
    if (path === runsPath || path.startsWith(runsPath + "/"))
      return routeRuns(
        request,
        this.env,
        await this.accounts.actor(request),
        (id: string, max?: number) => this.admitGraph(id, max),
        { liveModule: this.liveModule, realmModule: this.realmModule, gardenModule: this.gardenModule },
      );
    if (path === "/try/player/profile") {
      const actor = await this.accounts.actor(request);
      return Response.json(
        { id: actor.guest ? null : actor.id },
        { headers: { "cache-control": "private, no-store" } },
      );
    }
    if (path.startsWith("/internal/loomdeep/"))
      return serveRealm(this, this.state, this.env.STORE, request, this.realmModule);
    if (path === "/try/realms/api") return routeRealm(request, this.env.STORE, await this.accounts.actor(request));
    if (path === "/try/league/api") {
      return leagueResponse(request, this.state.storage, await this.accounts.actor(request), (id: string) =>
        this.admitGraph("league:" + id),
      );
    }
    if (path === "/try/store/auth") return this.accounts.handle(request);
    if (new URL(request.url).pathname === "/try/graph/api") {
      if (new URL(request.url).searchParams.has("reference")) {
        return graphResponse(request, this.env, null, () =>
          this.admitGraph("catalog:" + (request.headers.get("x-catalog-bucket") || "anonymous")),
        );
      }
      return graphResponse(
        request,
        this.env,
        await this.accounts.actor(request),
        (id: string) => this.admitGraph(id),
        (room: string) => this.state.waitUntil(notifyChat(this.env.STORE, room)),
      );
    }
    // Explorer can invoke this object over its private binding after verifying
    // the owner. The public ingress constructs its own header allowlist.
    const curator = request.headers.get("x-explorer-curator");
    const bearer = !curator ? request.headers.get("authorization") : null;
    let actor;
    if (curator) actor = { id: curator, admin: true };
    else if (bearer) {
      try {
        actor = await authenticateStoreToken(this.state.storage, bearer);
      } catch (error: any) {
        return Response.json(
          { error: error?.message || "Invalid publisher token." },
          { status: error?.status || 401, headers: { "cache-control": "private, no-store" } },
        );
      }
    } else {
      actor = await this.accounts.actor(request);
    }
    const response = await storeResponse(request, this.state.storage, actor, this.env.STARTER, this.env.PACKAGES);
    if (!curator) response.headers.set("X-Launchpad-Accounts", "passkeys");
    return response;
  }
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);
    if (url.pathname === "/.well-known/assetlinks.json" && ["GET", "HEAD"].includes(request.method)) {
      // Only the production application and its pinned signing certificate.
      return Response.json(
        [
          {
            relation: ["delegate_permission/common.handle_all_urls"],
            target: {
              namespace: "android_app",
              package_name: "today.developing.id.launchpad",
              sha256_cert_fingerprints: [
                "9F:01:E7:29:F5:6F:FC:9C:BC:5B:DF:5C:9E:B6:16:C6:6A:99:D2:CA:7D:1D:B7:E8:7D:8D:F9:22:6E:87:DB:A5",
              ],
            },
          },
        ],
        { headers: { "cache-control": "public, max-age=3600", "x-content-type-options": "nosniff" } },
      );
    }
    const signedIn = /(?:^|;\s*)__Host-launchpad=[a-f0-9]{64}(?:;|$)/.test(request.headers.get("cookie") || "");
    if (url.pathname === "/api/super/world") {
      if (request.headers.get("Origin") !== url.origin || request.headers.get("Upgrade")?.toLowerCase() !== "websocket")
        return superRequest(request, env, null);
      let actor = null;
      if (signedIn) {
        const profile = await env.STORE.get(env.STORE.idFromName("catalog")).fetch(
          new Request(new URL("/try/player/profile", url), { headers: { cookie: request.headers.get("cookie")! } }),
        );
        actor = (await profile.json<{ id: string | null }>()).id;
      }
      return superRequest(request, env, actor);
    }
    if (url.pathname === chatPath) return routeChat(request, env.STORE);
    if (url.pathname === livePath) return routeLive(request, env.STORE);
    if (url.pathname === pairRelayPath) return routePairRelay(request, env.STORE);
    if (url.pathname === privateStreamPath) return routePrivateStream(request, env.STORE);
    if (url.pathname === reachPath) return routeReach(request, env.STORE);
    if (url.pathname === "/try/garden/api") return gardenResponse(request, env.STORE);
    if (url.pathname === "/try/player/profile") {
      if (request.method !== "GET") return new Response(null, { status: 405 });
      if (!signedIn) return Response.json({ id: null }, { headers: { "cache-control": "no-store" } });
    }
    if (url.pathname === "/") return Response.redirect(new URL("/try/store/" + url.search, url), 302);
    if (url.pathname === "/version") return Response.json({ version: env.VERSION || "local" });
    if (url.pathname === "/.well-known/id-graph" && request.method === "GET")
      return Response.json(
        {
          version: 1,
          visibility: "public",
          endpoint: new URL("/try/graph/api", url).href,
          rooms: { links: "links", chat: "chat", forum: "forum", collections: "connections", sprites: "sprites" },
          feeds: ["recent", "forum", "chat", "links", "connections", "room", "target"],
          feedPage: { max: 50, cursors: ["before", "after"], signedIn: ["mine"] },
          search: true,
          searchQuery: "q",
          roomQueries: [
            "topics",
            "thread",
            "before",
            "after",
            "limit",
            "details",
            "target",
            "category",
            "images",
            "quoting",
            "q",
          ],
          sprites: {
            editor: new URL("/try/sprites/", url).href,
            sdk: new URL("/try/sprites/sdk.mjs", url).href,
            reference: new URL("/try/graph/api?room=sprites&reference=1", url).href,
            filters: ["sprite", "name", "slot", "sha256", "q", "origin", "width", "height", "frames"],
            maxBytes: 1048576,
          },
          formats: ["id.graph-pack/v1", "id.graph-pack/v2"],
          activity: { schema: "id.public-action/v1", queries: ["pull", "actionsFor", "verb", "activity"] },
          modules: {
            embed: "/try/community/embed.mjs",
            objects: "/try/community/objects.mjs",
            replica: "/try/community/replica.mjs",
          },
          publication: "launchpad-session",
        },
        { headers: { "Access-Control-Allow-Origin": "*" } },
      );
    if (url.pathname === "/try/sprites/kenney.png") return kenneyThumbnail(request, env);
    // Anonymous reads bypass the global catalog actor.
    if (url.pathname === "/try/graph/api" && request.method === "GET" && !signedIn) return graphResponse(request, env);
    if (
      request.method === "GET" &&
      !signedIn &&
      (url.pathname === runsPath || url.pathname.startsWith(runsPath + "/")) &&
      url.searchParams.get("mine") !== "1"
    )
      return routeRuns(request, env, null);
    if (url.pathname === "/try/haven/api" && !signedIn) return routeHaven(request, env.STORE, null);
    if (url.pathname === "/try/realms/api" && !signedIn) return routeRealm(request, env.STORE, null);
    if (
      url.pathname === runsPath ||
      url.pathname.startsWith(runsPath + "/") ||
      [
        progressPath,
        savePath,
        sessionPath,
        "/try/community/circles",
        peoplePath,
        pagesPath,
        "/try/haven/api",
        "/try/player/profile",
        "/try/store/api",
        "/try/store/auth",
        "/try/graph/api",
        "/try/realms/api",
        "/try/league/api",
      ].includes(url.pathname)
    ) {
      const headers = new Headers();
      for (const key of ["content-type", "content-length", "cookie", "origin", "accept"]) {
        const value = request.headers.get(key);
        if (value) headers.set(key, value);
      }
      if (
        (url.pathname === runsPath || url.pathname.startsWith(runsPath + "/")) &&
        request.headers.has("x-id-viewer")
      ) {
        headers.set("x-id-viewer", request.headers.get("x-id-viewer")!);
      }
      if (url.pathname === "/try/store/api") {
        const auth = request.headers.get("authorization");
        if (auth && /^Bearer idp_[a-f0-9]{64}$/.test(auth)) headers.set("authorization", auth);
      }
      if (url.pathname === savePath) {
        const command = request.headers.get("x-id-save");
        if (command && command.length <= 8192) headers.set("x-id-save", command);
      }
      if (url.pathname === sessionPath) {
        const client = Math.floor(Date.now() / 60000) + ":" + (request.headers.get("cf-connecting-ip") || "local");
        const hash = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(client));
        headers.set("x-save-admission", Array.from(new Uint8Array(hash, 0, 12)).join("."));
      }
      if (url.pathname === "/try/graph/api" && request.method === "POST" && request.headers.has("x-id-viewer")) {
        headers.set("x-id-viewer", request.headers.get("x-id-viewer")!);
      }
      if (url.pathname === "/try/haven/api") {
        const view = request.headers.get("x-haven-view");
        if (view && view.length <= 96) headers.set("x-haven-view", view);
      }
      if ((url.pathname === "/try/realms/api" || url.pathname === "/try/haven/api") && request.method === "GET") {
        const tag = request.headers.get("if-none-match");
        if (tag && tag.length <= 128) headers.set("if-none-match", tag);
      }
      if (url.pathname === "/try/graph/api" && url.searchParams.has("reference")) {
        // Rebuild the private admission key at the trusted edge. Never store
        // client IPs or accept the caller's forwarding headers.
        const minute = Math.floor(Date.now() / 60000);
        const key = new TextEncoder().encode(minute + ":" + (request.headers.get("cf-connecting-ip") || "anonymous"));
        const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", key));
        headers.set(
          "x-catalog-bucket",
          Array.from(digest.slice(0, 12), (b) => b.toString(16).padStart(2, "0")).join(""),
        );
      }
      return env.STORE.get(env.STORE.idFromName("catalog")).fetch(new Request(request, { headers }));
    }
    if (url.pathname.startsWith("/try/") || url.pathname === "/try") {
      const result = await starterResponse(request, env.STARTER);
      // Super caches only an unpersonalized shell. It loads its account on the live origin.
      if (url.pathname.startsWith("/try/super/")) return result;
      const isHtml = result.headers.get("content-type")?.startsWith("text/html");
      if (!result.ok || (request.method !== "GET" && request.method !== "HEAD") || !isHtml) {
        if (
          result.ok &&
          (request.method === "GET" || request.method === "HEAD") &&
          !isHtml &&
          !url.pathname.endsWith(".download")
        ) {
          const headers = new Headers(result.headers);
          if (url.pathname === "/try/store/sw.js") {
            headers.set("Content-Type", "text/javascript");
            headers.set("Cache-Control", "no-cache");
            headers.set("Service-Worker-Allowed", "/try/");
          } else if (url.pathname === "/try/store/manifest.webmanifest") {
            headers.set("Content-Type", "application/manifest+json");
            headers.set("Cache-Control", "public, max-age=300, stale-while-revalidate=86400");
          } else if (url.pathname === "/try/store/icon.svg") {
            headers.set("Content-Type", "image/svg+xml");
            headers.set("Cache-Control", "public, max-age=86400");
          } else if (/\.(?:mjs|js|css|wasm|json|png|svg|woff2)$/i.test(url.pathname)) {
            headers.set("Cache-Control", "public, max-age=300, stale-while-revalidate=86400");
          }
          return new Response(result.body, { status: result.status, statusText: result.statusText, headers });
        }
        return result;
      }
      // Only inject on the public deployment. Neither static exports nor the
      // Access-protected Explorer inherit Launchpad networking.
      // The Everyday asset is also used by the private Explorer. Its full
      // workspace routes have no backing service on public Launchpad.
      const everyday = url.pathname === "/try/";
      const shortcuts = new Map([
        ["/files", "/try/player/?app=file-explorer"],
        ["/obsidian/editor", "/try/player/?app=obsidian"],
        ["/apps/graph", "/try/graph/"],
      ]);
      const rewrite = new HTMLRewriter().on("a[href]", {
        element(el) {
          const href = el.getAttribute("href");
          if (!href || href.startsWith("#")) return;
          const target = everyday ? (shortcuts.get(href) ?? href) : href;
          const dest = new URL(target, url);
          if (dest.origin !== url.origin) return;
          if (dest.pathname === "/" && url.pathname !== "/try/store/") {
            dest.pathname = "/try/store/";
            if (everyday && !el.hasAttribute("class")) el.setInnerContent("Open Launchpad ↗");
          }
          if (dest.pathname === "/try/store/" && url.pathname !== "/try/store/") {
            // An app may be inside the launcher's iframe, but the store
            // itself deliberately refuses framing.
            el.setAttribute("target", "_blank");
            el.setAttribute("rel", "noopener noreferrer");
            el.setAttribute("href", withTarget(dest.href, url));
          } else if (dest.pathname.startsWith("/try/")) {
            el.setAttribute("href", withTarget(target, url));
          }
        },
      });
      // Decide the namespace on the server before any synchronous game reads.
      // Skip static, redirected, public graph, peer and explicitly local pages.
      const noOverride = !hasOverride(url.searchParams);
      // Only trim the surrounding launcher in the dedicated arcade view.
      // Keep saves, socket policies, league scoring and identity unchanged.
      const cabinet =
        noOverride &&
        url.searchParams.get("cabinet") === "1" &&
        /^\/try\/(?:player|live|reach|haven|realms|flight|tables|crew|signal)\/(?:index\.html)?$/.test(url.pathname);
      if (cabinet)
        rewrite.on("body", {
          element(el) {
            el.setAttribute("data-cabinet", "1");
          },
        });
      const saves =
        noOverride &&
        /^\/try\/(?:(?:store|sprites|player|flight|tables|crew|signal|live|reach|haven|realms)\/(?:index\.html)?|realms\/(?:hollow|expedition)(?:\.html)?|index\.html)?$/.test(
          url.pathname,
        );
      if (noOverride) {
        // A few hosts omit <head>. Their charset still precedes the app module.
        const themeScript = '<script type="module" blocking="render" src="/try/community/appearance.mjs"></script>';
        const themeStyle = '<link rel="stylesheet" href="/try/community/appearance.css">';
        let hasHead = false;
        rewrite.on("head", {
          element(el) {
            hasHead = true;
            el.append(themeStyle, { html: true });
          },
        });
        rewrite.on("meta[charset]", {
          element(el) {
            el.after((hasHead ? "" : themeStyle) + themeScript, { html: true });
          },
        });
      }
      if (saves) {
        let scope = "device";
        if (signedIn) {
          // Only the actual account session selects the active ID. Never send
          // bearer cookies or keys to assets or put them in the document.
          const profile = await env.STORE.get(env.STORE.idFromName("catalog")).fetch(
            new Request(new URL("/try/player/profile", url), { headers: { cookie: request.headers.get("cookie")! } }),
          );
          const { id } = await profile.json<{ id: string | null }>();
          if (id) scope = id;
        }
        result.headers.set("Cache-Control", "private, no-store");
        rewrite.on("body", {
          element(el) {
            el.setAttribute("data-private-saves", scope);
          },
        });
        // Some valid documents omit the head tags, including Driftline.
        // Every staged host declares a charset before its app module.
        rewrite.on("meta[charset]", {
          element(el) {
            el.after(
              '<link rel="stylesheet" href="/try/community/private-saves.css">' +
                '<script type="module" src="/try/community/private-saves.mjs"></script>',
              { html: true },
            );
          },
        });
      }
      // A tool with local-only collaboration capabilities cannot fetch
      // discussions. Keep its ordinary link without mounting a broken
      // network panel or starting subscriptions while editing local data.
      let localOnly = false;
      rewrite.on("meta[http-equiv]", {
        element(el) {
          if (
            el.getAttribute("http-equiv")?.toLowerCase() === "content-security-policy" &&
            /(?:^|;)\s*connect-src\s+'none'\s*(?:;|$)/i.test(el.getAttribute("content") ?? "")
          ) {
            localOnly = true;
            if (saves && /^\/try\/(?:crew|tables)\/(?:index\.html)?$/.test(url.pathname))
              el.setAttribute(
                "content",
                el.getAttribute("content")!.replace(/connect-src\s+'none'/i, "connect-src 'self'"),
              );
          }
        },
      });
      if (!hasOverride(url.searchParams))
        rewrite.on("body", {
          element(el) {
            if (!localOnly) {
              el.setAttribute("data-public-activity", "");
              el.setAttribute("data-people", "");
            }
          },
        });
      if (noOverride)
        rewrite.on("meta[charset]", {
          element(el) {
            el.after('<link rel="stylesheet" href="/try/community/people.css">', { html: true });
          },
        });
      if (everyday)
        rewrite.on("noscript", {
          element(el) {
            el.setInnerContent("Enable JavaScript to use these apps.");
          },
        });
      const path = url.pathname.slice(5).split("/").filter(Boolean);
      const room = path[0] === "graph" ? "connections" : path[0] === "services" ? path[1] : path[0];
      if (room === "store" && !hasOverride(url.searchParams))
        rewrite.on("#notice", {
          element(el) {
            el.before(
              '<nav class="graph-links" aria-label="Public graph">' +
                '<a href="/try/pages/">Pages</a><a href="/try/community/">My profile</a>' +
                '<a href="/try/store/?appearance=1" data-id-appearance>Appearance</a>' +
                '<a href="/try/reach/">Aurora Reach</a><a href="/try/sprites/">Sprite Studio</a><strong>Public graph</strong><a href="/try/player/?app=irc">Chat</a>' +
                '<a href="/try/player/?app=phpbb">Forums</a>' +
                '<a href="/try/graph/">Connections</a>' +
                '<a href="/try/player/?app=irc&amp;room=links">Link discussions</a></nav>',
              { html: true },
            );
          },
        });
      if (!cabinet && room === "player" && url.searchParams.get("app") === "loomdeep" && !hasOverride(url.searchParams))
        rewrite.on("#midway", {
          element(el) {
            el.prepend(
              '<a href="/try/realms/hollow.html">Play Bell Hollow</a><a href="/try/realms/expedition.html">Play Lantern Trail</a><a href="/try/realms/">Play Realms ↗</a>',
              { html: true },
            );
          },
        });
      // Some browsers need an explicit same-origin socket URL in addition
      // to 'self'. Keep peer selections and private Explorer disconnected.
      const wsBase = (url.protocol === "https:" ? "wss://" : "ws://") + url.host;
      const paletteEligible = [
        "store",
        "player",
        "graph",
        "pages",
        "community",
        "realms",
        "reach",
        "haven",
        "sprites",
      ].includes(room);
      if (noOverride && paletteEligible) {
        const extraConnect = [wsBase + privateStreamPath];
        if (room === "player") {
          extraConnect.push(wsBase + pairRelayPath);
          if (["irc", "chat"].includes(url.searchParams.get("app") ?? "")) {
            extraConnect.push(wsBase + chatPath);
          }
        }
        let policy = result.headers.get("content-security-policy")!;
        policy = policy.replace("connect-src 'self'", "connect-src 'self' " + extraConnect.join(" "));
        if (room === "store") {
          if (!policy.includes("worker-src")) policy += "; worker-src 'self'";
          if (!policy.includes("manifest-src")) policy += "; manifest-src 'self'";
        }
        result.headers.set("content-security-policy", policy);
        rewrite.on("head", {
          element(el) {
            if (cabinet) return;
            el.append('<link rel="stylesheet" href="/try/community/palette.css">', { html: true });
            if (room === "store")
              el.append('<link rel="manifest" href="/try/store/manifest.webmanifest">', { html: true });
          },
        });
        rewrite.on("body", {
          element(el) {
            if (localOnly || cabinet) return;
            el.append('<script type="module" src="/try/community/palette.mjs"></script>', { html: true });
          },
        });
      }
      if (room === "player" && !hasOverride(url.searchParams))
        rewrite.on("body", {
          element(el) {
            el.setAttribute("data-launchpad", "");
            el.setAttribute("data-league", "1");
          },
        });
      if (room === "reach" && !hasOverride(url.searchParams))
        rewrite.on("body", {
          element(el) {
            el.setAttribute("data-league", "1");
          },
        });
      if (room === "live" && !hasOverride(url.searchParams))
        rewrite.on("body", {
          element(el) {
            el.setAttribute("data-live-cloud", "");
          },
        });
      if (room === "sprites" && !hasOverride(url.searchParams))
        rewrite.on("body", {
          element(el) {
            el.setAttribute("data-launchpad", "");
          },
        });
      if (room === "haven" && !hasOverride(url.searchParams))
        rewrite.on("body", {
          element(el) {
            el.setAttribute("data-haven-online", "");
          },
        });
      // Dedicated game layouts keep their own controls. Offer a clean
      // discussion link without exposing the current world, ticket or save.
      const discussionHost = new Map([
        ["sprites", "header"],
        ["reach", "#crew .settings"],
        ["tables", "header"],
        ["signal", "header"],
        ["realms", "footer"],
        ["haven", "footer"],
        ["crew", "footer"],
      ]).get(room);
      // Table Workshop has a separate connect-src 'none' policy. Keep its
      // discussion link in a new tab so it never opens a network composer.
      if (room !== "tables" && (discussionHost || room === "store") && !hasOverride(url.searchParams))
        rewrite.on("body", {
          element(el) {
            if (localOnly || cabinet) return;
            el.setAttribute("data-graph-room", room);
            el.append('<script type="module" src="/try/community/dock.mjs"></script>', { html: true });
          },
        });
      if (!cabinet && discussionHost && !hasOverride(url.searchParams)) {
        rewrite.on(discussionHost, {
          element(el) {
            el.append(
              '<a data-discuss-app target="_blank" rel="noopener noreferrer" href="/try/player/?app=irc&amp;room=links&amp;target=id%3Aapp%2F' +
                room +
                '">Discuss this app ↗</a>',
              { html: true },
            );
          },
        });
      }
      if (!["store", "live", "pages", "community"].includes(room) && !discussionHost)
        rewrite.on("body", {
          element(el) {
            if (localOnly || cabinet) return;
            if (room && room !== "player" && /^[a-z0-9_-]+$/.test(room)) el.setAttribute("data-graph-room", room);
            el.append('<script type="module" src="/try/community/panel.mjs"></script>', { html: true });
          },
        });
      if (
        ["/try/store/", "/try/realms/", "/try/haven/", "/try/sprites/"].includes(url.pathname) &&
        validClientId(env.GOOGLE_CLIENT_ID)
      ) {
        // Only public sign-in pages may load Google, after the user opts in.
        const policy = result.headers.get("content-security-policy")!;
        result.headers.set(
          "content-security-policy",
          policy
            .replace("script-src 'self'", "script-src 'self' https://accounts.google.com/gsi/client")
            .replace("img-src 'self'", "img-src 'self' data:")
            .replace("style-src 'self'", "style-src 'self' https://accounts.google.com/gsi/style")
            .replace("connect-src 'self'", "connect-src 'self' https://accounts.google.com/gsi/")
            .replace(/frame-src '(?:none|self)'/, "frame-src 'self' https://accounts.google.com/gsi/"),
        );
        // The GIS button iframe checks its own Referer against the allowed
        // origins. The script element's referrerPolicy only covers that script.
        // Never expose the listing, room, account query or path to Google.
        result.headers.set("Referrer-Policy", "strict-origin");
        // In the shared HTML the private Explorer's meta policy would
        // override this header for subresources created after parsing.
        rewrite.on('meta[name="referrer"]', {
          element(el) {
            el.remove();
          },
        });
        result.headers.set("Cross-Origin-Opener-Policy", "same-origin-allow-popups");
      }
      return rewrite.transform(result);
    }
    return new Response("Not found", { status: 404 });
  },
};
