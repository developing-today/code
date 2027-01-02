import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";

import {
  NOTICE_FILES,
  buildRegistryFallbackNotices,
  extractSafeNoticeEntry,
  loadNotices,
  renderNoticesDom,
} from "../notices-panel.mjs";

const FORBIDDEN_LICENSE_RE = /(?:CC-BY-NC|NC-SA|NC-ND|\b(?:A|L)?GPL(?:-\d|\s|\b)|\bSSPL\b|\bBUSL\b)/i;
const EXPECTED_NOTICE_COUNT = NOTICE_FILES.length;

function makeMockDocument() {
  const createEl = (tag) => {
    const attrs = new Map();
    const children = [];
    const node = {
      tagName: tag.toUpperCase(),
      className: "",
      _text: "",
      setAttribute(k, v) {
        attrs.set(String(k), String(v));
      },
      getAttribute(k) {
        return attrs.get(String(k)) ?? null;
      },
      appendChild(child) {
        children.push(child);
        return child;
      },
      get children() {
        return children;
      },
      get textContent() {
        return this._text + children.map((c) => c.textContent).join("");
      },
      set textContent(v) {
        this._text = String(v);
        children.length = 0;
      },
    };
    return node;
  };
  return {
    createElement: createEl,
    createTextNode(text) {
      return { textContent: String(text) };
    },
  };
}

test("notices-panel extracts safe attribution fields and excludes raw evidence prose across all verified notice JSONs (oracle: commercial-safe UI credits)", () => {
  assert.ok(
    EXPECTED_NOTICE_COUNT >= 22,
    `expected at least 22 verified notice JSONs, got ${EXPECTED_NOTICE_COUNT}`,
  );
  const noticesDir = path.resolve(path.dirname(new URL(import.meta.url).pathname), "../notices");
  const entries = NOTICE_FILES.map((file) => {
    const raw = JSON.parse(fs.readFileSync(path.join(noticesDir, file), "utf8"));
    const safe = extractSafeNoticeEntry(raw);
    assert.ok(safe, `expected valid notice extraction for ${file}`);
    assert.equal("evidence" in safe, false, `evidence must be omitted for ${file}`);
    return safe;
  });

  const doc = makeMockDocument();
  const section = renderNoticesDom(entries, doc);
  assert.equal(section.getAttribute("role"), "region");
  assert.equal(section.getAttribute("aria-label"), "Third-Party Credits and License Notices");
  assert.equal(section.getAttribute("data-notices-panel"), "");

  const renderedText = section.textContent;
  assert.match(renderedText, /CC0-1\.0/);
  assert.match(renderedText, /\bMIT\b/);
  assert.doesNotMatch(
    renderedText,
    FORBIDDEN_LICENSE_RE,
    "rendered credits panel must never contain excluded license prose",
  );
});

test("notices-panel rejects javascript: URLs and provides non-empty fallback notices (oracle: XSS & offline fallback safety)", () => {
  const safe = extractSafeNoticeEntry({
    systemId: "wasm4",
    component: "test",
    spdx: "MIT",
    attribution: "Test",
    upstreamUrl: "javascript:alert(1)",
    sourceOfferUrl: "data:text/html,evil",
    evidence: "mentions GPL-3.0 in audit prose",
  });
  assert.equal(safe.upstreamUrl, null);
  assert.equal(safe.sourceOfferUrl, null);
  assert.equal("evidence" in safe, false);

  const fallback = buildRegistryFallbackNotices();
  assert.equal(fallback.length, EXPECTED_NOTICE_COUNT);
});

test("notices-panel validates noticesDocUrl and rejects control chars, backslashes, credentials, and traversal (oracle: R2 XSS & URL hardening)", () => {
  const defaultDoc = "/try/platforms/notices/THIRD_PARTY_NOTICES.md";
  const sample = [{ systemId: "wasm4", component: "WASM-4", spdx: "ISC" }];

  for (const badDocUrl of [
    "javascript:alert(1)",
    "JAVASCRIPT:alert(1)",
    "data:text/html,<script>alert(1)</script>",
    "vbscript:msgbox(1)",
    "/try/../secret.md",
    "/try/%2e%2e/secret.md",
    "/try/platforms\\notices.md",
    "/try/platforms/notices/\u0000foo",
    "//evil.example/try/x",
    "https://user:pass@example.com/notices.md",
    "https://example.com/\u0000foo",
    "https://example.com/a\\b",
  ]) {
    const doc = makeMockDocument();
    const section = renderNoticesDom(sample, doc, { noticesDocUrl: badDocUrl });
    const fullLink = section.children[1].children[0];
    assert.equal(
      fullLink.getAttribute("href"),
      defaultDoc,
      `expected fallback noticesDocUrl for hostile input ${JSON.stringify(badDocUrl)}`,
    );
  }

  for (const goodDocUrl of [
    "/try/platforms/notices/THIRD_PARTY_NOTICES.md",
    "https://example.com/THIRD_PARTY_NOTICES.md",
  ]) {
    const doc = makeMockDocument();
    const section = renderNoticesDom(sample, doc, { noticesDocUrl: goodDocUrl });
    const fullLink = section.children[1].children[0];
    assert.equal(fullLink.getAttribute("href"), goodDocUrl);
  }

  // Revoked Proxy options and entries fail safely.
  const { proxy: revokedOpts, revoke: revokeOpts } = Proxy.revocable({}, {});
  revokeOpts();
  const doc = makeMockDocument();
  const safeSection = renderNoticesDom(sample, doc, revokedOpts);
  assert.equal(safeSection.children[1].children[0].getAttribute("href"), defaultDoc);

  for (const badUrl of [
    "https://example.com/\u0000foo",
    "https://example.com/\nfoo",
    "https://example.com/\u007ffoo",
    "https://example.com/a\\b",
    "https://user:pass@example.com/repo",
    "https://user@example.com/repo",
  ]) {
    const entry = extractSafeNoticeEntry({
      systemId: "wasm4",
      component: "WASM-4",
      spdx: "MIT",
      upstreamUrl: badUrl,
      sourceOfferUrl: badUrl,
    });
    assert.equal(entry.upstreamUrl, null, `upstreamUrl must reject ${JSON.stringify(badUrl)}`);
    assert.equal(entry.sourceOfferUrl, null, `sourceOfferUrl must reject ${JSON.stringify(badUrl)}`);
  }

  const { proxy: revokedEntry, revoke: revokeEntry } = Proxy.revocable({}, {});
  revokeEntry();
  assert.equal(extractSafeNoticeEntry(revokedEntry), null);
});

test("notices-panel fails safely on revoked entries Proxy, hostile Array Proxies, and non-string loadNotices baseUrl (oracle: R3 revoked-Proxy & type hardening)", async () => {
  const { proxy: revokedArr, revoke: revokeArr } = Proxy.revocable([], {});
  revokeArr();
  const doc1 = makeMockDocument();
  const sec1 = renderNoticesDom(revokedArr, doc1);
  assert.equal(
    sec1.children[2].children.length,
    EXPECTED_NOTICE_COUNT,
    "revoked entries Proxy must fall back to registry notices",
  );

  const throwingLenProxy = new Proxy([1], {
    get(target, prop, receiver) {
      if (prop === "length") throw new Error("length boom");
      return Reflect.get(target, prop, receiver);
    },
  });
  const doc2 = makeMockDocument();
  const sec2 = renderNoticesDom(throwingLenProxy, doc2);
  assert.equal(
    sec2.children[2].children.length,
    EXPECTED_NOTICE_COUNT,
    "throwing .length Proxy must fall back cleanly",
  );

  const throwingIterProxy = new Proxy([{ systemId: "wasm4", component: "WASM-4", spdx: "MIT" }], {
    get(target, prop, receiver) {
      if (prop === Symbol.iterator) throw new Error("iterator boom");
      return Reflect.get(target, prop, receiver);
    },
  });
  const doc3 = makeMockDocument();
  const sec3 = renderNoticesDom(throwingIterProxy, doc3);
  assert.equal(sec3.children[2].children.length, 1, "indexed single-read avoids iterator trap");

  const { proxy: revokedItem, revoke: revokeItem } = Proxy.revocable({}, {});
  revokeItem();
  const doc4 = makeMockDocument();
  const sec4 = renderNoticesDom([null, revokedItem], doc4);
  assert.equal(
    sec4.children[2].children.length,
    EXPECTED_NOTICE_COUNT,
    "0 valid sanitized items must fall back to registry notices",
  );
  assert.match(
    sec4.children[1].textContent,
    new RegExp(`${EXPECTED_NOTICE_COUNT} verified cartridge-machine runtime notices`),
  );

  for (const badBase of [null, 42, {}, "", "   "]) {
    const requestedUrls = [];
    const loaded = await loadNotices(badBase, async (url) => {
      requestedUrls.push(url);
      return { ok: false };
    });
    assert.equal(loaded.length, EXPECTED_NOTICE_COUNT);
    assert.ok(
      requestedUrls.every((u) => u.startsWith("/try/platforms/notices/")),
      `expected default /try/platforms/notices/ base for ${String(badBase)}`,
    );
  }
});

test("notices-panel extracts app/cartridge fields, renders Vendor Mirror directly below True Source, and rejects unsafe vendorUrl (oracle: M2 Interface Contract #1)", () => {
  const upstreamSha = "761e3ffc63f43e6a849e80714122feff2afca208";
  const vendorSha = "1111111111111111111111111111111111111111";
  const upstreamSourceUrl = `https://github.com/JohnEarnest/chip8Archive/tree/${upstreamSha}`;
  const vendorUrl = `https://github.com/developing-today-vendored/chip8Archive/tree/${vendorSha}`;

  const appEntry = extractSafeNoticeEntry({
    id: "chip8",
    title: "CHIP-8",
    license: "MIT OR Apache-2.0",
    author: "developing.today LLC & contributors",
    copyright: "Copyright developing.today LLC & contributors to the project.",
    sourceUrl: `https://github.com/developing-today/code/tree/${"a".repeat(40)}/pkgs/id/apps/chip8`,
    upstreamSourceUrl,
    upstreamRevision: upstreamSha,
    vendorUrl,
    vendorRevision: vendorSha,
    licenseSource: "repo-default",
  });
  assert.ok(appEntry);
  assert.equal(appEntry.systemId, "chip8");
  assert.equal(appEntry.component, "CHIP-8");
  assert.equal(appEntry.spdx, "MIT OR Apache-2.0");
  assert.equal(appEntry.upstreamSourceUrl, upstreamSourceUrl);
  assert.equal(appEntry.vendorUrl, vendorUrl);
  assert.equal(appEntry.vendorRevision, vendorSha);

  const doc = makeMockDocument();
  const section = renderNoticesDom(
    [{ systemId: "wasm4", component: "WASM-4", spdx: "ISC", upstreamUrl: "https://github.com/aduros/wasm4" }],
    doc,
    { appNotice: appEntry },
  );
  // Top-level structure preserved
  assert.equal(section.children[0].tagName, "H2");
  assert.equal(section.children[1].tagName, "P");
  assert.equal(section.children[2].tagName, "UL");
  // appNotice prepended first with data-notice-kind="app"
  const ul = section.children[2];
  assert.equal(ul.children.length, 2);
  const appLi = ul.children[0];
  assert.equal(appLi.getAttribute("data-notice-kind"), "app");

  const linksBox = appLi.children.find((c) => c.className === "notice-source-links");
  assert.ok(linksBox, "expected notice-source-links container");
  assert.equal(linksBox.children.length, 2);
  assert.equal(linksBox.children[0].className, "notice-true-source");
  assert.equal(linksBox.children[1].className, "notice-vendor-mirror");
  const trueLink = linksBox.children[0].children.find((c) => c.tagName === "A");
  const vendorLink = linksBox.children[1].children.find((c) => c.tagName === "A");
  assert.equal(trueLink.getAttribute("data-notice-link"), "true-source");
  assert.equal(trueLink.getAttribute("href"), upstreamSourceUrl);
  assert.equal(vendorLink.getAttribute("data-notice-link"), "vendor-mirror");
  assert.equal(vendorLink.getAttribute("href"), vendorUrl);

  // Hostile vendorUrl values rejected
  for (const badVendorUrl of [
    "javascript:alert(1)",
    "data:text/html,evil",
    "https://user:pass@example.com/mirror",
    "https://example.com/\u0000mirror",
    "https://example.com/a\\b",
  ]) {
    const safe = extractSafeNoticeEntry({
      id: "chip8",
      license: "MIT",
      vendorUrl: badVendorUrl,
    });
    assert.equal(safe.vendorUrl, null, `vendorUrl must reject ${JSON.stringify(badVendorUrl)}`);
  }

  // Revoked Proxy opts.appNotice fails safely without throwing
  const { proxy: revokedApp, revoke: revokeApp } = Proxy.revocable({}, {});
  revokeApp();
  const doc2 = makeMockDocument();
  const sec2 = renderNoticesDom(
    [{ systemId: "wasm4", component: "WASM-4", spdx: "ISC" }],
    doc2,
    { appNotice: revokedApp },
  );
  assert.equal(sec2.children[2].children.length, 1);
});

test("all 22 notice JSON files carry 40-char commit-pinned upstreamUrl, vendorUrl, vendorRevision, and licenseUrl (oracle: Finding #12)", () => {
  const noticesDir = path.resolve(path.dirname(new URL(import.meta.url).pathname), "../notices");
  const sha40Re = /^[0-9a-f]{40}$/;
  const upRe = /^https:\/\/github\.com\/[^/]+\/[^/]+\/tree\/([0-9a-f]{40})$/;
  const venRe = /^https:\/\/github\.com\/developing-today-vendored\/[^/]+\/tree\/([0-9a-f]{40})$/;
  const licRe = /^https:\/\/github\.com\/[^/]+\/[^/]+\/blob\/([0-9a-f]{40})\/.+$/;

  for (const file of NOTICE_FILES) {
    const raw = JSON.parse(fs.readFileSync(path.join(noticesDir, file), "utf8"));
    assert.match(raw.revision, sha40Re, `${file} revision must be 40-char hex SHA`);
    assert.match(raw.vendorRevision, sha40Re, `${file} vendorRevision must be 40-char hex SHA`);
    const um = upRe.exec(raw.upstreamUrl);
    assert.ok(um, `${file} upstreamUrl must be commit-pinned: ${raw.upstreamUrl}`);
    assert.equal(um[1], raw.revision, `${file} upstreamUrl SHA must match revision`);
    const vm = venRe.exec(raw.vendorUrl);
    assert.ok(vm, `${file} vendorUrl must be commit-pinned developing-today-vendored URL: ${raw.vendorUrl}`);
    assert.equal(vm[1], raw.vendorRevision, `${file} vendorUrl SHA must match vendorRevision`);
    const lm = licRe.exec(raw.licenseUrl);
    assert.ok(lm, `${file} licenseUrl must be commit-pinned blob URL: ${raw.licenseUrl}`);
    assert.equal(lm[1], raw.revision, `${file} licenseUrl SHA must match revision`);
    assert.equal(raw.copyleftFamily, "none", `${file} must be strictly permissive (copyleftFamily: none)`);
  }

  const gba = JSON.parse(fs.readFileSync(path.join(noticesDir, "gba.json"), "utf8"));
  assert.match(gba.upstreamUrl, /^https:\/\/github\.com\/skylersaleh\/SkyEmu\/tree\/[0-9a-f]{40}$/);
  assert.equal(gba.spdx, "MIT");
  assert.equal(gba.copyleftFamily, "none");
});


