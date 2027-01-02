import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
  PUBLISH_MEDIA_TIERS,
  generatePublishMediaTiers,
  renderMediaTierSpecs,
} from "../store/publish.mjs";

function loadStoreArtworkHelpers() {
  const storeSrc = readFileSync(new URL("../store/store.mjs", import.meta.url), "utf8");
  const start = storeSrc.indexOf("// BEGIN_GENRE_ARTWORK_HELPERS");
  const end = storeSrc.indexOf("// END_GENRE_ARTWORK_HELPERS", start);
  assert.ok(start >= 0 && end > start, "GENRE_ARTWORK_HELPERS markers must exist in store.mjs");
  const slice = storeSrc.slice(start, end);
  return new Function(
    `${slice}
    return {
      isSafeTryIconUrl,
      isSafeTryMediaResizeUrl,
      resolvePrimaryGenreSlug,
      genreFallbackIconUrl,
      artworkIconCandidates,
      appendArtworkIconChain,
      resolveStoreProgressiveMedia,
      bindArtworkMediaFallback,
      appendDetailVideoPreview,
    };`,
  )();
}

function makeFakeDomEl(tag, text = null, cls = "") {
  const el = {
    tagName: tag.toUpperCase(),
    className: cls || "",
    textContent: text ?? "",
    attrs: {},
    children: [],
    listeners: new Map(),
    isConnected: true,
    removed: false,
    setAttribute(k, v) { this.attrs[k] = String(v); },
    getAttribute(k) { return this.attrs[k] ?? null; },
    append(...nodes) { this.children.push(...nodes); },
    addEventListener(type, fn) { this.listeners.set(type, fn); },
    remove() { this.removed = true; this.isConnected = false; },
  };
  return el;
}

test("oracle: starter.ts handleMediaResize snaps tiers, checks cabinet-icons-<tier>.png first, and falls back to Cloudflare cf.image", async () => {
  const starterSrc = readFileSync(new URL("../src/starter.ts", import.meta.url), "utf8");
  // Verify TS source wires cabinet-icons-${tier}.png in both /try/store/media/ and /try/media/resize branches.
  assert.ok(
    starterSrc.includes("`/try/store/cabinet-icons/${id}-${tier}.png`"),
    "starter.ts /try/store/media/<id> must check /try/store/cabinet-icons/<id>-<tier>.png",
  );
  assert.ok(
    starterSrc.includes("`/try/store/cabinet-icons/${stemId}-${tier}.png`"),
    "starter.ts /try/media/resize must check /try/store/cabinet-icons/<id>-<tier>.png",
  );

  // Transpile the self-contained media-resize section of src/starter.ts directly via esbuild and execute it.
  const mediaStart = starterSrc.indexOf("const SAFE_MEDIA_SRC_RE");
  assert.ok(mediaStart >= 0, "SAFE_MEDIA_SRC_RE must exist in src/starter.ts");
  const mediaSlice = starterSrc.slice(mediaStart);
  const esbuild = await import("esbuild");
  const built = await esbuild.transform(mediaSlice, { loader: "ts", format: "esm" });
  const dataUrl = `data:text/javascript;base64,${Buffer.from(built.code).toString("base64")}`;
  const { snapMediaTier, handleMediaResize } = await import(dataUrl);

  // Tier snapping: 32 -> 32, 64 -> 64, 84 -> 128, 200 -> 256.
  assert.equal(snapMediaTier("24"), 32);
  assert.equal(snapMediaTier("32"), 32);
  assert.equal(snapMediaTier("64"), 64);
  assert.equal(snapMediaTier("84"), 128);
  assert.equal(snapMediaTier("128"), 128);
  assert.equal(snapMediaTier("200"), 256);

  // 1) /try/store/media/chess?w=64 hits /try/store/cabinet-icons/chess-64.png directly without cf.image resize.
  const fetched1 = [];
  const assets1 = {
    async fetch(req) {
      const u = new URL(req.url);
      fetched1.push({ path: u.pathname, cf: req.cf });
      if (u.pathname === "/try/store/cabinet-icons/chess-64.png") {
        return new Response("png64", { status: 200, headers: { "content-type": "image/png" } });
      }
      return new Response("Not Found", { status: 404 });
    },
  };
  const res1 = await handleMediaResize(new Request("https://developing.today/try/store/media/chess?w=64"), assets1);
  assert.equal(res1.status, 200);
  assert.equal(res1.headers.get("X-Media-Tier"), "64");
  assert.equal(await res1.text(), "png64");
  assert.equal(fetched1.length, 1);
  assert.equal(fetched1[0].path, "/try/store/cabinet-icons/chess-64.png");
  assert.equal(fetched1[0].cf, undefined, "pre-rendered tier must not invoke dynamic cf.image");

  // 2) /try/media/resize?src=/try/store/screenshots/chess.png&w=84 checks cabinet-icons/chess-128.png first.
  const fetched2 = [];
  const assets2 = {
    async fetch(req) {
      const u = new URL(req.url);
      fetched2.push(u.pathname);
      if (u.pathname === "/try/store/cabinet-icons/chess-128.png") {
        return new Response("png128", { status: 200, headers: { "content-type": "image/png" } });
      }
      return new Response("Not Found", { status: 404 });
    },
  };
  const res2 = await handleMediaResize(
    new Request("https://developing.today/try/media/resize?src=%2Ftry%2Fstore%2Fscreenshots%2Fchess.png&w=84"),
    assets2,
  );
  assert.equal(res2.status, 200);
  assert.equal(res2.headers.get("X-Media-Tier"), "128");
  assert.deepEqual(fetched2, ["/try/store/cabinet-icons/chess-128.png"]);

  // 3) When pre-rendered tiers are absent, falls back to origin screenshot with cf.image resize.
  const fetched3 = [];
  const assets3 = {
    async fetch(req) {
      const u = new URL(req.url);
      fetched3.push(u.pathname);
      if (u.pathname === "/try/store/screenshots/vault.png") {
        return new Response("origin-png", { status: 200, headers: { "content-type": "image/png" } });
      }
      return new Response("Not Found", { status: 404 });
    },
  };
  const res3 = await handleMediaResize(
    new Request("https://developing.today/try/media/resize?src=%2Ftry%2Fstore%2Fscreenshots%2Fvault.png&w=200"),
    assets3,
  );
  assert.equal(res3.status, 200);
  assert.equal(res3.headers.get("X-Media-Tier"), "256");
  assert.deepEqual(fetched3, [
    "/try/store/cabinet-icons/vault-256.png",
    "/try/store/screenshots/vault-256.png",
    "/try/store/screenshots/vault-256.webp",
    "/try/store/screenshots/vault.png",
  ]);

  // 4) Unsafe traversal paths are rejected with 400.
  const badRes = await handleMediaResize(
    new Request("https://developing.today/try/media/resize?src=/try/store/../secret.png&w=64"),
    assets3,
  );
  assert.equal(badRes.status, 400);
});

test("oracle: store.mjs renders detail <video> with MP4 + GIF/screenshot fallback, progressive card tiers, and store.css defines preview classes", (t) => {
  const helpers = loadStoreArtworkHelpers();
  const prevImage = Object.getOwnPropertyDescriptor(globalThis, "Image");
  t.after(() => {
    if (prevImage) Object.defineProperty(globalThis, "Image", prevImage);
    else delete globalThis.Image;
  });

  const item = {
    id: "pacifism",
    primaryGenre: "arcade",
    cabinetIcon: "/try/store/cabinet-icons/pacifism.svg",
    screenshot: "/try/store/screenshots/pacifism.png",
    demoGif: "/try/store/demos/pacifism.gif",
    demoMp4: "/try/store/demos/pacifism.mp4",
    mediaTiers: {
      thumb32: "/try/store/cabinet-icons/pacifism-32.png",
      mid64: "/try/store/cabinet-icons/pacifism-64.png",
      hi128: "/try/store/cabinet-icons/pacifism-128.png",
    },
  };

  const media = helpers.resolveStoreProgressiveMedia(item);
  assert.equal(media.demoMp4, "/try/store/demos/pacifism.mp4");
  assert.equal(media.poster, "/try/store/screenshots/pacifism.png");
  assert.equal(media.initialSrc, "/try/store/cabinet-icons/pacifism-32.png");
  assert.deepEqual(media.upgradeQueue, [
    "/try/store/cabinet-icons/pacifism-64.png",
    "/try/store/cabinet-icons/pacifism-128.png",
    "/try/store/screenshots/pacifism.png",
  ]);
  // First-frame (screenshot) appears before genre placeholder in fallbackChain.
  assert.ok(
    media.fallbackChain.indexOf("/try/store/screenshots/pacifism.png") <
      media.fallbackChain.indexOf("/try/store/cabinet-icons/genres/arcade.svg"),
    "first-frame screenshot must precede genre placeholder in fallbackChain",
  );

  // Detail <video class="detail-video-preview"> + <source type="video/mp4"> + graceful fallback to GIF -> screenshot.
  const detailArt = makeFakeDomEl("div");
  const video = helpers.appendDetailVideoPreview(detailArt, {
    demoMp4Url: media.demoMp4,
    posterUrl: media.poster,
    fallbackChain: media.detailChain,
    screenshotUrl: media.screenshot,
    demoGifUrl: media.demoGif,
    createEl: makeFakeDomEl,
  });
  assert.equal(video.tagName, "VIDEO");
  assert.equal(video.className, "detail-video-preview");
  assert.equal(video.autoplay, true);
  assert.equal(video.loop, true);
  assert.equal(video.muted, true);
  assert.equal(video.playsInline, true);
  assert.equal(video.poster, "/try/store/screenshots/pacifism.png");
  assert.equal(video.children[0].tagName, "SOURCE");
  assert.equal(video.children[0].src, "/try/store/demos/pacifism.mp4");
  assert.equal(video.children[0].type, "video/mp4");

  video.onerror();
  assert.equal(video.removed, true);
  const fallbackImg = detailArt.children.find((n) => n.tagName === "IMG");
  assert.ok(fallbackImg);
  assert.equal(fallbackImg.className, "detail-media-preview");
  assert.equal(fallbackImg.src, "/try/store/demos/pacifism.gif");
  fallbackImg.onerror();
  assert.equal(fallbackImg.src, "/try/store/screenshots/pacifism.png");

  // Card progressive upgrade: thumb32 -> mid64 -> hi128 -> screenshot on load.
  const preloads = [];
  globalThis.Image = class {
    src = "";
    onload = null;
    onerror = null;
    constructor() { preloads.push(this); }
  };
  const cardArt = makeFakeDomEl("div");
  const cardImg = makeFakeDomEl("img", null, "card-media-preview");
  helpers.bindArtworkMediaFallback(cardArt, cardImg, {
    small: true,
    mediaChain: media.fallbackChain,
    screenshotUrl: media.screenshot,
    demoGifUrl: media.demoGif,
    upgradeQueue: media.upgradeQueue,
  });
  assert.equal(cardImg.src, "/try/store/cabinet-icons/pacifism-32.png");
  cardImg.onload();
  assert.equal(preloads.length, 1);
  assert.equal(preloads[0].src, "/try/store/cabinet-icons/pacifism-64.png");
  preloads[0].onload();
  assert.equal(cardImg.src, "/try/store/cabinet-icons/pacifism-64.png");
  assert.equal(preloads[1].src, "/try/store/cabinet-icons/pacifism-128.png");
  preloads[1].onload();
  assert.equal(cardImg.src, "/try/store/cabinet-icons/pacifism-128.png");
  assert.equal(preloads[2].src, "/try/store/screenshots/pacifism.png");
  preloads[2].onload();
  assert.equal(cardImg.src, "/try/store/screenshots/pacifism.png");

  // CSS presence check in store.css.
  const css = readFileSync(new URL("../store/store.css", import.meta.url), "utf8");
  assert.ok(css.includes(".card-media-preview"), "store.css must define .card-media-preview");
  assert.ok(css.includes(".detail-media-preview"), "store.css must define .detail-media-preview");
  assert.ok(css.includes(".detail-video-preview"), "store.css must define .detail-video-preview");
});

test("oracle: publish.mjs generates low-res {32, 64, 128} progressive media tiers for published apps", async () => {
  assert.deepEqual(PUBLISH_MEDIA_TIERS, [32, 64, 128]);

  const specBySrc = renderMediaTierSpecs("/try/store/screenshots/my-app.png");
  assert.equal(specBySrc.tiers.length, 3);
  assert.deepEqual(specBySrc.tiers.map((t) => t.size), [32, 64, 128]);
  assert.equal(
    specBySrc.mediaTiers.thumb32,
    "/try/media/resize?src=%2Ftry%2Fstore%2Fscreenshots%2Fmy-app.png&w=32",
  );
  assert.equal(
    specBySrc.mediaTiers.mid64,
    "/try/media/resize?src=%2Ftry%2Fstore%2Fscreenshots%2Fmy-app.png&w=64",
  );
  assert.equal(
    specBySrc.mediaTiers.hi128,
    "/try/media/resize?src=%2Ftry%2Fstore%2Fscreenshots%2Fmy-app.png&w=128",
  );

  const specById = renderMediaTierSpecs("/try/store/screenshots/my-app.png", { id: "my-app" });
  assert.equal(specById.mediaTiers.thumb32, "/try/store/cabinet-icons/my-app-32.png");
  assert.equal(specById.mediaTiers.mid64, "/try/store/cabinet-icons/my-app-64.png");
  assert.equal(specById.mediaTiers.hi128, "/try/store/cabinet-icons/my-app-128.png");

  // Canvas-based thumbnail generation from a 1080x1080 source image.
  const drawCalls = [];
  const fakeSource = { naturalWidth: 1080, naturalHeight: 1080 };
  const generated = await generatePublishMediaTiers(fakeSource, {
    id: "my-app",
    createCanvas: (size) => ({
      width: size,
      height: size,
      getContext(kind) {
        assert.equal(kind, "2d");
        return {
          imageSmoothingEnabled: false,
          drawImage(src, sx, sy, sw, sh, dx, dy, dw, dh) {
            drawCalls.push({ src, sx, sy, sw, sh, dx, dy, dw, dh });
          },
        };
      },
      toDataURL(mime) {
        assert.equal(mime, "image/png");
        return `data:image/png;base64,tier-${size}`;
      },
    }),
  });
  assert.deepEqual(generated.renderedSizes, [32, 64, 128]);
  assert.equal(generated.mediaTiers.thumb32, "data:image/png;base64,tier-32");
  assert.equal(generated.mediaTiers.mid64, "data:image/png;base64,tier-64");
  assert.equal(generated.mediaTiers.hi128, "data:image/png;base64,tier-128");
  assert.equal(drawCalls.length, 3);
  assert.deepEqual(
    drawCalls.map((c) => [c.sx, c.sy, c.sw, c.sh, c.dw, c.dh]),
    [
      [0, 0, 1080, 1080, 32, 32],
      [0, 0, 1080, 1080, 64, 64],
      [0, 0, 1080, 1080, 128, 128],
    ],
  );
});

test("oracle: starter.ts CSP includes media-src 'self', SVG fallback sets sandbox CSP, and game-64.png still attaches cf.image", async (t) => {
  const starterSrc = readFileSync(new URL("../src/starter.ts", import.meta.url), "utf8");
  assert.ok(
    starterSrc.includes("media-src 'self'"),
    "starter.ts starterResponse() CSP must include media-src 'self' for Store & Super",
  );

  const mediaStart = starterSrc.indexOf("const SAFE_MEDIA_SRC_RE");
  const mediaSlice = starterSrc.slice(mediaStart);
  const esbuild = await import("esbuild");
  const built = await esbuild.transform(mediaSlice, { loader: "ts", format: "esm" });
  const dataUrl = `data:text/javascript;base64,${Buffer.from(built.code).toString("base64")}`;
  const { handleMediaResize } = await import(dataUrl);

  // Intercept Request constructor to observe Cloudflare `init.cf` options in Node.
  const OrigRequest = globalThis.Request;
  const cfByUrl = [];
  t.after(() => {
    globalThis.Request = OrigRequest;
  });
  globalThis.Request = class extends OrigRequest {
    constructor(input, init) {
      super(input, init);
      cfByUrl.push({ url: typeof input === "string" ? input : input?.href ?? input?.url, cf: init?.cf });
    }
  };

  // App ID ending in `-64` falling back to origin `/try/store/screenshots/game-64.png` MUST still attach cf.image.
  const assets64 = {
    async fetch(req) {
      const u = new URL(req.url);
      if (u.pathname === "/try/store/screenshots/game-64.png") {
        return new Response("origin-64", { status: 200, headers: { "content-type": "image/png" } });
      }
      return new Response("Not Found", { status: 404 });
    },
  };
  const res64 = await handleMediaResize(
    new OrigRequest("https://developing.today/try/media/resize?src=%2Ftry%2Fstore%2Fscreenshots%2Fgame-64.png&w=64"),
    assets64,
  );
  assert.equal(res64.status, 200);
  const originCall = cfByUrl.find((c) => c.url.endsWith("/try/store/screenshots/game-64.png"));
  assert.ok(originCall, "must fetch origin /try/store/screenshots/game-64.png");
  assert.deepEqual(originCall.cf, { image: { width: 64, height: 64, fit: "cover" } });
  const preSizedCall = cfByUrl.find((c) => c.url.endsWith("/try/store/cabinet-icons/game-64-64.png"));
  assert.ok(preSizedCall, "must check pre-sized cabinet-icons/game-64-64.png first");
  assert.equal(preSizedCall.cf, undefined, "pre-sized tier must not attach cf.image");

  // SVG fallback response must include sandbox CSP header.
  const assetsSvg = {
    async fetch(req) {
      const u = new URL(req.url);
      if (u.pathname === "/try/store/cabinet-icons/svg-only.svg") {
        return new Response("<svg/>", { status: 200, headers: { "content-type": "image/svg+xml" } });
      }
      return new Response("Not Found", { status: 404 });
    },
  };
  const resSvg = await handleMediaResize(
    new OrigRequest("https://developing.today/try/store/media/svg-only?w=64"),
    assetsSvg,
  );
  assert.equal(resSvg.status, 200);
  assert.equal(resSvg.headers.get("Content-Security-Policy"), "default-src 'none'; sandbox");
});

test("oracle: store.mjs prevents progressive downgrade when thumb32 fails and validates /try/media/resize URLs", (t) => {
  const helpers = loadStoreArtworkHelpers();
  const prevImage = Object.getOwnPropertyDescriptor(globalThis, "Image");
  t.after(() => {
    if (prevImage) Object.defineProperty(globalThis, "Image", prevImage);
    else delete globalThis.Image;
  });

  // 1) Anti-downgrade: when thumb32 fails and fallbackChain loads full-res screenshot,
  // image.onload must NOT overwrite screenshot with mid64.
  const preloads = [];
  globalThis.Image = class {
    src = "";
    onload = null;
    onerror = null;
    constructor() { preloads.push(this); }
  };
  const item = {
    id: "no-downgrade",
    primaryGenre: "arcade",
    screenshot: "/try/store/screenshots/no-downgrade.png",
    mediaTiers: {
      thumb32: "/try/store/cabinet-icons/no-downgrade-32.png",
      mid64: "/try/store/cabinet-icons/no-downgrade-64.png",
      hi128: "/try/store/cabinet-icons/no-downgrade-128.png",
    },
  };
  const media = helpers.resolveStoreProgressiveMedia(item);
  const cardArt = makeFakeDomEl("div");
  const cardImg = makeFakeDomEl("img", null, "card-media-preview");
  helpers.bindArtworkMediaFallback(cardArt, cardImg, {
    small: true,
    mediaChain: media.fallbackChain,
    screenshotUrl: media.screenshot,
    demoGifUrl: media.demoGif,
    upgradeQueue: media.upgradeQueue,
  });
  assert.equal(cardImg.src, "/try/store/cabinet-icons/no-downgrade-32.png");
  // thumb32 fails -> falls back to full-res screenshot.
  cardImg.onerror();
  assert.equal(cardImg.src, "/try/store/screenshots/no-downgrade.png");
  // screenshot loads -> must NOT trigger progressive upgrade or downgrade to mid64.
  cardImg.onload();
  assert.equal(preloads.length, 0, "must not start mid64 preload after falling back to full-res screenshot");
  assert.equal(cardImg.src, "/try/store/screenshots/no-downgrade.png");

  // 2) safeArtworkMediaUrl / isSafeTryMediaResizeUrl accepts validated /try/media/resize URLs
  // from publish.mjs renderMediaTierSpecs() while rejecting malicious payloads.
  const validResize = "/try/media/resize?src=%2Ftry%2Fstore%2Fscreenshots%2Fcustom.png&w=64";
  assert.equal(helpers.isSafeTryMediaResizeUrl(validResize), true);
  assert.equal(
    helpers.isSafeTryMediaResizeUrl("/try/media/resize?src=%2Ftry%2Fstore%2Fdemos%2Fclip.png&w=128&h=128"),
    true,
  );
  const spec = renderMediaTierSpecs("/try/store/screenshots/custom.png");
  const resolved = helpers.resolveStoreProgressiveMedia({
    id: "custom",
    primaryGenre: "arcade",
    screenshot: "/try/store/screenshots/custom.png",
    mediaTiers: spec.mediaTiers,
  });
  assert.equal(resolved.thumb32, "/try/media/resize?src=%2Ftry%2Fstore%2Fscreenshots%2Fcustom.png&w=32");
  assert.equal(resolved.mid64, validResize);
  assert.equal(resolved.hi128, "/try/media/resize?src=%2Ftry%2Fstore%2Fscreenshots%2Fcustom.png&w=128");

  const malicious = [
    "/try/media/resize?src=%2Ftry%2Fstore%2F..%2Fsecret.png&w=64",
    "/try/media/resize?src=%2Ftry%2Fstore%2F%252e%252e%2Fsecret.png&w=64",
    "/try/media/resize?src=javascript%3Aalert(1)&w=64",
    "/try/media/resize?src=data%3Aimage%2Fsvg%2Bxml%2C%3Csvg%2F%3E&w=64",
    "/try/media/resize?src=https%3A%2F%2Fevil.example%2Fa.png&w=64",
    "/try/media/resize?src=%2Ftry%2Fstore%2Fscreenshots%2Fa.png&w=64\"onerror=1",
    "/try/media/resize?src=%2Ftry%2Fstore%2Fscreenshots%2Fa.png\\b&w=64",
    "/try/media/resize?src=%2Ftry%2Fstore%2Fscreenshots%2Fa.png&w=0",
    "/try/media/resize?src=%2Ftry%2Fstore%2Fscreenshots%2Fa.png&w=abc",
    "/try/media/resize?src=%2Ftry%2Fstore%2Fscreenshots%2Fa.png&w=64&extra=1",
    "/try/media/resize?src=%2Fetc%2Fpasswd&w=64",
  ];
  for (const bad of malicious) {
    assert.equal(helpers.isSafeTryMediaResizeUrl(bad), false, `must reject unsafe resize URL: ${bad}`);
  }
  const storeSrc = readFileSync(new URL("../store/store.mjs", import.meta.url), "utf8");
  assert.ok(
    storeSrc.includes("isSafeTryMediaResizeUrl(raw)"),
    "safeArtworkMediaUrl in store.mjs must wire isSafeTryMediaResizeUrl",
  );
});

test("oracle: publish.mjs handles tainted canvas SecurityError, corrupt Blob InvalidStateError, and closes ImageBitmap", async (t) => {
  const prevCreateImageBitmap = Object.getOwnPropertyDescriptor(globalThis, "createImageBitmap");
  t.after(() => {
    if (prevCreateImageBitmap) Object.defineProperty(globalThis, "createImageBitmap", prevCreateImageBitmap);
    else delete globalThis.createImageBitmap;
  });

  // 1) Tainted canvas SecurityError on toDataURL degrades gracefully without throwing.
  const tainted = await generatePublishMediaTiers(
    { naturalWidth: 512, naturalHeight: 512 },
    {
      id: "tainted-app",
      createCanvas: (size) => ({
        width: size,
        height: size,
        getContext: () => ({ drawImage() {} }),
        toDataURL() {
          const err = new Error("Tainted canvases may not be exported.");
          err.name = "SecurityError";
          throw err;
        },
      }),
    },
  );
  assert.deepEqual(tainted.renderedSizes, []);
  assert.deepEqual(tainted.thumbnails, {});

  // 2) Corrupt Blob causing createImageBitmap InvalidStateError degrades gracefully without throwing.
  globalThis.createImageBitmap = async () => {
    const err = new Error("The source image could not be decoded.");
    err.name = "InvalidStateError";
    throw err;
  };
  const corruptBlob = new Blob(["not-an-image"], { type: "image/png" });
  const corruptRes = await generatePublishMediaTiers(corruptBlob, { id: "corrupt-app" });
  assert.deepEqual(corruptRes.renderedSizes, []);
  assert.deepEqual(corruptRes.thumbnails, {});

  // 3) Valid Blob closes created ImageBitmap in finally (even if a tier fails with SecurityError).
  let closedCount = 0;
  globalThis.createImageBitmap = async () => ({
    width: 256,
    height: 256,
    close() { closedCount += 1; },
  });
  const okBlob = new Blob(["fake-png"], { type: "image/png" });
  const partial = await generatePublishMediaTiers(okBlob, {
    id: "bitmap-close-app",
    createCanvas: (size) => ({
      width: size,
      height: size,
      getContext: () => ({ drawImage() {} }),
      toDataURL() {
        if (size === 64) {
          const err = new Error("SecurityError on tier 64");
          err.name = "SecurityError";
          throw err;
        }
        return `data:image/png;base64,ok-${size}`;
      },
    }),
  });
  assert.equal(closedCount, 1, "created ImageBitmap must be closed in finally");
  assert.deepEqual(partial.renderedSizes, [32, 128], "non-failing tiers still render cleanly");
});

