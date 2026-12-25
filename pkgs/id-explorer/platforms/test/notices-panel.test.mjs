import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";

import {
  NOTICE_FILES,
  buildRegistryFallbackNotices,
  extractSafeNoticeEntry,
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
