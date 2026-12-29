// Shared Third-Party Credits & License Notices Panel (Epic #31813 M7).
//
// Pure ES module with zero DOM globals required at import time.
// Renders structured attribution fields from verified per-system notice JSONs
// while strictly omitting raw internal `evidence` audit prose.

import { defaultRegistry } from "./system-registry.mjs";

const DEFAULT_NOTICES_DOC_URL = "/try/platforms/notices/THIRD_PARTY_NOTICES.md";
const FORBIDDEN_URL_CHARS_RE = /[\u0000-\u001f\u007f\\\s"'<>]/;

export const NOTICE_FILES = Object.freeze(
  Array.from(
    new Set(
      defaultRegistry
        .list()
        .map((sys) => {
          const p = sys.license?.noticesPath || "";
          const idx = p.lastIndexOf("/");
          return idx >= 0 ? p.slice(idx + 1) : p;
        })
        .filter((name) => name.endsWith(".json")),
    ),
  ).sort(),
);

function cleanString(value) {
  if (typeof value !== "string") return null;
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : null;
}

function safeHttpUrl(value) {
  const s = cleanString(value);
  if (!s || FORBIDDEN_URL_CHARS_RE.test(s)) return null;
  let parsed;
  try {
    parsed = new URL(s);
  } catch {
    return null;
  }
  if (parsed.protocol !== "https:" && parsed.protocol !== "http:") return null;
  if (parsed.username || parsed.password) return null;
  return s;
}

function safeNoticesDocUrl(value) {
  const s = cleanString(value);
  if (!s || FORBIDDEN_URL_CHARS_RE.test(s)) {
    return DEFAULT_NOTICES_DOC_URL;
  }
  if (s.startsWith("/try/")) {
    if (s.startsWith("//")) return DEFAULT_NOTICES_DOC_URL;
    const rawPath = s.split(/[?#]/)[0];
    if (rawPath.split("/").some((seg) => seg === ".." || seg === ".")) {
      return DEFAULT_NOTICES_DOC_URL;
    }
    let decoded;
    try {
      decoded = decodeURIComponent(rawPath);
    } catch {
      return DEFAULT_NOTICES_DOC_URL;
    }
    if (
      FORBIDDEN_URL_CHARS_RE.test(decoded) ||
      decoded.split("/").some((seg) => seg === ".." || seg === ".")
    ) {
      return DEFAULT_NOTICES_DOC_URL;
    }
    return s;
  }
  return safeHttpUrl(s) || DEFAULT_NOTICES_DOC_URL;
}

/**
 * Extract strictly safe attribution fields from a verified notice JSON object.
 * Raw `evidence` audit prose is deliberately excluded.
 */
export function extractSafeNoticeEntry(raw) {
  if (!raw || typeof raw !== "object") return null;
  try {
    if (Array.isArray(raw)) return null;
    const systemId = cleanString(raw.systemId) || cleanString(raw.id);
    const component =
      cleanString(raw.component) || cleanString(raw.title) || cleanString(raw.name) || systemId;
    const spdx = cleanString(raw.spdx) || cleanString(raw.license);
    const author = cleanString(raw.author) || cleanString(raw.creator);
    const copyright = cleanString(raw.copyright);
    const attribution =
      cleanString(raw.attribution) || copyright || author || "Project contributors";
    if (!systemId || !spdx) return null;
    return Object.freeze({
      systemId,
      component,
      spdx,
      attribution,
      author,
      copyright,
      sourceUrl: safeHttpUrl(raw.sourceUrl),
      upstreamSourceUrl: safeHttpUrl(raw.upstreamSourceUrl),
      upstreamUrl: safeHttpUrl(raw.upstreamUrl),
      revision:
        cleanString(raw.revision) ||
        cleanString(raw.upstreamRevision) ||
        cleanString(raw.sourceCommit),
      vendorUrl: safeHttpUrl(raw.vendorUrl),
      vendorRevision: cleanString(raw.vendorRevision),
      licenseSource: cleanString(raw.licenseSource),
      sourceOfferUrl: safeHttpUrl(raw.sourceOfferUrl),
      correspondingSourceNote: cleanString(raw.correspondingSourceNote),
      shareAlikeNote: cleanString(raw.shareAlikeNote),
      licenseText: cleanString(raw.licenseText),
    });
  } catch {
    return null;
  }
}

/**
 * Build deterministic fallback entries directly from defaultRegistry metadata
 * so credits & SPDX disclosures render immediately even before network fetches resolve.
 */
export function buildRegistryFallbackNotices() {
  const byPath = new Map();
  for (const sys of defaultRegistry.list()) {
    const key = sys.license.noticesPath;
    if (byPath.has(key)) continue;
    byPath.set(
      key,
      Object.freeze({
        systemId: sys.systemId,
        component: sys.displayName,
        spdx: sys.license.spdx,
        attribution: `${sys.displayName} runtime & verified clean fixtures`,
        author: null,
        copyright: null,
        sourceUrl: null,
        upstreamSourceUrl: null,
        upstreamUrl: safeHttpUrl(sys.license.upstreamUrl),
        revision: cleanString(sys.license.revision),
        vendorUrl: safeHttpUrl(sys.license.vendorUrl),
        vendorRevision: cleanString(sys.license.vendorRevision),
        licenseSource: null,
        sourceOfferUrl: null,
        correspondingSourceNote: null,
        shareAlikeNote: null,
        licenseText: null,
      }),
    );
  }
  return Object.freeze(
    [...byPath.values()].sort((a, b) => a.systemId.localeCompare(b.systemId)),
  );
}

/**
 * Load all verified notice JSONs from `/try/platforms/notices/`, falling back
 * gracefully to registry descriptors if offline or partially unavailable.
 */
export async function loadNotices(baseUrl = "/try/platforms/notices/", fetchImpl = globalThis.fetch) {
  if (typeof fetchImpl !== "function") {
    return buildRegistryFallbackNotices();
  }
  const rawBase =
    typeof baseUrl === "string" && baseUrl.trim().length > 0
      ? baseUrl.trim()
      : "/try/platforms/notices/";
  const normalizedBase = rawBase.endsWith("/") ? rawBase : `${rawBase}/`;
  const results = await Promise.allSettled(
    NOTICE_FILES.map(async (filename) => {
      const resp = await fetchImpl(`${normalizedBase}${filename}`);
      if (!resp.ok) return null;
      const json = await resp.json();
      return extractSafeNoticeEntry(json);
    }),
  );

  const loaded = [];
  for (const res of results) {
    if (res.status === "fulfilled" && res.value) {
      loaded.push(res.value);
    }
  }
  if (loaded.length === 0) {
    return buildRegistryFallbackNotices();
  }
  loaded.sort(
    (a, b) => a.systemId.localeCompare(b.systemId) || a.component.localeCompare(b.component),
  );
  return Object.freeze(loaded);
}

/**
 * Safe DOM builder using createElement + textContent exclusively (zero innerHTML).
 */
export function renderNoticesDom(entries, doc, opts = {}) {
  if (!doc || typeof doc.createElement !== "function") {
    throw new TypeError("renderNoticesDom requires a document with createElement");
  }
  let rawDocUrl;
  let appNotice = null;
  try {
    rawDocUrl = opts && typeof opts === "object" ? opts.noticesDocUrl : undefined;
  } catch {
    rawDocUrl = undefined;
  }
  try {
    const rawAppNotice = opts && typeof opts === "object" ? opts.appNotice : undefined;
    if (rawAppNotice) {
      appNotice = extractSafeNoticeEntry(rawAppNotice);
    }
  } catch {
    appNotice = null;
  }
  const validatedDocUrl = safeNoticesDocUrl(rawDocUrl);
  const MAX_NOTICE_ENTRIES = 512;
  const sanitized = [];
  try {
    if (Array.isArray(entries)) {
      const len = entries.length;
      if (Number.isInteger(len) && len > 0 && len <= MAX_NOTICE_ENTRIES) {
        for (let i = 0; i < len; i += 1) {
          const entry = extractSafeNoticeEntry(entries[i]);
          if (entry) sanitized.push(entry);
        }
      }
    }
  } catch {
    sanitized.length = 0;
  }
  const baseList = sanitized.length > 0 ? sanitized : buildRegistryFallbackNotices();
  const list = appNotice ? [appNotice, ...baseList] : baseList;

  const section = doc.createElement("section");
  section.setAttribute("role", "region");
  section.setAttribute("aria-label", "Third-Party Credits and License Notices");
  section.setAttribute("data-notices-panel", "");

  const heading = doc.createElement("h2");
  heading.textContent = "Third-Party Credits & License Notices";
  section.appendChild(heading);

  const summaryP = doc.createElement("p");
  summaryP.textContent = `Commercial-safe license registry covering ${baseList.length} verified cartridge-machine runtime notices. `;
  const fullLink = doc.createElement("a");
  fullLink.setAttribute("href", validatedDocUrl);
  fullLink.textContent = "Full Third-Party Notices";
  summaryP.appendChild(fullLink);
  section.appendChild(summaryP);

  const ul = doc.createElement("ul");
  ul.className = "notices-list";

  for (let idx = 0; idx < list.length; idx += 1) {
    const entry = list[idx];
    const isAppNotice = Boolean(appNotice && idx === 0);

    const li = doc.createElement("li");
    li.className = "notice-item";
    if (isAppNotice) {
      li.setAttribute("data-notice-kind", "app");
    }

    const header = doc.createElement("div");
    header.className = "notice-header";

    const title = doc.createElement("strong");
    title.textContent = `${entry.systemId} — ${entry.component}`;
    header.appendChild(title);

    const badge = doc.createElement("span");
    badge.className = "notice-spdx";
    badge.textContent = ` (${entry.spdx}) `;
    header.appendChild(badge);
    li.appendChild(header);

    const meta = doc.createElement("p");
    meta.className = "notice-meta";
    const metaParts = [entry.attribution];
    if (entry.revision) metaParts.push(`rev ${entry.revision}`);
    meta.textContent = metaParts.join(" · ");
    if (entry.sourceOfferUrl) {
      meta.appendChild(doc.createTextNode(" · "));
      const srcLink = doc.createElement("a");
      srcLink.setAttribute("href", entry.sourceOfferUrl);
      srcLink.setAttribute("rel", "noopener noreferrer");
      srcLink.setAttribute("target", "_blank");
      srcLink.textContent = "Corresponding Source";
      meta.appendChild(srcLink);
    }
    li.appendChild(meta);

    const trueSourceUrl = entry.upstreamSourceUrl || entry.sourceUrl || entry.upstreamUrl;
    if (trueSourceUrl || entry.vendorUrl) {
      const linksBox = doc.createElement("div");
      linksBox.className = "notice-source-links";
      if (trueSourceUrl) {
        const trueP = doc.createElement("p");
        trueP.className = "notice-true-source";
        trueP.appendChild(doc.createTextNode("True Source: "));
        const trueLink = doc.createElement("a");
        trueLink.setAttribute("href", trueSourceUrl);
        trueLink.setAttribute("rel", "noopener noreferrer");
        trueLink.setAttribute("target", "_blank");
        trueLink.setAttribute("data-notice-link", "true-source");
        trueLink.textContent = trueSourceUrl;
        trueP.appendChild(trueLink);
        linksBox.appendChild(trueP);
      }
      if (entry.vendorUrl) {
        const vendorP = doc.createElement("p");
        vendorP.className = "notice-vendor-mirror";
        vendorP.appendChild(doc.createTextNode("Vendor Mirror: "));
        const vendorLink = doc.createElement("a");
        vendorLink.setAttribute("href", entry.vendorUrl);
        vendorLink.setAttribute("rel", "noopener noreferrer");
        vendorLink.setAttribute("target", "_blank");
        vendorLink.setAttribute("data-notice-link", "vendor-mirror");
        vendorLink.textContent = "Vendor Mirror";
        vendorP.appendChild(vendorLink);
        if (entry.vendorRevision) {
          vendorP.appendChild(doc.createTextNode(` · rev ${entry.vendorRevision}`));
        }
        linksBox.appendChild(vendorP);
      }
      li.appendChild(linksBox);
    }

    if (entry.correspondingSourceNote) {
      const note = doc.createElement("p");
      note.className = "notice-note";
      note.textContent = entry.correspondingSourceNote;
      li.appendChild(note);
    }
    if (entry.shareAlikeNote) {
      const sa = doc.createElement("p");
      sa.className = "notice-note";
      sa.textContent = entry.shareAlikeNote;
      li.appendChild(sa);
    }
    if (entry.licenseText) {
      const details = doc.createElement("details");
      details.className = "notice-license-details";
      const sum = doc.createElement("summary");
      sum.textContent = `License text (${entry.spdx})`;
      const pre = doc.createElement("pre");
      pre.className = "notice-license-text";
      pre.textContent = entry.licenseText;
      details.appendChild(sum);
      details.appendChild(pre);
      li.appendChild(details);
    }

    ul.appendChild(li);
  }

  section.appendChild(ul);
  return section;
}
