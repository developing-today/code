// Tests for R5-M4: shared app shell, public.ts /try/super/ & manifest rewriting,
// same-tab Launchpad links, sibling HTML mobile/copy invariants, and CI gate.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";

import { SHELL_APPS, isCurrentPath, mountShell, shouldMountShell, syncStateLabel } from "../community/shell.mjs";
import { conversationURL, discussionURL } from "../community/discussion.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
const origin = "https://id.test";

const read = (rel) => readFileSync(new URL("../" + rel, import.meta.url), "utf8");
const readRepo = (rel) => readFileSync(new URL("../../../" + rel, import.meta.url), "utf8");

async function makeWorker(t, fixtures = new Map(), { passThroughStarter = false } = {}) {
  const plugins = passThroughStarter
    ? [
        {
          name: "passthrough-starter",
          setup(b) {
            b.onResolve({ filter: /^\.\/starter$/ }, () => ({ path: "starter-stub", namespace: "stub" }));
            b.onLoad({ filter: /.*/, namespace: "stub" }, () => ({
              contents:
                "export async function starterResponse(request, assets) { const r = await assets.fetch(request); return new Response(r.body, { status: r.status, statusText: r.statusText, headers: new Headers(r.headers) }); } " +
                // The shell-only fixture must never retrieve cartridge bytes.
                // Production resolver tests use the real starter module.
                "export async function fetchPinnedVendoredRomBytes() { throw new Error('Unexpected vendored ROM fetch in shell fixture'); }",
              loader: "js",
            }));
          },
        },
      ]
    : [];
  const { outputFiles } = await build({
    absWorkingDir: fileURLToPath(new URL("..", import.meta.url)),
    entryPoints: ["src/public.ts"],
    format: "esm",
    bundle: true,
    write: false,
    external: ["cloudflare:*", "node:*"],
    plugins,
  });
  const options = {
    cf: {},
    workers: [
      {
        name: "launchpad-shell-test",
        modules: [{ type: "ESModule", path: "public.mjs", contents: outputFiles[0].text }],
        compatibilityDate: "2026-10-01",
        compatibilityFlags: ["nodejs_compat"],
        durableObjects: { STORE: { className: "PublicLaunchpad", useSQLite: true } },
        serviceBindings: {
          STARTER: (req) => {
            const p = new URL(req.url).pathname;
            const entry = fixtures.get(p);
            if (entry) {
              return new Response(entry.body, { status: entry.status ?? 200, headers: entry.headers });
            }
            return new Response(
              '<!doctype html><html><head><meta charset="utf-8"><title>Stub</title></head><body><div id="notice"></div><a href="/try/store/">Back</a></body></html>',
              { headers: { "content-type": "text/html; charset=utf-8" } },
            );
          },
        },
        d1Databases: { GRAPH: "graph-shell-test" },
        r2Buckets: ["PACKAGES", "GRAPH_BLOBS"],
      },
    ],
  };
  const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  t.after(() => mf.dispose());
  return mf;
}

function fakeDom({ bodyAttrs = {}, hasHud = false } = {}) {
  const listeners = new Map();
  const attrs = new Map(Object.entries(bodyAttrs));
  const prepended = [];
  const badges = [];

  function makeEl(tag) {
    const elAttrs = new Map();
    const children = [];
    const el = {
      tagName: tag.toUpperCase(),
      className: "",
      id: "",
      href: "",
      type: "",
      textContent: "",
      dataset: {},
      children,
      setAttribute(k, v) {
        const str = String(v);
        elAttrs.set(k, str);
        if (k.startsWith("data-")) {
          const camel = k.slice(5).replace(/-([a-z])/g, (_, c) => c.toUpperCase());
          el.dataset[camel] = str;
        }
        if (k === "data-id-sync-badge") badges.push(el);
      },
      getAttribute(k) {
        return elAttrs.has(k) ? elAttrs.get(k) : null;
      },
      hasAttribute(k) {
        return elAttrs.has(k);
      },
      append(...nodes) {
        children.push(...nodes);
      },
      addEventListener(type, fn) {
        const list = listeners.get(el) ?? new Map();
        const fns = list.get(type) ?? [];
        fns.push(fn);
        list.set(type, fns);
        listeners.set(el, list);
      },
    };
    return el;
  }

  const body = {
    hasAttribute: (k) => attrs.has(k),
    getAttribute: (k) => (attrs.has(k) ? attrs.get(k) : null),
    prepend: (node) => prepended.unshift(node),
    append: (node) => prepended.push(node),
  };

  const doc = {
    body,
    readyState: "complete",
    createElement: makeEl,
    querySelector(sel) {
      if (sel === "#hud") return hasHud ? { id: "hud" } : null;
      if (sel === ".id-shell") return prepended.find((n) => n.className === "id-shell") ?? null;
      return null;
    },
    querySelectorAll(sel) {
      if (sel === "[data-id-sync-badge]") return badges;
      return [];
    },
  };

  const winListeners = new Map();
  const win = {
    location: { pathname: "/try/graph/" },
    addEventListener(type, fn) {
      const arr = winListeners.get(type) ?? [];
      arr.push(fn);
      winListeners.set(type, arr);
    },
    dispatchEvent(evt) {
      for (const fn of winListeners.get(evt.type) ?? []) fn(evt);
    },
  };

  return { doc, win, prepended, badges, makeEl };
}

test("oracle: /try/super/ HTML rewrite is unpersonalized, preserves strict style-src 'self', injects shell+appearance+manifest, and leaves non-HTML assets untouched", async (t) => {
  const superHtml = read("super/index.html");
  const superAsset = "export const version = 42;\n";
  const mf = await makeWorker(
    t,
    new Map([
      [
        "/try/super/",
        { body: superHtml, headers: { "content-type": "text/html; charset=utf-8" } },
      ],
      [
        "/try/super/sample.mjs",
        { body: superAsset, headers: { "content-type": "text/javascript; charset=utf-8" } },
      ],
    ]),
  );

  // Oracle 1: HTML rewrite adds shell/appearance/manifest, sets data-shell-mode="super",
  // keeps style-src 'self' with no 'unsafe-inline', does not personalize (no Vary: Cookie/Authorization),
  // and does not inject dock.mjs, panel.mjs, or private-saves.*.
  const htmlRes = await mf.dispatchFetch(origin + "/try/super/", {
    headers: { cookie: "id_session=fake-should-not-personalize" },
  });
  assert.equal(htmlRes.status, 200);
  const csp = htmlRes.headers.get("content-security-policy") ?? "";
  assert.match(csp, /style-src 'self'/);
  assert.doesNotMatch(csp, /style-src[^;]*'unsafe-inline'/);
  assert.match(csp, /manifest-src 'self'/);
  const vary = (htmlRes.headers.get("vary") ?? "").toLowerCase();
  assert.doesNotMatch(vary, /\b(cookie|authorization)\b/);

  const body = await htmlRes.text();
  assert.match(body, /data-people="1"/);
  assert.match(body, /data-private-saves="1"/);
  assert.match(body, /data-shell-mode="super"/);
  assert.equal((body.match(/<link\b[^>]*rel="manifest"/gi) ?? []).length, 1);
  assert.match(body, /href="\/try\/store\/manifest\.webmanifest"/);
  assert.match(body, /href="\/try\/community\/appearance\.css"/);
  assert.match(body, /blocking="render" src="\/try\/community\/appearance\.mjs"/);
  assert.match(body, /href="\/try\/community\/shell\.css"/);
  assert.match(body, /src="\/try\/community\/shell\.mjs"/);
  assert.doesNotMatch(body, /community\/dock\.mjs|community\/panel\.mjs|community\/private-saves\.(css|mjs)/);

  // Oracle 2: Non-HTML /try/super/*.mjs passes through byte-for-byte untouched.
  const jsRes = await mf.dispatchFetch(origin + "/try/super/sample.mjs");
  assert.equal(jsRes.status, 200);
  assert.equal(await jsRes.text(), superAsset);
});

test("oracle: public.ts preserves same-tab /try/store/ links, adds /try/super/ to nav.graph-links, deduplicates manifest, skips strict localOnly pages, and updates #hosted-note", async (t) => {
  const tablesHtml = read("tables/index.html");
  const withManifest =
    '<!doctype html><html><head><meta charset="utf-8"><link rel="manifest" href="/try/store/manifest.webmanifest"><title>Already</title></head><body><a href="/try/store/">Home</a></body></html>';
  const mf = await makeWorker(
    t,
    new Map([
      ["/try/store/", { body: '<!doctype html><html><head><meta charset="utf-8"><title>Store</title></head><body><div id="notice"></div></body></html>', headers: { "content-type": "text/html; charset=utf-8" } }],
      ["/try/pages/", { body: withManifest, headers: { "content-type": "text/html; charset=utf-8" } }],
      ["/try/tables/", { body: tablesHtml, headers: { "content-type": "text/html; charset=utf-8" } }],
    ]),
  );

  const storeRes = await mf.dispatchFetch(origin + "/try/store/");
  const storeHtml = await storeRes.text();
  assert.match(storeRes.headers.get("content-security-policy") ?? "", /manifest-src 'self'/);
  assert.match(storeHtml, /<nav class="graph-links"[^>]*>[\s\S]*?<a href="\/try\/super\/">Super<\/a>/);
  assert.equal((storeHtml.match(/<link\b[^>]*rel="manifest"/gi) ?? []).length, 1);
  assert.match(storeHtml, /community\/shell\.css/);
  assert.match(storeHtml, /community\/shell\.mjs/);

  const pagesRes = await mf.dispatchFetch(origin + "/try/pages/");
  const pagesHtml = await pagesRes.text();
  assert.equal((pagesHtml.match(/<link\b[^>]*rel="manifest"/gi) ?? []).length, 1, "must not duplicate existing manifest");
  assert.match(pagesRes.headers.get("content-security-policy") ?? "", /manifest-src 'self'/);
  const storeAnchor = pagesHtml.match(/<a\b[^>]*href="[^"]*\/try\/store\/[^"]*"[^>]*>/);
  assert.ok(storeAnchor);
  assert.doesNotMatch(storeAnchor[0], /target="_blank"/);

  // Strict connect-src 'none' localOnly page skips manifest & shell injection.
  const tablesRes = await mf.dispatchFetch(origin + "/try/tables/");
  const tablesOut = await tablesRes.text();
  assert.doesNotMatch(tablesOut, /community\/shell\.(css|mjs)/);
  assert.doesNotMatch(tablesOut, /rel="manifest"/);

  // #hosted-note wording updated in public.ts source.
  const publicTs = read("src/public.ts");
  assert.doesNotMatch(publicTs, /Your work stays on this device unless you export or publish it\./);
  assert.match(publicTs, /cached locally for fast offline access and syncs to Cloudflare/i);
});

test("oracle: public.ts rewrites #hosted-note on GET /try/, handles rel token lists and manifest-src CSP edge cases, sets target=_top for cabinet /try/store/ links, and marks /try/live/races/ data-shell-mode=race", async (t) => {
  const everydayHtml =
    '<!doctype html><html><head><meta charset="utf-8"><title>Everyday</title></head><body><p id="hosted-note">Your work stays on this device unless you export or publish it.</p><a href="/try/store/">Launchpad</a></body></html>';
  const tokenManifestHtml =
    '<!doctype html><html><head><meta charset="utf-8"><link rel="shortcut icon manifest" href="/try/store/manifest.webmanifest"><title>Token</title></head><body><a href="/try/store/">Home</a></body></html>';
  const plainHtml =
    '<!doctype html><html><head><meta charset="utf-8"><title>Plain</title></head><body><a href="/try/store/">Launchpad</a><a href="/try/store/index.html">Launchpad Index</a><a href="/try/store">Launchpad Bare</a></body></html>';
  const superNoneHtml = read("super/index.html");
  const superMetaNoneHtml = superNoneHtml.replace(
    "</head>",
    '<meta http-equiv="Content-Security-Policy" content="default-src \'self\'; manifest-src \'none\'"></head>',
  );
  const racesHtml = read("live/races/index.html");

  const metaNoneHtml =
    '<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src \'self\'; MANIFEST-SRC \'none\';"><title>MetaNone</title></head><body><a href="/try/store/">Launchpad</a></body></html>';
  const mf = await makeWorker(
    t,
    new Map([
      ["/try/", { body: everydayHtml, headers: { "content-type": "text/html; charset=utf-8" } }],
      ["/try/pages/", { body: tokenManifestHtml, headers: { "content-type": "text/html; charset=utf-8" } }],
      ["/try/reach/", { body: metaNoneHtml, headers: { "content-type": "text/html; charset=utf-8" } }],
      ["/try/player/", { body: plainHtml, headers: { "content-type": "text/html; charset=utf-8" } }],
      ["/try/super/", { body: superMetaNoneHtml, headers: { "content-type": "text/html; charset=utf-8" } }],
      ["/try/live/races/", { body: racesHtml, headers: { "content-type": "text/html; charset=utf-8" } }],
      ["/try/live/races-other/", { body: racesHtml, headers: { "content-type": "text/html; charset=utf-8" } }],
    ]),
  );

  // GET /try/ rewrites #hosted-note with honest cloud-sync + local-cache wording.
  const tryRes = await mf.dispatchFetch(origin + "/try/");
  assert.equal(tryRes.status, 200);
  const tryHtml = await tryRes.text();
  assert.doesNotMatch(tryHtml, /Your work stays on this device unless you export or publish it\./);
  assert.match(tryHtml, /id="hosted-note"[\s\S]*cached locally for fast offline access and syncs to Cloudflare/i);

  // Top-level GET /try/?dns=here does NOT force target on /try/store/ links.
  const dnsRes = await mf.dispatchFetch(origin + "/try/?dns=here");
  const dnsHtml = await dnsRes.text();
  const dnsAnchor = dnsHtml.match(/<a\b[^>]*href="[^"]*\/try\/store\/[^"]*"[^>]*>/);
  assert.ok(dnsAnchor);
  assert.doesNotMatch(dnsAnchor[0], /\btarget=/i);

  // rel="shortcut icon manifest" is detected as existing manifest (no duplicate).
  const pagesRes = await mf.dispatchFetch(origin + "/try/pages/");
  const pagesCsp = pagesRes.headers.get("content-security-policy") ?? "";
  assert.doesNotMatch(pagesCsp, /;\s*;/);
  assert.match(pagesCsp, /;\s*manifest-src 'self'/);
  const pagesHtml = await pagesRes.text();
  const manifestLinks = pagesHtml.match(/<link\b[^>]*rel="[^"]*\bmanifest\b[^"]*"[^>]*>/gi) ?? [];
  assert.equal(manifestLinks.length, 1, "rel token list containing manifest must not be duplicated");

  // <meta> manifest-src 'none' skips injecting <link rel="manifest"> through real starterResponse.
  const metaReachRes = await mf.dispatchFetch(origin + "/try/reach/");
  assert.doesNotMatch(await metaReachRes.text(), /<link\b[^>]*rel="[^"]*\bmanifest\b/i);

  // /try/super/ HTML with <meta> manifest-src 'none' skips injecting <link rel="manifest">.
  const superMetaRes = await mf.dispatchFetch(origin + "/try/super/");
  assert.doesNotMatch(await superMetaRes.text(), /<link\b[^>]*rel="[^"]*\bmanifest\b/i);

  // cabinet=1 iframe sets target="_top" on /try/store/, /try/store/index.html, and /try/store links.
  const cabRes = await mf.dispatchFetch(origin + "/try/player/?cabinet=1");
  const cabHtml = await cabRes.text();
  for (const label of ["Launchpad", "Launchpad Index", "Launchpad Bare"]) {
    const m = cabHtml.match(new RegExp(`<a\\b[^>]*>${label}</a>`));
    assert.ok(m, `missing anchor ${label}`);
    assert.match(m[0], /\btarget="_top"/, `${label} must get target="_top" inside cabinet=1`);
  }
  const topPlayerHtml = await (await mf.dispatchFetch(origin + "/try/player/")).text();
  for (const label of ["Launchpad", "Launchpad Index", "Launchpad Bare"]) {
    const m = topPlayerHtml.match(new RegExp(`<a\\b[^>]*>${label}</a>`));
    assert.ok(m, `missing top-level anchor ${label}`);
    assert.doesNotMatch(m[0], /\btarget=/i, `top-level ${label} must not force target`);
  }

  // /try/live/races/ carries data-shell-mode="race", while /try/live/races-other/ does not.
  const raceRes = await mf.dispatchFetch(origin + "/try/live/races/");
  const raceHtml = await raceRes.text();
  assert.match(raceHtml, /<body\b[^>]*data-shell-mode="race"/);
  const raceOtherRes = await mf.dispatchFetch(origin + "/try/live/races-other/");
  const raceOtherHtml = await raceOtherRes.text();
  assert.doesNotMatch(raceOtherHtml, /data-shell-mode="race"/);

  // Also test real src/public.ts HTTP CSP header handling when upstream sends trailing semicolon or manifest-src 'none'.
  const cspMf = await makeWorker(
    t,
    new Map([
      [
        "/try/pages/",
        {
          body: tokenManifestHtml,
          headers: {
            "content-type": "text/html; charset=utf-8",
            "content-security-policy": "default-src 'self'; script-src 'self'; ",
          },
        },
      ],
      [
        "/try/reach/",
        {
          body: plainHtml,
          headers: {
            "content-type": "text/html; charset=utf-8",
            "content-security-policy": "default-src 'self'; MANIFEST-SRC 'none';",
          },
        },
      ],
      [
        "/try/super/",
        {
          body: superNoneHtml,
          headers: {
            "content-type": "text/html; charset=utf-8",
            "content-security-policy": "default-src 'self'; style-src 'self'; manifest-src 'none'",
          },
        },
      ],
    ]),
    { passThroughStarter: true },
  );

  const trailCsp = (await cspMf.dispatchFetch(origin + "/try/pages/")).headers.get("content-security-policy") ?? "";
  assert.doesNotMatch(trailCsp, /;\s*;/);
  assert.match(trailCsp, /;\s*manifest-src 'self'/);

  const reachRes = await cspMf.dispatchFetch(origin + "/try/reach/");
  const reachCsp = reachRes.headers.get("content-security-policy") ?? "";
  assert.match(reachCsp, /MANIFEST-SRC 'none'/);
  assert.doesNotMatch(reachCsp, /manifest-src 'self'/i);
  assert.doesNotMatch(await reachRes.text(), /<link\b[^>]*rel="[^"]*\bmanifest\b/i);

  const superRes = await cspMf.dispatchFetch(origin + "/try/super/");
  const superCsp = superRes.headers.get("content-security-policy") ?? "";
  assert.match(superCsp, /manifest-src 'none'/i);
  assert.doesNotMatch(superCsp, /manifest-src 'self'/i);
  assert.doesNotMatch(await superRes.text(), /<link\b[^>]*rel="[^"]*\bmanifest\b/i);
});

test("oracle: community/palette.mjs includes /try/super/ and CI gate runs super/*.test.mjs", () => {
  const paletteSrc = read("community/palette.mjs");
  assert.match(paletteSrc, /href:\s*"\/try\/super\/"/);
  assert.match(paletteSrc, /id:\s*"nav-super"/);

  const workflow = readRepo(".github/workflows/id-explorer-deploy.yml");
  assert.match(workflow, /for file in test\/\*\.test\.mjs super\/\*\.test\.mjs/);
  assert.ok(workflow.includes('node --experimental-transform-types --test "${remaining[@]}"'));
});

test("oracle: all 15 owned HTML pages declare viewport-fit=cover, avoid stale local-only copy, preserve offline self-contained pages, and expose expected nav links", () => {
  const htmlFiles = [
    "crew/index.html",
    "graph/index.html",
    "haven/index.html",
    "live/races/index.html",
    "pages/index.html",
    "platforms/index.html",
    "reach/index.html",
    "realms/index.html",
    "realms/expedition.html",
    "realms/hollow.html",
    "services/atlas-notes/index.html",
    "services/meeting-planner/index.html",
    "signal/index.html",
    "starter/index.html",
    "tables/index.html",
  ];
  for (const rel of htmlFiles) {
    const html = read(rel);
    assert.match(html, /viewport-fit=cover/, `${rel} must include viewport-fit=cover`);
    assert.doesNotMatch(
      html,
      /Local collection|Local until you publish|Your work stays in this browser profile/i,
      `${rel} must not contain stale local-only copy`,
    );
  }

  const platforms = read("platforms/index.html");
  assert.match(platforms, /<header>[\s\S]*<a href="\/try\/store\/">Back to Launchpad<\/a>[\s\S]*<a href="\/try\/super\/">Super<\/a>[\s\S]*<small id="target">Launchpad<\/small>[\s\S]*<\/header>/);

  const races = read("live/races/index.html");
  assert.match(races, /<header>[\s\S]*<a href="\/try\/store\/">Launchpad<\/a>[\s\S]*<a href="\/try\/super\/">Super<\/a>[\s\S]*<\/header>/);

  // Offline downloadable apps must not hardcode external /try/community/ tags.
  for (const rel of ["haven/index.html", "crew/index.html", "signal/index.html", "tables/index.html"]) {
    const html = read(rel);
    assert.doesNotMatch(html, /<link\b[^>]*href="\/try\//i, `${rel} must not hardcode external /try/ stylesheet`);
    assert.doesNotMatch(html, /<script\b[^>]*src="\/try\//i, `${rel} must not hardcode external /try/ script`);
  }

  // Honest sync copy: graph/ and realms/party.mjs do not auto-sync to Cloudflare.
  const graphHtml = read("graph/index.html");
  assert.doesNotMatch(
    graphHtml,
    /Cached locally for offline access\. Syncs to Cloudflare/i,
  );
  assert.match(
    graphHtml,
    /<span data-id-sync-badge data-state="local-cache">In this tab<\/span>/,
  );
  assert.doesNotMatch(
    read("realms/index.html"),
    /You control time; saves\s+cache locally and sync to Cloudflare/i,
  );
  assert.doesNotMatch(
    read("realms/party.mjs"),
    /cached locally; syncs on Launchpad/i,
  );
  assert.match(read("realms/party.mjs"), /saved locally in this browser/i);

  // atlas-notes/theme.css respects light/dark tokens and scopes status/alert selectors to main.
  const atlasTheme = read("services/atlas-notes/theme.css");
  assert.match(atlasTheme, /color-scheme:\s*var\(--id-scheme,\s*dark\)/);
  assert.match(atlasTheme, /main\s+\[role="status"\]:not\(:empty\)/);
  assert.match(atlasTheme, /main\s+\[role="alert"\]:not\(:empty\)/);
  assert.match(atlasTheme, /color:\s*var\(--id-danger,\s*#ffbc95\)/);
  assert.doesNotMatch(atlasTheme, /(?:^|\n)\s*\[role="(?:status|alert)"\]/);
  const shellCss = read("community/shell.css");
  assert.match(shellCss, /\.id-shell-sync\s*\{[^}]*\bmargin:\s*0;/);
});

test("oracle: community/shell.mjs handles sync states safely via textContent and opts out on Super/cabinet hosts", () => {
  assert.ok(SHELL_APPS.some((a) => a.href === "/try/super/"));
  assert.ok(SHELL_APPS.some((a) => a.href === "/try/community/"));

  assert.deepEqual(syncStateLabel({ state: "synced" }), { state: "synced", text: "Synced to Cloudflare" });
  assert.deepEqual(syncStateLabel({ state: "uploading", pending: 3 }), { state: "uploading", text: "Uploading (3)…" });
  assert.deepEqual(syncStateLabel({ state: "queued", pending: 2 }), {
    state: "queued",
    text: "Queued offline (2) · syncing",
  });
  assert.deepEqual(syncStateLabel({ state: "offline", pending: 5 }), {
    state: "offline",
    text: "Offline (5) · queued locally",
  });
  assert.deepEqual(syncStateLabel({ state: "local-cache" }), { state: "local-cache", text: "Cached locally" });
  assert.deepEqual(syncStateLabel({ state: "mystery-state" }), { state: "local-cache", text: "Cached locally" });

  // Normal host mounts shell once (idempotent) and updates badge via textContent on id-sync-state.
  const normal = fakeDom();
  assert.equal(shouldMountShell(normal.doc), true);
  const first = mountShell({ document: normal.doc, window: normal.win, pathname: "/try/graph/" });
  assert.ok(first);
  const second = mountShell({ document: normal.doc, window: normal.win, pathname: "/try/graph/" });
  assert.equal(second, first);
  assert.equal(normal.prepended.length, 1);

  const profileLink = first.children.flatMap((c) => c.children).find((el) => el.className === "id-shell-profile");
  assert.equal(profileLink.href, "/try/community/");

  const xss = '<img src=x onerror=alert(1)>';
  normal.win.dispatchEvent({ type: "id-sync-state", detail: { state: "synced", label: xss } });
  assert.equal(normal.badges[0].dataset.state, "synced");
  assert.equal(normal.badges[0].textContent, xss);

  // Super and cabinet hosts must opt out of mounting a second top bar, yet still listen for sync events.
  const superDom = fakeDom({ bodyAttrs: { "data-shell-mode": "super" }, hasHud: true });
  const existingBadge = superDom.makeEl("span");
  existingBadge.setAttribute("data-id-sync-badge", "");
  assert.equal(shouldMountShell(superDom.doc), false);
  assert.equal(mountShell({ document: superDom.doc, window: superDom.win }), null);
  assert.equal(superDom.prepended.length, 0);
  superDom.win.dispatchEvent({ type: "id-sync-state", detail: { state: "uploading", pending: 1 } });
  assert.equal(existingBadge.textContent, "Uploading (1)…");

  const cabinetDom = fakeDom({ bodyAttrs: { "data-cabinet": "1" } });
  assert.equal(shouldMountShell(cabinetDom.doc), false);
  assert.equal(mountShell({ document: cabinetDom.doc, window: cabinetDom.win }), null);
  assert.equal(cabinetDom.prepended.length, 0);

  const raceDom = fakeDom({ bodyAttrs: { "data-shell-mode": "race" } });
  assert.equal(shouldMountShell(raceDom.doc), false);
  assert.equal(mountShell({ document: raceDom.doc, window: raceDom.win }), null);
  assert.equal(raceDom.prepended.length, 0);

  // Surrogate-pair emoji truncation must never split a code point into lone surrogates.
  const emojis = "🚀".repeat(90);
  const emojiOut = syncStateLabel({ state: "synced", label: emojis });
  assert.equal(Array.from(emojiOut.text).length, 80);
  assert.ok(emojiOut.text.endsWith("…"));
  assert.doesNotMatch(emojiOut.text, /[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]/);

  // Bidi marks/overrides/isolates and C1 controls are stripped.
  assert.equal(
    syncStateLabel({ state: "synced", label: "Ok\u202Eevil\u2066test\u2069" }).text,
    "Okeviltest",
  );
  assert.equal(
    syncStateLabel({ state: "synced", label: "A\u200eB\u200fC\u061cD\u0085E\u009bF" }).text,
    "ABCDEF",
  );

  // Huge pending count clamps to "999999+".
  assert.deepEqual(syncStateLabel({ state: "uploading", pending: 1e300 }), {
    state: "uploading",
    text: "Uploading (999999+)…",
  });

  // isCurrentPath enforces segment boundaries.
  assert.equal(isCurrentPath("/try/player/replays/", "/try/player/replays/"), true);
  assert.equal(isCurrentPath("/try/player/replays/", "/try/player/replays"), true);
  assert.equal(isCurrentPath("/try/player/replays/", "/try/player/replays/123"), true);
  assert.equal(isCurrentPath("/try/player/replays/", "/try/player/replays-evil/"), false);
});

test("oracle: POST /try/store/auth forwards sec-fetch-site verbatim (never fabricated) through public.ts to real identity.mjs link-approve-same-machine gate", async (t) => {
  const { outputFiles } = await build({
    absWorkingDir: fileURLToPath(new URL("..", import.meta.url)),
    entryPoints: ["src/public.ts"],
    format: "esm",
    bundle: true,
    write: false,
    external: ["cloudflare:*", "node:*"],
  });
  const spyWrapper = `
import worker, { PublicLaunchpad as RealStore } from "./public.mjs";
export class PublicLaunchpad extends RealStore {
  async fetch(request) {
    const hasSite = request.headers.has("sec-fetch-site");
    const site = request.headers.get("sec-fetch-site");
    const res = await super.fetch(request);
    const out = new Headers(res.headers);
    out.set("x-test-saw-sec-fetch-site", hasSite ? site : "<absent>");
    return new Response(res.body, { status: res.status, statusText: res.statusText, headers: out });
  }
}
export default worker;
`;
  const options = {
    cf: {},
    workers: [
      {
        name: "launchpad-auth-sec-fetch-site-test",
        modules: [
          { type: "ESModule", path: "spy.mjs", contents: spyWrapper },
          { type: "ESModule", path: "public.mjs", contents: outputFiles[0].text },
        ],
        compatibilityDate: "2026-10-01",
        compatibilityFlags: ["nodejs_compat"],
        durableObjects: { STORE: { className: "PublicLaunchpad", useSQLite: true } },
        serviceBindings: {
          STARTER: () => new Response("not found", { status: 404 }),
        },
        d1Databases: { GRAPH: "graph-auth-test" },
        r2Buckets: ["PACKAGES", "GRAPH_BLOBS"],
      },
    ],
  };
  const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  t.after(() => mf.dispose());

  const send = async (secFetchSite) => {
    const body = JSON.stringify({ op: "link-approve-same-machine", confirm: false });
    const headers = {
      origin,
      "content-type": "application/json",
      "content-length": String(Buffer.byteLength(body)),
    };
    if (secFetchSite !== null) headers["sec-fetch-site"] = secFetchSite;
    const res = await mf.dispatchFetch(origin + "/try/store/auth", {
      method: "POST",
      headers,
      body,
    });
    return {
      status: res.status,
      saw: res.headers.get("x-test-saw-sec-fetch-site"),
      json: await res.json(),
    };
  };

  // same-origin is forwarded verbatim and passes identity.mjs sec-fetch-site gate (hits confirm check -> 400).
  const sameOrigin = await send("same-origin");
  assert.equal(sameOrigin.saw, "same-origin");
  assert.equal(sameOrigin.status, 400);
  assert.equal(sameOrigin.json.error, "Explicit confirmation is required.");

  // cross-site is forwarded verbatim (never rewritten to same-origin) and rejected 403 by identity.mjs.
  const crossSite = await send("cross-site");
  assert.equal(crossSite.saw, "cross-site");
  assert.equal(crossSite.status, 403);
  assert.equal(crossSite.json.error, "Same-origin approval required.");

  // Missing sec-fetch-site is omitted (never fabricated) and rejected 403 by identity.mjs.
  const absent = await send(null);
  assert.equal(absent.saw, "<absent>");
  assert.equal(absent.status, 403);
  assert.equal(absent.json.error, "Same-origin approval required.");
});

test("oracle (R5-M6 i3): data-discuss-app omits target=_blank on non-localOnly routes, keeps it on localOnly /try/tables/, and same-tab discussion navigation uses valid conversationURL/location.assign", async (t) => {
  const tablesHtml = read("tables/index.html");
  const reachHtml =
    '<!doctype html><html><head><meta charset="utf-8"><title>Reach</title></head><body><section id="crew"><div class="settings"></div></section></body></html>';
  const mf = await makeWorker(
    t,
    new Map([
      ["/try/reach/", { body: reachHtml, headers: { "content-type": "text/html; charset=utf-8" } }],
      ["/try/tables/", { body: tablesHtml, headers: { "content-type": "text/html; charset=utf-8" } }],
    ]),
  );

  // Non-localOnly route (/try/reach/): no target="_blank" or rel="noopener noreferrer" on data-discuss-app.
  const reachRes = await mf.dispatchFetch(origin + "/try/reach/");
  assert.equal(reachRes.status, 200);
  const reachOut = await reachRes.text();
  const reachAnchor = reachOut.match(/<a\b[^>]*data-discuss-app[^>]*>/);
  assert.ok(reachAnchor, "expected data-discuss-app link on /try/reach/");
  assert.match(reachAnchor[0], /href="\/try\/player\/\?app=irc&amp;room=links&amp;target=id%3Aapp%2Freach"/);
  assert.doesNotMatch(reachAnchor[0], /target="_blank"|rel="noopener noreferrer"/);

  // Strict localOnly route (/try/tables/, connect-src 'none'): keeps target="_blank" rel="noopener noreferrer".
  const tablesRes = await mf.dispatchFetch(origin + "/try/tables/");
  assert.equal(tablesRes.status, 200);
  const tablesOut = await tablesRes.text();
  const tablesAnchor = tablesOut.match(/<a\b[^>]*data-discuss-app[^>]*>/);
  assert.ok(tablesAnchor, "expected data-discuss-app link on /try/tables/");
  assert.match(tablesAnchor[0], /target="_blank"/);
  assert.match(tablesAnchor[0], /rel="noopener noreferrer"/);
  assert.match(tablesAnchor[0], /href="\/try\/player\/\?app=irc&amp;room=links&amp;target=id%3Aapp%2Ftables"/);

  // graph/app.mjs conversationURL(room, id, forum) produces valid URLs while discussionURL(room, id, forum) throws.
  const sampleId = "content/raw-blake3-256." + "a".repeat(64);
  assert.throws(() => discussionURL("forum", sampleId, true));
  assert.equal(
    conversationURL("forum", sampleId, true),
    "/try/player/?app=forums&room=forum&thread=" + encodeURIComponent(sampleId),
  );
  assert.equal(
    conversationURL("general", sampleId, false),
    "/try/player/?app=irc&room=general&thread=" + encodeURIComponent(sampleId),
  );

  // Verify the 3 same-origin navigation call sites use location.assign and never window.open(..., "_blank").
  const linkedSrc = read("community/linked.mjs");
  const followSrc = read("community/follow.mjs");
  const graphAppSrc = read("graph/app.mjs");
  for (const [name, src] of [
    ["community/linked.mjs", linkedSrc],
    ["community/follow.mjs", followSrc],
    ["graph/app.mjs", graphAppSrc],
  ]) {
    assert.doesNotMatch(src, /window\.open\([^)]*_blank/, `${name} must not open same-origin links with _blank`);
    assert.match(src, /location\.assign\(/, `${name} should navigate same-origin links via location.assign`);
  }
  assert.match(graphAppSrc, /import\s*\{[^}]*\bconversationURL\b[^}]*\}\s*from\s*"\.\.\/community\/discussion\.mjs"/);
  assert.match(graphAppSrc, /location\.assign\(conversationURL\(hit\.room,\s*hit\.id,\s*hit\.room === "forum"\)\)/);
});
