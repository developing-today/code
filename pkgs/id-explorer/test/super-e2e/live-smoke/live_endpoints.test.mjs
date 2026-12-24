import { externalHttpTarget, httpFetch, openBrowserSession, openWebSocket } from "../harness/clients.mjs";
import { resolveConfig } from "../harness/env.mjs";
import { defineSuperCase } from "../harness/oracles.mjs";

const VERSION_VALUE_RE = /^(?:[0-9a-f]{7,40}|v?\d+\.\d+\.\d+(?:[-+][0-9a-z.-]+)?)$/i;
const GUEST_ID_RE = /^g-[a-f0-9]{32}$/;
const CF_ACCESS_HOST_RE = /\.cloudflareaccess\.com$/i;
const CF_ACCESS_CHALLENGE_RE = /^Cloudflare-Access\b/i;

function getLiveContext() {
  const cfg = resolveConfig({ env: process.env });
  return {
    cfg,
    launchpad: () => externalHttpTarget(cfg.liveUrl, "live"),
    explorer: () => externalHttpTarget(cfg.explorerUrl, "live"),
  };
}

function parseCspDirectives(headerValue) {
  const directives = new Map();
  if (typeof headerValue !== "string") return directives;
  for (const part of headerValue.split(";")) {
    const tokens = part.trim().split(/\s+/).filter(Boolean);
    if (tokens.length === 0) continue;
    directives.set(tokens[0].toLowerCase(), tokens.slice(1));
  }
  return directives;
}

defineSuperCase(
  {
    id: "LIVE-01",
    feature: "LIVE-SMOKE",
    tier: "live-smoke",
    milestone: "m5",
    oracle: ["ORA-LIVE-DEPLOY"],
    title: "Live Launchpad GET /version returns 200 with commit SHA or semver version",
  },
  async (ctx) => {
    const target = getLiveContext().launchpad();
    try {
      const res = await httpFetch(target, "/version", {
        method: "GET",
        redirect: "manual",
      });
      ctx.assert.equal(res.status, 200);
      ctx.assert.match(res.headers.get("content-type") || "", /application\/json/i);
      const body = await res.json();
      ctx.assert.equal(typeof body, "object");
      ctx.assert.notEqual(body, null);
      ctx.assert.equal(typeof body.version, "string");
      ctx.assert.match(body.version, VERSION_VALUE_RE);
      ctx.assertOracle(
        "ORA-LIVE-DEPLOY",
        { versionStatus: res.status, versionJson: body },
        "Live Launchpad /version contract failed",
      );
    } finally {
      await target.dispose();
    }
  },
);

defineSuperCase(
  {
    id: "LIVE-02",
    feature: "LIVE-SMOKE",
    tier: "live-smoke",
    milestone: "m5",
    oracle: ["ORA-LIVE-DEPLOY"],
    title: "Live Launchpad GET /try/runs?limit=1 returns 200 JSON with no-store and nosniff",
  },
  async (ctx) => {
    const target = getLiveContext().launchpad();
    try {
      const res = await httpFetch(target, "/try/runs?limit=1", {
        method: "GET",
        redirect: "manual",
      });
      ctx.assert.equal(res.status, 200);
      ctx.assert.match(res.headers.get("content-type") || "", /application\/json/i);
      ctx.assert.equal(res.headers.get("cache-control"), "no-store");
      ctx.assert.equal(res.headers.get("x-content-type-options"), "nosniff");
      const body = await res.json();
      ctx.assert.equal(Array.isArray(body.items), true);
      ctx.assert.equal(body.items.length <= 1, true);
      ctx.assert.equal(Object.hasOwn(body, "nextCursor"), true);
      ctx.assert.equal(
        body.nextCursor === null || (typeof body.nextCursor === "string" && body.nextCursor.length > 0),
        true,
      );
      ctx.assertOracle(
        "ORA-LIVE-DEPLOY",
        { pageStatus: res.status },
        "Live Launchpad /try/runs?limit=1 check failed",
      );
    } finally {
      await target.dispose();
    }
  },
);

defineSuperCase(
  {
    id: "LIVE-03",
    feature: "LIVE-SMOKE",
    tier: "live-smoke",
    milestone: "m5",
    oracle: ["ORA-RANK-TRUST", "ORA-LIVE-DEPLOY"],
    title: "Live Launchpad GET /try/league/api?scope=midway returns id.leaderboard/v1",
  },
  async (ctx) => {
    const target = getLiveContext().launchpad();
    try {
      const res = await httpFetch(target, "/try/league/api?scope=midway", {
        method: "GET",
        redirect: "manual",
      });
      ctx.assert.equal(res.status, 200);
      ctx.assert.match(res.headers.get("content-type") || "", /application\/json/i);
      ctx.assert.match(res.headers.get("cache-control") || "", /\bno-store\b/i);
      ctx.assert.equal(res.headers.get("x-content-type-options"), "nosniff");
      const body = await res.json();
      ctx.assert.equal(body.format, "id.leaderboard/v1");
      ctx.assert.equal(body.scope, "midway");
      ctx.assert.equal(body.disabled, false);
      ctx.assert.equal(Array.isArray(body.rows), true);
      ctx.assert.equal(body.includeOffline, false);
      ctx.assertOracle(
        "ORA-RANK-TRUST",
        { appId: "midway", rows: body.rows, includeOffline: body.includeOffline },
        "Live midway leaderboard trust invariants failed",
      );
      ctx.assertOracle(
        "ORA-LIVE-DEPLOY",
        { pageStatus: res.status },
        "Live midway leaderboard endpoint status failed",
      );
    } finally {
      await target.dispose();
    }
  },
);

defineSuperCase(
  {
    id: "LIVE-04",
    feature: "LIVE-SMOKE",
    tier: "live-smoke",
    milestone: "m5",
    oracle: ["ORA-RANK-TRUST", "ORA-LIVE-DEPLOY"],
    title: "Live backroom pool leaderboard is disabled for plain and percent-encoded scopes",
  },
  async (ctx) => {
    const target = getLiveContext().launchpad();
    try {
      const scopes = ["super-backroom-pool", "super-backroom-%70ool"];
      for (const scope of scopes) {
        const res = await httpFetch(target, `/try/league/api?scope=${scope}`, {
          method: "GET",
          redirect: "manual",
        });
        ctx.assert.equal(res.status, 200);
        ctx.assert.match(res.headers.get("content-type") || "", /application\/json/i);
        ctx.assert.match(res.headers.get("cache-control") || "", /\bno-store\b/i);
        ctx.assert.equal(res.headers.get("x-content-type-options"), "nosniff");
        const body = await res.json();
        ctx.assert.equal(body.format, "id.leaderboard/v1");
        ctx.assert.equal(body.scope, "super-backroom-pool");
        ctx.assert.equal(body.disabled, true);
        ctx.assert.equal(body.reason, "pool_has_no_score");
        ctx.assert.deepEqual(body.rows, []);
        ctx.assert.deepEqual(body.selfReportedRows, []);
        ctx.assert.deepEqual(body.stepAssistedRows, []);
        ctx.assert.deepEqual(body.offlineRows, []);
        ctx.assertOracle(
          "ORA-RANK-TRUST",
          { appId: scope, writeResponse: body, rows: body.rows },
          `Live pool exclusion failed for scope=${scope}`,
        );
        ctx.assertOracle(
          "ORA-LIVE-DEPLOY",
          { pageStatus: res.status },
          `Live pool leaderboard HTTP status failed for scope=${scope}`,
        );
      }
    } finally {
      await target.dispose();
    }
  },
);

defineSuperCase(
  {
    id: "LIVE-05",
    feature: "LIVE-SMOKE",
    tier: "live-smoke",
    milestone: "m5",
    oracle: ["ORA-LIVE-DEPLOY"],
    title: "Live Launchpad GET /try/r2/manifest disables r2.dev and caches publicly for 300s",
  },
  async (ctx) => {
    const target = getLiveContext().launchpad();
    try {
      const res = await httpFetch(target, "/try/r2/manifest", {
        method: "GET",
        redirect: "manual",
      });
      ctx.assert.equal(res.status, 200);
      ctx.assert.match(res.headers.get("content-type") || "", /application\/json/i);
      const cacheControl = res.headers.get("cache-control") || "";
      ctx.assert.match(cacheControl, /\bpublic\b/i);
      ctx.assert.match(cacheControl, /\bmax-age=300\b/i);
      ctx.assert.equal(res.headers.get("x-content-type-options"), "nosniff");
      const body = await res.json();
      ctx.assert.equal(body.version, "id.r2-cdn/v1");
      ctx.assert.equal(body.r2DevAllowed, false);
      ctx.assert.equal(body.routes?.manifest, "/try/r2/manifest");
      ctx.assertOracle(
        "ORA-LIVE-DEPLOY",
        { pageStatus: res.status },
        "Live /try/r2/manifest check failed",
      );
    } finally {
      await target.dispose();
    }
  },
);

defineSuperCase(
  {
    id: "LIVE-06",
    feature: "LIVE-SMOKE",
    tier: "live-smoke",
    milestone: "m5",
    oracle: ["ORA-LIVE-DEPLOY"],
    title: "Live Launchpad GET /try/super/ serves HTML with strict CSP and security headers",
  },
  async (ctx) => {
    const { cfg, launchpad } = getLiveContext();
    const target = launchpad();
    try {
      const res = await httpFetch(target, "/try/super/", {
        method: "GET",
        redirect: "manual",
      });
      ctx.assert.equal(res.status, 200);
      ctx.assert.match(res.headers.get("content-type") || "", /text\/html/i);
      ctx.assert.equal(res.headers.get("referrer-policy"), "no-referrer");
      ctx.assert.equal(res.headers.get("x-content-type-options"), "nosniff");
      ctx.assert.equal(res.headers.get("cache-control"), "private, no-store");

      const csp = parseCspDirectives(res.headers.get("content-security-policy") || "");
      const parsedLive = new URL(cfg.liveUrl);
      const wsProto = parsedLive.protocol === "https:" ? "wss:" : "ws:";
      const expectedWsUrl = `${wsProto}//${parsedLive.host}/api/super/world`;

      ctx.assert.deepEqual(csp.get("default-src"), ["'none'"]);
      const scriptSrc = csp.get("script-src") || [];
      ctx.assert.equal(scriptSrc.includes("'self'"), true);
      ctx.assert.equal(scriptSrc.includes("'unsafe-inline'"), false);
      ctx.assert.equal(scriptSrc.includes("'unsafe-eval'"), false);
      ctx.assert.equal(scriptSrc.includes("*"), false);
      const connectSrc = csp.get("connect-src") || [];
      ctx.assert.equal(connectSrc.includes("'self'"), true);
      ctx.assert.equal(connectSrc.includes(expectedWsUrl), true);
      ctx.assert.deepEqual(csp.get("frame-ancestors"), ["'self'"]);
      ctx.assert.deepEqual(csp.get("form-action"), ["'none'"]);
      ctx.assert.deepEqual(csp.get("base-uri"), ["'none'"]);

      const html = await res.text();
      ctx.assert.equal(html.includes("<title>Super"), true);
      ctx.assert.equal(html.includes('id="world"'), true);
      ctx.assert.equal(html.includes('id="hud"'), true);
      ctx.assert.equal(html.includes('id="room"'), true);
      ctx.assertOracle(
        "ORA-LIVE-DEPLOY",
        { pageStatus: res.status },
        "Live /try/super/ HTML and CSP check failed",
      );
    } finally {
      await target.dispose();
    }
  },
);

defineSuperCase(
  {
    id: "LIVE-07",
    feature: "LIVE-SMOKE",
    tier: "live-smoke",
    milestone: "m5",
    oracle: ["ORA-LIVE-DEPLOY", "ORA-WS-BINARY"],
    title: "Live /api/super/world returns 426 without upgrade and completes guest WS hi/ping roundtrip",
  },
  async (ctx) => {
    const { cfg, launchpad } = getLiveContext();
    const target = launchpad();
    let ws = null;
    let closedCleanly = false;
    try {
      const plainRes = await httpFetch(target, "/api/super/world", {
        method: "GET",
        redirect: "manual",
      });
      ctx.assert.equal(plainRes.status, 426);
      const plainBody = await plainRes.text();
      ctx.assert.equal(plainBody, "WebSocket required");

      const origin = new URL(cfg.liveUrl).origin;
      ws = await openWebSocket(target, "/api/super/world", {
        origin,
        timeoutMs: 8000,
      });
      ws.sendJson({
        type: "hi",
        key: crypto.randomUUID(),
        name: "live-smoke",
      });

      const welcome = await ws.nextJson("welcome", 8000);
      ctx.assert.match(welcome.player?.id || "", GUEST_ID_RE);
      ctx.assert.equal(Number.isInteger(welcome.n) && welcome.n >= 0, true);
      ctx.assert.equal(Boolean(welcome.state && typeof welcome.state === "object"), true);

      const ack = await ws.nextJson("ack", 8000);
      ctx.assert.equal(Number.isInteger(ack.n) && ack.n >= welcome.n, true);

      ws.sendJson({ type: "ping" });
      const pong = await ws.nextJson("pong", 8000);
      ctx.assert.equal(pong.type, "pong");

      ws.close(1000, "live-smoke done");
      const closed = await ws.waitForClose(5000);
      ctx.assert.equal(closed.code, 1000);
      closedCleanly = true;

      const seqs = ack.n > welcome.n ? [welcome.n, ack.n] : [welcome.n];
      ctx.assertOracle(
        "ORA-WS-BINARY",
        { seqs },
        "Live SuperWorld WS sequence check failed",
      );
      ctx.assertOracle(
        "ORA-LIVE-DEPLOY",
        { wsRoundtripOk: closedCleanly },
        "Live SuperWorld WS roundtrip failed",
      );
    } finally {
      if (ws && !closedCleanly) {
        ws.close(1000, "live-smoke cleanup");
      }
      await target.dispose();
    }
  },
);

defineSuperCase(
  {
    id: "LIVE-08",
    feature: "LIVE-SMOKE",
    tier: "live-smoke",
    milestone: "m5",
    oracle: ["ORA-ACCESS-ACL", "ORA-LIVE-DEPLOY"],
    title: "Live id-explorer /version and / fail closed behind Cloudflare Access",
  },
  async (ctx) => {
    const target = getLiveContext().explorer();
    const cfClientId = process.env.CF_ACCESS_CLIENT_ID || "";
    const cfClientSecret = process.env.CF_ACCESS_CLIENT_SECRET || "";
    const hasServiceToken = cfClientId.length > 0 && cfClientSecret.length > 0;
    const explicitAuth = hasServiceToken || process.env.SUPER_E2E_EXPLORER_AUTHENTICATED === "1";
    const reqHeaders = hasServiceToken
      ? {
          "CF-Access-Client-Id": cfClientId,
          "CF-Access-Client-Secret": cfClientSecret,
        }
      : undefined;
    try {
      const verRes = await httpFetch(target, "/version", {
        method: "GET",
        redirect: "manual",
        ...(reqHeaders ? { headers: reqHeaders } : {}),
      });
      const rootRes = await httpFetch(target, "/", {
        method: "GET",
        redirect: "manual",
        ...(reqHeaders ? { headers: reqHeaders } : {}),
      });
      ctx.assert.equal(verRes.status, rootRes.status);

      if (!explicitAuth) {
        // Fail closed: unauthenticated requests MUST redirect to Cloudflare Access (never admit 200).
        ctx.assert.equal(verRes.status, 302, `Expected unauthenticated /version to redirect 302 to Cloudflare Access, got ${verRes.status}`);
        for (const res of [verRes, rootRes]) {
          ctx.assert.equal(res.status, 302);
          const location = res.headers.get("location") || "";
          const wwwAuth = res.headers.get("www-authenticate") || "";
          const locUrl = new URL(location);
          ctx.assert.match(locUrl.hostname, CF_ACCESS_HOST_RE);
          ctx.assert.match(wwwAuth, CF_ACCESS_CHALLENGE_RE);
          ctx.assert.match(res.headers.get("cache-control") || "", /\bno-store\b/i);
          const isAccessRedirect =
            res.status === 302 &&
            CF_ACCESS_HOST_RE.test(locUrl.hostname) &&
            CF_ACCESS_CHALLENGE_RE.test(wwwAuth);
          ctx.assertOracle(
            "ORA-ACCESS-ACL",
            { authorized: false, admitted: !isAccessRedirect },
            "Live id-explorer Access redirect check failed",
          );
        }
      } else {
        ctx.assert.equal(verRes.status, 200);
        const verBody = await verRes.json();
        ctx.assert.equal(verBody.ok, true);
        ctx.assert.equal(verBody.service, "id-explorer");
        ctx.assert.equal(typeof verBody.version === "string" && verBody.version.length > 0, true);
        ctx.assertOracle(
          "ORA-LIVE-DEPLOY",
          { versionStatus: verRes.status, versionJson: verBody },
          "Authenticated live id-explorer /version check failed",
        );

        ctx.assert.equal(rootRes.status, 200);
        ctx.assert.match(rootRes.headers.get("content-type") || "", /text\/html/i);
        ctx.assertOracle(
          "ORA-LIVE-DEPLOY",
          { pageStatus: rootRes.status },
          "Authenticated live id-explorer root check failed",
        );
      }
    } finally {
      await target.dispose();
    }
  },
);

defineSuperCase(
  {
    id: "LIVE-09",
    feature: "LIVE-SMOKE",
    tier: "live-smoke",
    milestone: "m5",
    oracle: ["ORA-ACCESS-ACL"],
    title: "Live server-only modules return 404 and forged signed R2 URLs fail closed",
  },
  async (ctx) => {
    const target = getLiveContext().launchpad();
    try {
      for (const path of ["/try/super/world.mjs", "/try/super/shop-server.mjs"]) {
        const res = await httpFetch(target, path, {
          method: "GET",
          redirect: "manual",
        });
        ctx.assert.equal(res.status, 404);
        ctx.assert.equal(res.headers.get("x-content-type-options"), "nosniff");
        ctx.assert.equal(res.headers.get("cache-control"), "private, no-store");
        ctx.assertOracle(
          "ORA-ACCESS-ACL",
          { authorized: false, admitted: res.status === 200, status: res.status },
          `Server-only module ${path} must return 404`,
        );
      }

      const signedRes = await httpFetch(
        target,
        `/try/r2/signed/blob/nonexistent?exp=9999999999&sig=${"0".repeat(64)}`,
        {
          method: "GET",
          redirect: "manual",
        },
      );
      ctx.assert.equal(signedRes.headers.get("cache-control"), "private, no-store");
      ctx.assert.equal(signedRes.headers.get("x-content-type-options"), "nosniff");
      ctx.assert.match(signedRes.headers.get("content-security-policy") || "", /default-src\s+'none'/i);

      const signedBody = await signedRes.json();
      if (signedRes.status === 503) {
        ctx.assert.equal(signedRes.status, 503);
        ctx.assert.equal(signedBody.error, "signed_urls_unconfigured");
      } else {
        ctx.assert.equal(signedRes.status, 403);
        ctx.assert.equal(typeof signedBody.error === "string" && signedBody.error.length > 0, true);
        ctx.assertOracle(
          "ORA-ACCESS-ACL",
          { authorized: false, admitted: signedRes.status === 200, status: signedRes.status },
          "Forged signed R2 URL was not rejected with 403",
        );
      }
    } finally {
      await target.dispose();
    }
  },
);

defineSuperCase(
  {
    id: "LIVE-10",
    feature: "LIVE-SMOKE",
    tier: "live-smoke",
    milestone: "m5",
    oracle: ["ORA-LIVE-DEPLOY", "ORA-A11Y-MOBILE"],
    title: "Live Playwright Chromium render of /try/super/ has zero errors, visible world, and landmarks",
  },
  async (ctx) => {
    const { cfg, launchpad } = getLiveContext();
    const target = launchpad();
    const browserName = cfg.browsers[0] || "chromium";
    let session = null;
    try {
      session = await openBrowserSession(target, {
        browser: browserName,
        viewport: { width: 1280, height: 800 },
        defaultTimeoutMs: 15000,
      });
      const navRes = await session.goto("/try/super/", { waitUntil: "domcontentloaded" });
      ctx.assert.notEqual(navRes, null);
      ctx.assert.equal(navRes.status(), 200);

      const canvas = session.page.locator("#world");
      const hud = session.page.locator("#hud");
      const room = session.page.locator("#room");
      const status = session.page.locator("#status");

      await canvas.waitFor({ state: "visible" });
      await hud.waitFor({ state: "visible" });
      await room.waitFor({ state: "visible" });
      await status.filter({ hasText: /● Online · \d+/ }).waitFor({ timeout: 15000 });

      const canvasBox = await canvas.boundingBox();
      ctx.assert.equal(Boolean(canvasBox && canvasBox.width > 0 && canvasBox.height > 0), true);
      ctx.assert.equal((await room.textContent())?.trim(), "Reception");
      const statusText = ((await status.textContent()) || "").trim();
      ctx.assert.match(statusText, /● Online · \d+/);

      const metrics = await session.page.evaluate(() => {
        const landmarks = document.querySelectorAll(
          "header, footer, nav, main, aside, [role='banner'], [role='contentinfo'], [role='navigation'], [role='main'], [role='status'], [role='log']",
        );
        const hudControls = ["#talk", "#settings", "#menu"].map((sel) => document.querySelector(sel));
        const controlsVisible = hudControls.every((el) => {
          if (!el) return false;
          const style = window.getComputedStyle(el);
          const rect = el.getBoundingClientRect();
          return style.display !== "none" && style.visibility !== "hidden" && rect.width > 0 && rect.height > 0;
        });
        return {
          landmarksCount: landmarks.length,
          scrollWidth: document.documentElement.scrollWidth,
          innerWidth: window.innerWidth,
          controlsVisible,
        };
      });

      ctx.assert.deepEqual(session.pageErrors, []);
      ctx.assert.deepEqual(session.consoleErrors, []);
      ctx.assert.deepEqual(session.failedAssets, []);
      ctx.assert.equal(metrics.controlsVisible, true);

      ctx.assertOracle(
        "ORA-LIVE-DEPLOY",
        {
          pageStatus: navRes.status(),
          assetErrors: session.failedAssets,
          wsRoundtripOk: /● Online · \d+/.test(statusText),
        },
        "Live Chromium /try/super/ render failed deploy smoke checks",
      );
      ctx.assertOracle(
        "ORA-A11Y-MOBILE",
        {
          landmarksCount: metrics.landmarksCount,
          scrollWidth: metrics.scrollWidth,
          innerWidth: metrics.innerWidth,
          controlsVisible: metrics.controlsVisible,
        },
        "Live Chromium /try/super/ layout or landmark checks failed",
      );
    } finally {
      if (session) {
        await session.close();
      }
      await target.dispose();
    }
  },
);
