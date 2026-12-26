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

test("notices-panel extracts safe attribution fields and excludes raw evidence prose across all 17 verified notice JSONs (oracle: commercial-safe UI credits)", () => {
  assert.equal(NOTICE_FILES.length, 17);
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
  assert.equal(fallback.length, 17);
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
  assert.equal(sec1.children[2].children.length, 17, "revoked entries Proxy must fall back to 17 registry notices");

  const throwingLenProxy = new Proxy([1], {
    get(target, prop, receiver) {
      if (prop === "length") throw new Error("length boom");
      return Reflect.get(target, prop, receiver);
    },
  });
  const doc2 = makeMockDocument();
  const sec2 = renderNoticesDom(throwingLenProxy, doc2);
  assert.equal(sec2.children[2].children.length, 17, "throwing .length Proxy must fall back cleanly");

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
  assert.equal(sec4.children[2].children.length, 17, "0 valid sanitized items must fall back to registry notices");
  assert.match(sec4.children[1].textContent, /17 verified cartridge-machine runtime notices/);

  for (const badBase of [null, 42, {}, "", "   "]) {
    const requestedUrls = [];
    const loaded = await loadNotices(badBase, async (url) => {
      requestedUrls.push(url);
      return { ok: false };
    });
    assert.equal(loaded.length, 17);
    assert.ok(
      requestedUrls.every((u) => u.startsWith("/try/platforms/notices/")),
      `expected default /try/platforms/notices/ base for ${String(badBase)}`,
    );
  }
});
