// Shared Third-Party Credits & License Notices Panel (Epic #31813 M7).
//
// Pure ES module with zero DOM globals required at import time.
// Renders structured attribution fields from verified per-system notice JSONs
// while strictly omitting raw internal `evidence` audit prose.

import { defaultRegistry } from "./system-registry.mjs";

const SAFE_URL_RE = /^https?:\/\/[^\s"'<>]+$/i;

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
  return s && SAFE_URL_RE.test(s) ? s : null;
}

/**
 * Extract strictly safe attribution fields from a verified notice JSON object.
 * Raw `evidence` audit prose is deliberately excluded.
 */
export function extractSafeNoticeEntry(raw) {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null;
  const systemId = cleanString(raw.systemId);
  const component = cleanString(raw.component);
  const spdx = cleanString(raw.spdx);
  const attribution = cleanString(raw.attribution);
  if (!systemId || !spdx) return null;
  return Object.freeze({
    systemId,
    component: component || systemId,
    spdx,
    attribution: attribution || "Project contributors",
    upstreamUrl: safeHttpUrl(raw.upstreamUrl),
    revision: cleanString(raw.revision),
    sourceOfferUrl: safeHttpUrl(raw.sourceOfferUrl),
    correspondingSourceNote: cleanString(raw.correspondingSourceNote),
    shareAlikeNote: cleanString(raw.shareAlikeNote),
    licenseText: cleanString(raw.licenseText),
  });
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
        upstreamUrl: safeHttpUrl(sys.license.upstreamUrl),
        revision: cleanString(sys.license.revision),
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
  const normalizedBase = baseUrl.endsWith("/") ? baseUrl : `${baseUrl}/`;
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
export function renderNoticesDom(
  entries,
  doc,
  { noticesDocUrl = "/try/platforms/notices/THIRD_PARTY_NOTICES.md" } = {},
) {
  if (!doc || typeof doc.createElement !== "function") {
    throw new TypeError("renderNoticesDom requires a document with createElement");
  }
  const list = Array.isArray(entries) && entries.length > 0 ? entries : buildRegistryFallbackNotices();

  const section = doc.createElement("section");
  section.setAttribute("role", "region");
  section.setAttribute("aria-label", "Third-Party Credits and License Notices");
  section.setAttribute("data-notices-panel", "");

  const heading = doc.createElement("h2");
  heading.textContent = "Third-Party Credits & License Notices";
  section.appendChild(heading);

  const summaryP = doc.createElement("p");
  summaryP.textContent = `Commercial-safe license registry covering ${list.length} verified platform notices. `;
  const fullLink = doc.createElement("a");
  fullLink.setAttribute("href", noticesDocUrl);
  fullLink.textContent = "Full Third-Party Notices";
  summaryP.appendChild(fullLink);
  section.appendChild(summaryP);

  const ul = doc.createElement("ul");
  ul.className = "notices-list";

  for (const raw of list) {
    const entry = extractSafeNoticeEntry(raw);
    if (!entry) continue;

    const li = doc.createElement("li");
    li.className = "notice-item";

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
    if (entry.upstreamUrl) {
      meta.appendChild(doc.createTextNode(" · "));
      const link = doc.createElement("a");
      link.setAttribute("href", entry.upstreamUrl);
      link.setAttribute("rel", "noopener noreferrer");
      link.textContent = "Upstream";
      meta.appendChild(link);
    }
    if (entry.sourceOfferUrl) {
      meta.appendChild(doc.createTextNode(" · "));
      const srcLink = doc.createElement("a");
      srcLink.setAttribute("href", entry.sourceOfferUrl);
      srcLink.setAttribute("rel", "noopener noreferrer");
      srcLink.textContent = "Corresponding Source";
      meta.appendChild(srcLink);
    }
    li.appendChild(meta);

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
