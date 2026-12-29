// Unified Launchpad catalog search engine & WAI-ARIA 1.2 combobox controller (#32231).
// Pure ESM, zero external dependencies; reuses Okapi BM25 from ../services/atlas-notes/bm25.mjs.

import { createBm25Index, searchBm25, tokenize } from "../services/atlas-notes/bm25.mjs";

const ID_SHORTCUT_RE = /^id:/i;
const DEFAULT_RRF_K = 60;
const MAX_PREFIX_EXPANSIONS = 20;
const MAX_FUZZY_QUERY_TOKENS = 32;
const MAX_FUZZY_EVALUATED_TOKENS = 16;
const MAX_FIELD_CHECK_TERMS = 16;
const MAX_SUBSTRING_WORDS = 64;
const PREFIX_WEIGHT = 0.7;
const FUZZY_WEIGHT_D1 = 0.5;
const FUZZY_WEIGHT_D2 = 0.35;
const SAFE_ICON_RE = /^\/try\/[A-Za-z0-9._/-]+$/;
const CONTROL_CHAR_RE = /[\u0000-\u001f\u007f]/;

function compareLex(a, b) {
  return a < b ? -1 : a > b ? 1 : 0;
}

function asTrimmedString(value) {
  return typeof value === "string" ? value.trim() : "";
}

function asSafeText(value) {
  if (typeof value === "string") return value;
  if (typeof value === "number" || typeof value === "boolean") return String(value);
  return "";
}

function firstNonEmptyString(list) {
  if (!Array.isArray(list)) return "";
  for (const item of list) {
    const s = asTrimmedString(item);
    if (s) return s;
  }
  return "";
}

function normalizeText(value) {
  if (typeof value === "string") return value.normalize("NFC").toLowerCase().trim();
  if (typeof value === "number" || typeof value === "boolean") {
    return String(value).normalize("NFC").toLowerCase().trim();
  }
  return "";
}

function singularizeLabel(norm) {
  if (!norm) return "";
  if (norm.length >= 4 && norm.endsWith("ies")) {
    return norm.slice(0, -3) + "y";
  }
  if (norm.length >= 4 && /(?:ch|sh|x|z)es$/.test(norm)) {
    return norm.slice(0, -2);
  }
  if (norm.length >= 4 && norm.endsWith("s") && !norm.endsWith("ss")) {
    return norm.slice(0, -1);
  }
  return norm;
}

function isDuplicateCategoryGenre(cat, genre) {
  const normCat = normalizeText(cat);
  const normGenre = normalizeText(genre);
  if (!normCat || !normGenre) return false;
  if (normCat === normGenre) return true;
  return singularizeLabel(normCat) === singularizeLabel(normGenre);
}

function asStringList(value) {
  if (Array.isArray(value)) {
    const out = [];
    for (const item of value) {
      const s = asTrimmedString(item);
      if (s) out.push(s);
    }
    return out;
  }
  const s = asTrimmedString(value);
  return s ? [s] : [];
}

function resolveKeywords(listing, ctx) {
  const kw = ctx?.keywords;
  if (!kw || !listing?.id) return "";
  if (listing.namespace !== undefined && listing.namespace !== "id") return "";
  if (kw instanceof Map) return kw.get(listing.id) ?? "";
  if (typeof kw === "function") return kw(listing) ?? "";
  if (typeof kw === "object" && Object.prototype.hasOwnProperty.call(kw, listing.id)) {
    return String(kw[listing.id] ?? "");
  }
  return "";
}

function resolveAliases(listing, ctx) {
  const raw = ctx?.aliases;
  const out = [];
  if (Array.isArray(listing?.aliases)) out.push(...asStringList(listing.aliases));
  if (!raw || !listing?.id) return out;
  if (typeof raw === "function") {
    out.push(...asStringList(raw(listing)));
  } else if (raw instanceof Map) {
    out.push(...asStringList(raw.get(listing.id)));
  } else if (typeof raw === "object") {
    for (const [alias, targetId] of Object.entries(raw)) {
      if (targetId === listing.id) out.push(alias);
    }
  }
  return [...new Set(out)];
}

function resolveSessionRows(listing, ctx) {
  if (typeof ctx?.sessionRows === "function") {
    const rows = ctx.sessionRows(listing);
    return Array.isArray(rows) ? rows : [];
  }
  return [];
}

function resolveCategoryLabel(listing, ctx) {
  if (typeof ctx?.category === "function") {
    const c = asTrimmedString(ctx.category(listing));
    if (c) return c;
  }
  return asTrimmedString(listing?.category);
}

function isSafeIconPath(path) {
  return typeof path === "string" && SAFE_ICON_RE.test(path) && !path.includes("..");
}

export function isSafeResultUrl(raw) {
  if (typeof raw !== "string") return false;
  const trimmed = raw.trim();
  if (!trimmed || CONTROL_CHAR_RE.test(trimmed)) return false;
  if (trimmed.startsWith("/")) {
    if (trimmed.startsWith("//") || trimmed.includes("\\")) return false;
    try {
      const resolved = new URL(trimmed, "https://same-origin.invalid");
      return resolved.origin === "https://same-origin.invalid";
    } catch {
      return false;
    }
  }
  try {
    const parsed = new URL(trimmed);
    return (parsed.protocol === "https:" || parsed.protocol === "http:") && !parsed.username && !parsed.password;
  } catch {
    return false;
  }
}

export function isIdShortcut(value) {
  return ID_SHORTCUT_RE.test(String(value ?? "").trim());
}

function isHiddenListing(listing) {
  return Boolean(
    listing?.hidden ||
    listing?.private ||
    (typeof listing?.visibility === "string" && listing.visibility.trim().toLowerCase() === "private"),
  );
}

/**
 * Bounded Optimal String Alignment (Damerau-Levenshtein) edit distance.
 * Returns maxDist + 1 early whenever distance cannot be <= maxDist.
 */
export function damerauLevenshtein(a, b, maxDist = 1) {
  if (a === b) return 0;
  const m = a.length;
  const n = b.length;
  if (Math.abs(m - n) > maxDist) return maxDist + 1;
  if (m === 0) return n <= maxDist ? n : maxDist + 1;
  if (n === 0) return m <= maxDist ? m : maxDist + 1;

  let prev2 = null;
  let prev = new Int32Array(n + 1);
  let curr = new Int32Array(n + 1);
  for (let j = 0; j <= n; j++) prev[j] = j;

  for (let i = 1; i <= m; i++) {
    curr[0] = i;
    let rowMin = i;
    const ai = a.charCodeAt(i - 1);
    for (let j = 1; j <= n; j++) {
      const bj = b.charCodeAt(j - 1);
      const cost = ai === bj ? 0 : 1;
      let val = prev[j] + 1; // deletion
      const ins = curr[j - 1] + 1;
      if (ins < val) val = ins;
      const sub = prev[j - 1] + cost;
      if (sub < val) val = sub;
      if (
        i > 1 &&
        j > 1 &&
        prev2 &&
        ai === b.charCodeAt(j - 2) &&
        a.charCodeAt(i - 2) === bj
      ) {
        const trans = prev2[j - 2] + 1;
        if (trans < val) val = trans;
      }
      curr[j] = val;
      if (val < rowMin) rowMin = val;
    }
    if (rowMin > maxDist) return maxDist + 1;
    const tmp = prev2 || new Int32Array(n + 1);
    prev2 = prev;
    prev = curr;
    curr = tmp;
  }
  return prev[n];
}

/**
 * Binary-search sorted vocabulary terms for prefix expansions (excluding exact term).
 */
export function findPrefixTerms(sortedTerms, prefix, maxExpansions = MAX_PREFIX_EXPANSIONS) {
  if (!Array.isArray(sortedTerms) || !prefix || maxExpansions <= 0) return [];
  let lo = 0;
  let hi = sortedTerms.length;
  while (lo < hi) {
    const mid = (lo + hi) >>> 1;
    if (sortedTerms[mid] < prefix) lo = mid + 1;
    else hi = mid;
  }
  const out = [];
  for (let i = lo; i < sortedTerms.length && out.length < maxExpansions; i++) {
    const term = sortedTerms[i];
    if (!term.startsWith(prefix)) break;
    if (term !== prefix) out.push(term);
  }
  return out;
}

function extractListingFields(listing, ctx = {}) {
  const id = asSafeText(listing?.id);
  const title = asSafeText(listing?.title);
  const name = asSafeText(listing?.name);
  const upstreamName = asSafeText(listing?.upstreamName);
  const listingAliases = resolveAliases(listing, ctx);
  const resolvedCategory = resolveCategoryLabel(listing, ctx);
  const rawCategory = asTrimmedString(listing?.category);
  const primaryGenre =
    asTrimmedString(listing?.primaryGenre) || asTrimmedString(listing?.primary_genre);
  const genres = [...new Set([primaryGenre, ...asStringList(listing?.genres)].filter(Boolean))];
  const tags = asStringList(listing?.tags);
  const topics = asStringList(listing?.topics);
  const hosts = asStringList(listing?.hosts);
  const mechanics = asStringList(listing?.mechanics);
  const platforms = asStringList(listing?.platforms);
  const required = asStringList(listing?.required);
  const optional = asStringList(listing?.optional);
  const playStyle =
    asTrimmedString(listing?.playStyle) || asTrimmedString(listing?.play_style);
  const era = asTrimmedString(listing?.era);
  const qualityTier = asTrimmedString(listing?.qualityTier);
  const description = asSafeText(listing?.description);
  const audience = asSafeText(listing?.audience);
  const extraKeywords = resolveKeywords(listing, ctx);
  const offline = typeof ctx?.offlineFile === "function" ? asSafeText(ctx.offlineFile(listing)) : "";
  const touch = typeof ctx?.touchGame === "function" ? Boolean(ctx.touchGame(listing)) : false;
  const race = typeof ctx?.racing === "function" ? Boolean(ctx.racing(listing)) : false;
  const gameHost = typeof ctx?.isGameHost === "function" ? ctx.isGameHost(listing) : null;
  const rows = resolveSessionRows(listing, ctx);
  const modeNames = ctx?.modeNames instanceof Map ? ctx.modeNames : null;

  const sessionTitles = [];
  const sessionModeKeys = [];
  const sessionModeLabels = [];
  for (const row of rows) {
    if (row?.title) sessionTitles.push(String(row.title));
    if (Array.isArray(row?.tags)) {
      for (const key of row.tags) {
        const k = String(key || "").trim();
        if (!k) continue;
        sessionModeKeys.push(k);
        const label = modeNames?.get(k);
        if (label) sessionModeLabels.push(label);
      }
    }
  }

  const slugTokens = [id, name, upstreamName, ...listingAliases].filter(Boolean);
  const tagFieldParts = [
    resolvedCategory,
    rawCategory && rawCategory !== resolvedCategory ? rawCategory : "",
    ...genres,
    ...tags,
    ...topics,
    ...hosts,
    ...mechanics,
    playStyle,
    era,
    qualityTier,
    ...platforms,
    ...sessionTitles,
  ].filter(Boolean);

  const flagParts = [
    touch ? "touch games" : "",
    race ? "racing race" : "",
    id === "windward" ? "sailing sailboat regatta" : "",
    listing?.hasReplayOverlay ? "replay overlay ghost" : "",
    listing?.graphIntegrated ? "id graph" : "",
    listing?.hasProgression ? "progression roguelike" : "",
    offline ? "offline " + offline : "",
    gameHost ? "Midway touch keyboard " + (gameHost.mode || "") : "",
  ].filter(Boolean);

  const bodyParts = [
    description,
    audience,
    String(listing?.namespace ?? ""),
    extraKeywords,
    ...flagParts,
    ...required,
    ...optional,
    String(listing?.runtimeKind ?? ""),
    String(listing?.machineTarget ?? ""),
    String(listing?.compatibilityTier ?? ""),
    ...sessionModeLabels,
  ].filter(Boolean);

  const haystack = [
    title,
    id,
    description,
    listing?.namespace ?? "",
    name,
    resolvedCategory,
    extraKeywords,
    ...flagParts,
    rawCategory,
    primaryGenre,
    playStyle,
    era,
    qualityTier,
    ...genres,
    ...tags,
    ...topics,
    ...hosts,
    ...mechanics,
    ...required,
    ...optional,
    ...platforms,
    ...listingAliases,
    listing?.runtimeKind ?? "",
    upstreamName,
    listing?.machineTarget ?? "",
    listing?.compatibilityTier ?? "",
    ...sessionTitles,
    ...sessionModeLabels,
  ]
    .filter(Boolean)
    .join(" ")
    .normalize("NFC")
    .toLowerCase();

  return {
    id,
    title,
    name,
    upstreamName,
    listingAliases,
    resolvedCategory,
    rawCategory,
    primaryGenre,
    genres,
    tags,
    topics,
    hosts,
    mechanics,
    platforms,
    sessionModeKeys: [...new Set(sessionModeKeys)],
    slugText: slugTokens.join(" "),
    tagsList: tagFieldParts,
    bodyText: bodyParts.join(" "),
    haystack,
  };
}

/**
 * Build the normalized substring haystack for a listing (superset of legacy matches()).
 */
export function buildHaystack(listing, ctx = {}) {
  return extractListingFields(listing, ctx).haystack;
}

function popularityScore(listing) {
  const opens = Number(listing?.opens) || 0;
  const users = Number(listing?.users) || 0;
  const downloads = Number(listing?.downloads) || 0;
  const replays = Number(listing?.replays) || 0;
  const playHours = Number(listing?.playHours) || 0;
  const active = Number(listing?.active) || 0;
  return opens + users * 2 + downloads + replays * 0.5 + playHours * 2 + active * 5;
}

function displayFacetLabel(kind, value, modeNames) {
  if (kind === "mode" && modeNames instanceof Map && modeNames.has(value)) {
    return modeNames.get(value);
  }
  const acronyms = new Map([
    ["rpg", "RPG"],
    ["mmorpg", "MMORPG"],
    ["bbs", "BBS"],
    ["diy", "DIY"],
    ["cli", "CLI"],
    ["wasm", "Wasm"],
    ["ui", "UI"],
    ["ai", "AI"],
    ["api", "API"],
    ["dev", "Dev"],
  ]);
  if (kind === "category" && /[A-Z]/.test(value)) return value;
  return String(value)
    .split(/[-_\s]+/)
    .filter(Boolean)
    .map((part) => acronyms.get(part.toLowerCase()) ?? part[0].toUpperCase() + part.slice(1))
    .join(" ");
}

/**
 * Build a unified in-browser BM25 + prefix + fuzzy + facet catalog index.
 * Works cleanly with `buildIndex(listings)` alone or with optional `ctx`.
 */
export function buildIndex(listings, ctx = {}) {
  const list = Array.isArray(listings) ? listings : [];
  const includeHidden = Boolean(ctx?.includeHidden);
  const docs = [];
  const entries = [];
  const byId = new Map();
  const facetMaps = {
    genre: new Map(),
    tag: new Map(),
    topic: new Map(),
    category: new Map(),
    mode: new Map(),
  };

  const addFacet = (kind, rawValue) => {
    const clean = asTrimmedString(rawValue);
    if (!clean) return;
    const key = kind === "category" ? clean : clean.toLowerCase();
    const map = facetMaps[kind];
    const prev = map.get(key);
    if (prev) prev.count += 1;
    else {
      map.set(key, {
        kind,
        value: key,
        label: displayFacetLabel(kind, clean, ctx?.modeNames),
        normValue: normalizeText(key),
        normLabel: normalizeText(displayFacetLabel(kind, clean, ctx?.modeNames)),
        count: 1,
      });
    }
  };

  const explicitIds = new Set();
  for (let i = 0; i < list.length; i++) {
    const listing = list[i];
    if (!listing || typeof listing !== "object") continue;
    const rawId = String(listing.id ?? "").trim();
    if (rawId) explicitIds.add(rawId);
  }

  for (let i = 0; i < list.length; i++) {
    const listing = list[i];
    if (!listing || typeof listing !== "object") continue;
    const hidden = isHiddenListing(listing);
    if (!includeHidden && hidden) continue;
    const fields = extractListingFields(listing, ctx);
    const explicitId = fields.id.trim();
    let id = explicitId;
    if (explicitId) {
      if (byId.has(explicitId)) continue;
    } else {
      let suffix = i;
      id = `__anon_${suffix}`;
      while (explicitIds.has(id) || byId.has(id)) {
        suffix += 1;
        id = `__anon_${suffix}`;
      }
    }

    docs.push({
      id,
      kind: listing.kind || "app",
      title: fields.title,
      slug: fields.slugText,
      tags: fields.tagsList,
      body: fields.bodyText,
      category: fields.resolvedCategory || fields.rawCategory || undefined,
    });

    const entry = {
      id,
      listing,
      resolvedCategory: fields.resolvedCategory || fields.rawCategory || "",
      normTitle: normalizeText(fields.title),
      normId: normalizeText(id),
      normName: normalizeText(fields.name),
      normUpstream: normalizeText(fields.upstreamName),
      normAliases: fields.listingAliases.map(normalizeText).filter(Boolean),
      haystack: fields.haystack,
      tagsText: normalizeText(fields.tagsList.join(" ")),
      descText: normalizeText(listing.description ?? ""),
    };
    entries.push(entry);
    byId.set(id, entry);

    if (!hidden) {
      const seenGenres = new Set(fields.genres.map((g) => g.toLowerCase()));
      for (const g of seenGenres) addFacet("genre", g);

      const seenTags = new Set(fields.tags.map((t) => t.toLowerCase()));
      for (const t of seenTags) addFacet("tag", t);

      const seenTopics = new Set(fields.topics.map((t) => t.toLowerCase()));
      for (const t of seenTopics) addFacet("topic", t);

      const catLabel = fields.resolvedCategory || fields.rawCategory;
      if (catLabel) addFacet("category", catLabel);

      for (const modeKey of fields.sessionModeKeys) addFacet("mode", modeKey);
    }
  }

  const bm25 = createBm25Index(docs, {
    k1: 1.2,
    b: 0.75,
    weights: { title: 4, slug: 3, tags: 2, body: 1 },
  });

  const sortedTerms = Object.keys(bm25.df).sort(compareLex);
  const termsByFirstChar = new Map();
  for (const term of sortedTerms) {
    const ch = term[0];
    if (!ch) continue;
    let bucket = termsByFirstChar.get(ch);
    if (!bucket) {
      bucket = [];
      termsByFirstChar.set(ch, bucket);
    }
    bucket.push(term);
  }

  const facets = [
    ...facetMaps.genre.values(),
    ...facetMaps.tag.values(),
    ...facetMaps.topic.values(),
    ...facetMaps.category.values(),
    ...facetMaps.mode.values(),
  ].sort((a, b) => b.count - a.count || compareLex(a.kind, b.kind) || compareLex(a.value, b.value));

  return {
    bm25,
    sortedTerms,
    termsByFirstChar,
    entries,
    byId,
    facets,
    count: entries.length,
  };
}

function findFuzzyTerms(index, token, maxDist) {
  const candidates = new Set();
  const firstBucket = index.termsByFirstChar.get(token[0]);
  if (firstBucket) {
    for (const t of firstBucket) candidates.add(t);
  }
  // Also include terms starting with token[1] so a transposition of the first two chars still matches.
  if (token.length >= 2 && token[1] !== token[0]) {
    const secondBucket = index.termsByFirstChar.get(token[1]);
    if (secondBucket) {
      for (const t of secondBucket) {
        if (Math.abs(t.length - token.length) <= 1) candidates.add(t);
      }
    }
  }
  const matches = [];
  for (const term of candidates) {
    if (term === token) continue;
    if (Math.abs(term.length - token.length) > maxDist) continue;
    const dist = damerauLevenshtein(token, term, maxDist);
    if (dist <= maxDist) {
      matches.push({ term, dist });
    }
  }
  matches.sort((a, b) => a.dist - b.dist || compareLex(a.term, b.term));
  return matches.slice(0, MAX_PREFIX_EXPANSIONS);
}

function detectMatchedField(entry, normQuery, fieldTerms) {
  if (entry.normId === normQuery || entry.normName === normQuery || entry.normAliases.includes(normQuery)) {
    return "id";
  }
  if (
    (normQuery.length <= entry.normTitle.length && entry.normTitle.includes(normQuery)) ||
    fieldTerms.some((w) => entry.normTitle.includes(w))
  ) {
    return "title";
  }
  if (fieldTerms.some((w) => entry.tagsText.includes(w))) {
    return "tags";
  }
  if (fieldTerms.some((w) => entry.descText.includes(w))) {
    return "description";
  }
  return "details";
}

/**
 * Search the catalog index using Okapi BM25 + last-token prefix expansion +
 * bounded Damerau-Levenshtein typo tolerance + exact title/id pinning +
 * substring-AND recall safety net.
 */
export function search(index, query, opts = {}) {
  if (!index || !index.bm25 || !index.entries?.length) return [];
  const rawQuery = String(query ?? "").trim();
  if (!rawQuery) return [];

  const normQuery = normalizeText(rawQuery);
  const words = [...new Set(normQuery.split(/\s+/).filter(Boolean))];
  const rawTokens = tokenize(rawQuery);
  const uniqueTokens = [...new Set(rawTokens)];
  const lastToken = rawTokens.length ? rawTokens[rawTokens.length - 1] : "";
  const filterFn = typeof opts?.filter === "function" ? opts.filter : null;
  const includeHidden = Boolean(opts?.includeHidden);
  const fieldTerms =
    words.length <= MAX_FIELD_CHECK_TERMS
      ? words
      : uniqueTokens.length > 0
        ? uniqueTokens.slice(0, MAX_FIELD_CHECK_TERMS)
        : words.slice(0, MAX_FIELD_CHECK_TERMS);

  const scores = new Map();
  const matchedTokenSets = new Map();
  const addScore = (id, delta, tokenKey) => {
    if (!(delta > 0)) return;
    scores.set(id, (scores.get(id) ?? 0) + delta);
    if (tokenKey) {
      let set = matchedTokenSets.get(id);
      if (!set) {
        set = new Set();
        matchedTokenSets.set(id, set);
      }
      set.add(tokenKey);
    }
  };

  // 1. Exact Okapi BM25 term scoring via bm25.mjs
  const exactHitTokens = new Set();
  for (const token of uniqueTokens) {
    if (Object.prototype.hasOwnProperty.call(index.bm25.postings, token)) {
      exactHitTokens.add(token);
    }
  }
  if (exactHitTokens.size > 0) {
    const exactHits = searchBm25(index.bm25, [...exactHitTokens].join(" "));
    for (const hit of exactHits) {
      scores.set(hit.id, (scores.get(hit.id) ?? 0) + hit.score);
      let set = matchedTokenSets.get(hit.id);
      if (!set) {
        set = new Set();
        matchedTokenSets.set(hit.id, set);
      }
      for (const t of hit.terms ?? []) set.add(t);
    }
  }

  // 2. Prefix expansion on the last query token (binary search over sorted terms)
  const prefixHitDocIds = new Set();
  if (lastToken.length >= 2) {
    const prefixTerms = findPrefixTerms(index.sortedTerms, lastToken, MAX_PREFIX_EXPANSIONS);
    if (prefixTerms.length > 0) {
      const bestPrefixByDoc = new Map();
      for (const term of prefixTerms) {
        const termHits = searchBm25(index.bm25, term);
        for (const hit of termHits) {
          const weighted = hit.score * PREFIX_WEIGHT;
          if (weighted > (bestPrefixByDoc.get(hit.id) ?? 0)) {
            bestPrefixByDoc.set(hit.id, weighted);
          }
        }
      }
      for (const [id, best] of bestPrefixByDoc) {
        prefixHitDocIds.add(id);
        addScore(id, best, lastToken);
      }
    }
  }

  // 3. Bounded Damerau-Levenshtein typo tolerance for unmatched tokens (>= 4 chars).
  // Evaluate non-last tokens first so we can check whether any visible prefix-matched
  // document from Step 2 reaches full conjunctive token coverage before deciding
  // whether to skip typo tolerance on lastToken.
  if (uniqueTokens.length <= MAX_FUZZY_QUERY_TOKENS) {
    let fuzzyChecked = 0;
    const evalFuzzyToken = (token) => {
      if (fuzzyChecked >= MAX_FUZZY_EVALUATED_TOKENS) return;
      if (token.length < 4) return;
      if (exactHitTokens.has(token)) return;
      fuzzyChecked += 1;
      const maxDist = token.length >= 8 ? 2 : 1;
      const fuzzyTerms = findFuzzyTerms(index, token, maxDist);
      if (fuzzyTerms.length === 0) return;
      const bestFuzzyByDoc = new Map();
      for (const { term, dist } of fuzzyTerms) {
        const weight = dist <= 1 ? FUZZY_WEIGHT_D1 : FUZZY_WEIGHT_D2;
        const termHits = searchBm25(index.bm25, term);
        for (const hit of termHits) {
          const weighted = hit.score * weight;
          if (weighted > (bestFuzzyByDoc.get(hit.id) ?? 0)) {
            bestFuzzyByDoc.set(hit.id, weighted);
          }
        }
      }
      for (const [id, best] of bestFuzzyByDoc) {
        addScore(id, best, token);
      }
    };

    for (const token of uniqueTokens) {
      if (token === lastToken) continue;
      evalFuzzyToken(token);
    }

    let lastTokenHasQualifiedPrefixHit = false;
    if (prefixHitDocIds.size > 0) {
      for (const id of prefixHitDocIds) {
        const entry = index.byId.get(id);
        if (!entry) continue;
        if (!includeHidden && isHiddenListing(entry.listing)) continue;
        if (filterFn && !filterFn(entry.listing)) continue;
        if ((matchedTokenSets.get(id)?.size ?? 0) >= uniqueTokens.length) {
          lastTokenHasQualifiedPrefixHit = true;
          break;
        }
      }
    }

    if (lastToken && !lastTokenHasQualifiedPrefixHit) {
      evalFuzzyToken(lastToken);
    }
  }

  // 4. Multi-term full-coverage bonus
  if (uniqueTokens.length >= 2) {
    for (const [id, set] of matchedTokenSets) {
      if (set.size >= uniqueTokens.length) {
        scores.set(id, (scores.get(id) ?? 0) * 1.15);
      }
    }
  }

  // 5. Exact title/id/alias pinning, multi-term conjunctive precision & substring-AND recall safety net
  const pinTiers = new Map();
  const checkSubstringWords = words.length > 0 && words.length <= MAX_SUBSTRING_WORDS;
  for (const entry of index.entries) {
    if (!includeHidden && isHiddenListing(entry.listing)) continue;
    const isExactPin =
      entry.normId === normQuery ||
      entry.normTitle === normQuery ||
      entry.normName === normQuery ||
      entry.normUpstream === normQuery ||
      entry.normAliases.includes(normQuery);

    const isPrefixPin =
      !isExactPin &&
      normQuery.length >= 2 &&
      (entry.normTitle.startsWith(normQuery) || entry.normId.startsWith(normQuery));

    const allWordsInTitle =
      checkSubstringWords && words.every((w) => entry.normTitle.includes(w));

    const substringAllMatch =
      checkSubstringWords && words.every((w) => entry.haystack.includes(w));

    // Multi-token queries require all unique tokens to match (via exact BM25,
    // prefix expansion, or bounded fuzzy match) unless the listing qualifies via
    // exact/prefix pinning or the substring-AND recall safety net. This prevents
    // single-token OR noise (e.g., "roc platform" returning cartridge machines
    // or "cartridge-machine" returning unrelated apps mentioning "machine").
    if (
      uniqueTokens.length >= 2 &&
      scores.has(entry.id) &&
      (matchedTokenSets.get(entry.id)?.size ?? 0) < uniqueTokens.length &&
      !isExactPin &&
      !isPrefixPin &&
      !substringAllMatch
    ) {
      scores.delete(entry.id);
    }

    if (isExactPin) {
      pinTiers.set(entry.id, 3);
      scores.set(entry.id, (scores.get(entry.id) ?? 0) + 1000);
    } else if (isPrefixPin) {
      pinTiers.set(entry.id, 2);
      scores.set(entry.id, (scores.get(entry.id) ?? 0) + 100);
    } else if (allWordsInTitle && scores.has(entry.id)) {
      pinTiers.set(entry.id, 1);
      scores.set(entry.id, (scores.get(entry.id) ?? 0) + 5);
    }

    if (substringAllMatch && !scores.has(entry.id)) {
      const titleWordHits = words.filter((w) => entry.normTitle.includes(w)).length;
      scores.set(entry.id, 0.001 + titleWordHits * 0.0002);
    }
  }

  // 6. Assemble, filter, and sort deterministically
  const results = [];
  for (const [id, score] of scores) {
    const entry = index.byId.get(id);
    if (!entry) continue;
    if (!includeHidden && isHiddenListing(entry.listing)) continue;
    if (filterFn && !filterFn(entry.listing)) continue;
    results.push({
      id,
      score,
      listing: entry.listing,
      ...(entry.resolvedCategory ? { resolvedCategory: entry.resolvedCategory } : {}),
      exactPin: pinTiers.get(id) ?? 0,
      matchedField: detectMatchedField(entry, normQuery, fieldTerms),
    });
  }

  results.sort((a, b) => {
    if (b.exactPin !== a.exactPin) return b.exactPin - a.exactPin;
    if (b.score !== a.score) return b.score - a.score;
    const qa = Number(a.listing?.qualityScore) || 0;
    const qb = Number(b.listing?.qualityScore) || 0;
    if (qb !== qa) return qb - qa;
    const pa = popularityScore(a.listing);
    const pb = popularityScore(b.listing);
    if (pb !== pa) return pb - pa;
    const titleCmp = String(a.listing?.title ?? "").localeCompare(String(b.listing?.title ?? ""));
    if (titleCmp !== 0) return titleCmp;
    return compareLex(a.id, b.id);
  });

  const parsedLimit = parseOptionalLimit(opts?.limit);
  if (parsedLimit !== null) {
    return results.slice(0, parsedLimit);
  }
  return results;
}

/**
 * Autocomplete suggestions: returns matching Apps and Filter facets (genre, tag, topic, category, mode) with counts.
 */
function parseOptionalLimit(raw) {
  if (typeof raw !== "number" && typeof raw !== "string") return null;
  if (typeof raw === "string" && raw.trim() === "") return null;
  const num = Number(raw);
  if (!Number.isFinite(num)) return null;
  return Math.max(0, Math.floor(num));
}

function resolveSuggestLimit(specific, shared, fallback = 6) {
  const specificLimit = parseOptionalLimit(specific);
  if (specificLimit !== null) return specificLimit;
  const sharedLimit = parseOptionalLimit(shared);
  if (sharedLimit !== null) return sharedLimit;
  return fallback;
}

export function suggest(index, prefix, opts = {}) {
  const raw = String(prefix ?? "").trim();
  if (!index || !raw || isIdShortcut(raw)) {
    return { apps: [], filters: [] };
  }
  const appLimit = resolveSuggestLimit(opts?.appLimit, opts?.limit, 6);
  const filterLimit = resolveSuggestLimit(opts?.filterLimit, opts?.limit, 6);

  const apps = search(index, raw, {
    limit: appLimit,
    filter: opts?.filter,
    includeHidden: Boolean(opts?.includeHidden),
  });
  const normPrefix = normalizeText(raw);
  const matchedFilters = [];

  for (const facet of index.facets ?? []) {
    if (facet.count <= 0) continue;
    let rank = 0;
    if (facet.normValue === normPrefix || facet.normLabel === normPrefix) {
      rank = 4;
    } else if (facet.normValue.startsWith(normPrefix) || facet.normLabel.startsWith(normPrefix)) {
      rank = 3;
    } else if (facet.normValue.includes(normPrefix) || facet.normLabel.includes(normPrefix)) {
      rank = 2;
    } else if (
      normPrefix.length >= 4 &&
      damerauLevenshtein(normPrefix, facet.normValue, 1) <= 1
    ) {
      rank = 1;
    }
    if (rank > 0) {
      matchedFilters.push({
        kind: facet.kind,
        value: facet.value,
        label: facet.label,
        count: facet.count,
        _rank: rank,
      });
    }
  }

  matchedFilters.sort(
    (a, b) =>
      b._rank - a._rank ||
      b.count - a.count ||
      compareLex(a.kind, b.kind) ||
      compareLex(a.value, b.value),
  );

  const filters = matchedFilters.slice(0, filterLimit).map(({ kind, value, label, count }) => ({
    kind,
    value,
    label,
    count,
  }));

  return { apps, filters };
}

/**
 * Reciprocal Rank Fusion (RRF): combines local lexical ranking with semantic vector ranking.
 * score(d) = sum(1 / (k + rank)) with 1-indexed ranks. Exact title/id pins stay pinned on top.
 */
export function fuse(localRanked, semanticRanked, k = DEFAULT_RRF_K, lookup = null) {
  const local = Array.isArray(localRanked) ? localRanked : [];
  const semantic = Array.isArray(semanticRanked) ? semanticRanked : [];
  const rrfK = Number.isFinite(Number(k)) && Number(k) > 0 ? Number(k) : DEFAULT_RRF_K;

  if (local.length === 0 && semantic.length === 0) return [];

  const lookupEntry = (id) => {
    if (!lookup) return null;
    if (lookup instanceof Map) return lookup.get(id) ?? null;
    if (lookup.byId instanceof Map) return lookup.byId.get(id) ?? null;
    if (typeof lookup === "function") return lookup(id) ?? null;
    return null;
  };

  const lookupListing = (id) => {
    if (!lookup) return null;
    if (lookup instanceof Map) {
      const hit = lookup.get(id);
      return hit?.listing ?? hit ?? null;
    }
    if (lookup.byId instanceof Map) {
      return lookup.byId.get(id)?.listing ?? null;
    }
    if (typeof lookup === "function") {
      const hit = lookup(id);
      return hit?.listing ?? hit ?? null;
    }
    return null;
  };

  const lookupResolvedCategory = (id) => {
    const hit = lookupEntry(id);
    if (!hit || typeof hit !== "object") return "";
    return (
      asTrimmedString(hit.resolvedCategory) ||
      asTrimmedString(hit.listing?.resolvedCategory)
    );
  };

  const merged = new Map();

  for (let i = 0; i < local.length; i++) {
    const item = local[i];
    if (!item?.id) continue;
    const rank = i + 1;
    const prev = merged.get(item.id);
    if (!prev) {
      merged.set(item.id, {
        id: item.id,
        score: 1 / (rrfK + rank),
        listing: item.listing ?? lookupListing(item.id),
        resolvedCategory:
          asTrimmedString(item.resolvedCategory) || lookupResolvedCategory(item.id),
        exactPin: item.exactPin ?? 0,
        matchedField: item.matchedField,
        localRank: rank,
        semanticRank: Infinity,
      });
    }
  }

  const seenSemantic = new Set();
  for (let j = 0; j < semantic.length; j++) {
    const item = semantic[j];
    if (!item?.id || seenSemantic.has(item.id)) continue;
    seenSemantic.add(item.id);
    const rank = j + 1;
    const contrib = 1 / (rrfK + rank);
    const resolveSemanticListing = () => {
      if (lookup) {
        const canonical = lookupListing(item.id);
        return canonical && !isHiddenListing(canonical) ? canonical : null;
      }
      return item.listing ?? null;
    };
    const resolveSemanticCategory = () =>
      lookup ? lookupResolvedCategory(item.id) : asTrimmedString(item.resolvedCategory);
    const prev = merged.get(item.id);
    if (prev) {
      prev.score += contrib;
      if (rank < prev.semanticRank) prev.semanticRank = rank;
      if (!prev.listing) prev.listing = resolveSemanticListing();
      if (!prev.resolvedCategory) {
        prev.resolvedCategory = resolveSemanticCategory();
      }
    } else {
      merged.set(item.id, {
        id: item.id,
        score: contrib,
        listing: resolveSemanticListing(),
        // Trust boundary: authoritative local/lookup resolvedCategory always takes
        // precedence over an untrusted semantic hit's resolvedCategory.
        resolvedCategory: resolveSemanticCategory(),
        exactPin: 0,
        matchedField: "semantic",
        localRank: Infinity,
        semanticRank: rank,
      });
    }
  }

  const out = [...merged.values()];
  out.sort((a, b) => {
    const pinA = a.exactPin >= 3 ? a.exactPin : 0;
    const pinB = b.exactPin >= 3 ? b.exactPin : 0;
    if (pinB !== pinA) return pinB - pinA;
    if (b.score !== a.score) return b.score - a.score;
    if (a.localRank !== b.localRank) return a.localRank - b.localRank;
    if (a.semanticRank !== b.semanticRank) return a.semanticRank - b.semanticRank;
    return compareLex(a.id, b.id);
  });

  return out.map(({ id, score, listing, resolvedCategory, exactPin, matchedField }) => ({
    id,
    score,
    listing,
    ...(resolvedCategory ? { resolvedCategory } : {}),
    ...(exactPin ? { exactPin } : {}),
    ...(matchedField ? { matchedField } : {}),
  }));
}

const FILTER_KIND_LABELS = Object.assign(Object.create(null), {
  genre: "Genre",
  tag: "Tag",
  topic: "Topic",
  category: "Category",
  mode: "Mode",
});

/**
 * Shared WAI-ARIA 1.2 combobox controller for header #search and directory #directory-search.
 * Sections in order: Apps, Filters, Atlas (lazy, signed-in only).
 */
export function createSearchCombobox({
  input,
  listbox,
  status = null,
  idPrefix = "search-opt",
  getSuggestions,
  onSelectApp,
  onSelectFilter,
  onSelectAtlas,
  onQueryChange,
  onIdShortcut,
  onFallbackKey,
  isSignedIn = () => false,
  fetchAtlas = null,
  atlasDebounceMs = 400,
  atlasMinChars = 3,
  outsidePointerTimeoutMs = 1500,
} = {}) {
  if (!input || !listbox) {
    return {
      open() {},
      close() {},
      refresh() {},
      destroy() {},
      isOpen: () => false,
      getActiveIndex: () => -1,
      getOptions: () => [],
    };
  }

  const doc = input.ownerDocument || globalThis.document;
  const makeEl = (tag, text, cls) => {
    const node = doc.createElement(tag);
    if (text != null) node.textContent = text;
    if (cls) node.className = cls;
    return node;
  };

  // Ensure WAI-ARIA 1.2 combobox attributes are set on the input.
  input.setAttribute("role", "combobox");
  input.setAttribute("aria-autocomplete", "list");
  input.setAttribute("aria-expanded", "false");
  if (listbox.id) input.setAttribute("aria-controls", listbox.id);
  input.setAttribute("aria-activedescendant", "");
  listbox.setAttribute("role", "listbox");
  listbox.hidden = true;

  const outsideTimeoutMs =
    Number.isFinite(outsidePointerTimeoutMs) && outsidePointerTimeoutMs >= 0
      ? outsidePointerTimeoutMs
      : 1500;
  const CAPTURE_OPTS = { capture: true };

  let isOpen = false;
  let userDismissed = false;
  let activeIndex = -1;
  let options = [];
  let optionNodes = [];
  let lastRenderedQuery = "";
  let atlasQuery = "";
  let atlasStatus = "hidden"; // "hidden" | "loading" | "ready"
  let atlasResults = [];
  let atlasTimer = null;
  let atlasController = null;
  let blurTimer = null;
  let outsidePointerActive = false;
  let outsideCloseTimer = null;
  let outsidePointerFallbackTimer = null;
  let pendingOutsideUpCleanup = null;

  function announce(message) {
    if (status) status.textContent = message;
  }

  function clearBlurTimer() {
    if (blurTimer !== null) {
      clearTimeout(blurTimer);
      blurTimer = null;
    }
  }

  function clearOutsidePointerPending() {
    outsidePointerActive = false;
    if (outsideCloseTimer !== null) {
      clearTimeout(outsideCloseTimer);
      outsideCloseTimer = null;
    }
    if (outsidePointerFallbackTimer !== null) {
      clearTimeout(outsidePointerFallbackTimer);
      outsidePointerFallbackTimer = null;
    }
    if (pendingOutsideUpCleanup) {
      const cleanup = pendingOutsideUpCleanup;
      pendingOutsideUpCleanup = null;
      cleanup();
    }
  }

  function isInFlowListbox() {
    if (typeof globalThis.getComputedStyle !== "function") return false;
    try {
      const pos = globalThis.getComputedStyle(listbox)?.position;
      return pos === "static" || pos === "relative";
    } catch {
      return false;
    }
  }

  function cancelAtlas() {
    if (atlasTimer !== null) {
      clearTimeout(atlasTimer);
      atlasTimer = null;
    }
    if (atlasController) {
      try { atlasController.abort(); } catch {}
      atlasController = null;
    }
  }

  function setActive(index) {
    if (activeIndex >= 0 && optionNodes[activeIndex]) {
      optionNodes[activeIndex].setAttribute("aria-selected", "false");
      optionNodes[activeIndex].classList?.remove?.("is-active");
    }
    activeIndex = index;
    if (activeIndex >= 0 && optionNodes[activeIndex]) {
      const node = optionNodes[activeIndex];
      node.setAttribute("aria-selected", "true");
      node.classList?.add?.("is-active");
      input.setAttribute("aria-activedescendant", node.id || "");
      node.scrollIntoView?.({ block: "nearest" });
    } else {
      input.setAttribute("aria-activedescendant", "");
    }
  }

  function close({ dismissed = true } = {}) {
    cancelAtlas();
    clearBlurTimer();
    clearOutsidePointerPending();
    if (dismissed) userDismissed = true;
    if (atlasStatus === "loading") {
      atlasStatus = "hidden";
      atlasQuery = "";
    }
    isOpen = false;
    setActive(-1);
    listbox.hidden = true;
    input.setAttribute("aria-expanded", "false");
    input.setAttribute("aria-activedescendant", "");
  }

  function open() {
    clearBlurTimer();
    clearOutsidePointerPending();
    userDismissed = false;
    isOpen = true;
    listbox.hidden = false;
    input.setAttribute("aria-expanded", "true");
  }

  function renderDropdown(query) {
    const trimmed = String(query ?? "").trim();
    if (!trimmed || isIdShortcut(trimmed)) {
      options = [];
      optionNodes = [];
      listbox.replaceChildren();
      close({ dismissed: false });
      announce("");
      return;
    }

    const rawSuggestions = getSuggestions ? getSuggestions(trimmed) : {};
    const validApps = Array.isArray(rawSuggestions?.apps)
      ? rawSuggestions.apps.filter((h) => h?.listing)
      : [];
    const filters = Array.isArray(rawSuggestions?.filters)
      ? rawSuggestions.filters.filter(Boolean)
      : [];
    const signedIn = Boolean(isSignedIn?.());
    const showAtlas =
      signedIn &&
      atlasQuery === trimmed &&
      (atlasStatus === "loading" || (atlasStatus === "ready" && atlasResults.length > 0));

    if (validApps.length === 0 && filters.length === 0 && !showAtlas) {
      options = [];
      optionNodes = [];
      listbox.replaceChildren();
      close({ dismissed: false });
      announce("No suggestions");
      return;
    }

    const prevActiveId = activeIndex >= 0 ? options[activeIndex]?.key : null;
    options = [];
    optionNodes = [];
    const fragments = [];

    const buildGroup = (groupKey, labelText) => {
      const group = makeEl("div", null, "search-group");
      group.setAttribute("role", "group");
      const labelId = `${idPrefix}-group-${groupKey}`;
      const heading = makeEl("div", labelText, "search-group-label");
      heading.id = labelId;
      group.setAttribute("aria-labelledby", labelId);
      group.append(heading);
      return group;
    };

    const addOption = (group, entry, node) => {
      const idx = options.length;
      const optId = `${idPrefix}-${idx}`;
      node.id = optId;
      node.setAttribute("role", "option");
      node.setAttribute("aria-selected", "false");
      if (node.dataset) node.dataset.optionIndex = String(idx);
      else node.setAttribute("data-option-index", String(idx));
      options.push({ ...entry, id: optId });
      optionNodes.push(node);
      group.append(node);
    };

    // Section 1: Apps
    if (validApps.length > 0) {
      const group = buildGroup("apps", "Apps");
      for (const hit of validApps) {
        const listing = hit.listing;
        const opt = makeEl("div", null, "search-option search-option-app");
        const safeTitle =
          typeof listing.title === "string"
            ? listing.title
            : typeof listing.title === "number" && Number.isFinite(listing.title)
              ? String(listing.title)
              : "";
        if (isSafeIconPath(listing.cabinetIcon)) {
          const icon = makeEl("img", null, "search-option-icon");
          icon.src = listing.cabinetIcon;
          icon.alt = "";
          icon.width = 24;
          icon.height = 24;
          opt.append(icon);
        } else {
          const monoChar = (safeTitle || "?").slice(0, 1).toUpperCase();
          const badge = makeEl("span", monoChar, "search-option-monogram");
          badge.setAttribute("aria-hidden", "true");
          opt.append(badge);
        }
        const textWrap = makeEl("span", null, "search-option-text");
        const titleEl = makeEl("strong", safeTitle, "search-option-title");
        const metaParts = [];
        const resolvedCat =
          asTrimmedString(hit.resolvedCategory) || asTrimmedString(listing.category);
        const catLabel = resolvedCat ? displayFacetLabel("category", resolvedCat) : "";
        if (catLabel) metaParts.push(catLabel);
        const primaryGenre =
          asTrimmedString(listing.primaryGenre) ||
          asTrimmedString(listing.primary_genre) ||
          firstNonEmptyString(listing.genres);
        const genreLabel = primaryGenre ? displayFacetLabel("genre", primaryGenre) : "";
        if (genreLabel && !isDuplicateCategoryGenre(catLabel, genreLabel)) {
          metaParts.push(genreLabel);
        }
        const metaEl = makeEl("small", metaParts.join(" · "), "search-option-meta");
        textWrap.append(titleEl, metaEl);
        opt.append(textWrap);
        addOption(group, { type: "app", key: "app:" + listing.id, payload: listing }, opt);
      }
      fragments.push(group);
    }

    // Section 2: Filters
    if (filters.length > 0) {
      const group = buildGroup("filters", "Filters");
      for (const filter of filters) {
        const opt = makeEl("div", null, "search-option search-option-filter");
        const kindLabel = Object.hasOwn(FILTER_KIND_LABELS, filter.kind)
          ? FILTER_KIND_LABELS[filter.kind]
          : String(filter.kind ?? "");
        const label = makeEl("span", `${kindLabel}: ${filter.label || filter.value}`, "search-option-filter-label");
        const count = makeEl("span", `(${filter.count})`, "search-option-count");
        opt.append(label, count);
        addOption(
          group,
          { type: "filter", key: `filter:${filter.kind}:${filter.value}`, payload: filter },
          opt,
        );
      }
      fragments.push(group);
    }

    // Section 3: Atlas (lazy, signed-in only)
    if (showAtlas) {
      const group = buildGroup("atlas", "Atlas");
      if (atlasStatus === "loading") {
        const loading = makeEl("div", "Searching Atlas…", "search-atlas-loading");
        loading.setAttribute("aria-live", "polite");
        group.append(loading);
      } else {
        for (let i = 0; i < atlasResults.length; i++) {
          const item = atlasResults[i];
          const opt = makeEl("div", null, "search-option search-option-atlas");
          const textWrap = makeEl("span", null, "search-option-text");
          const titleEl = makeEl("strong", item.title || "Atlas result", "search-option-title");
          const snippetEl = makeEl("small", item.snippet || "", "search-option-meta");
          textWrap.append(titleEl);
          if (item.snippet) textWrap.append(snippetEl);
          opt.append(textWrap);
          addOption(group, { type: "atlas", key: `atlas:${i}:${item.title || ""}`, payload: item }, opt);
        }
      }
      fragments.push(group);
    }

    listbox.replaceChildren(...fragments);
    open();

    // Restore highlighted option if still present; otherwise stay at -1 so bare Enter preserves launch focus.
    const restoredIdx = prevActiveId ? options.findIndex((o) => o.key === prevActiveId) : -1;
    setActive(restoredIdx);
    const total = options.length;
    announce(total === 1 ? "1 suggestion available" : `${total} suggestions available`);
  }

  function scheduleAtlas(trimmed) {
    cancelAtlas();
    if (!isSignedIn?.() || typeof fetchAtlas !== "function" || trimmed.length < atlasMinChars || isIdShortcut(trimmed)) {
      atlasQuery = "";
      atlasStatus = "hidden";
      atlasResults = [];
      return;
    }
    atlasQuery = trimmed;
    atlasStatus = "loading";
    atlasResults = [];
    atlasTimer = setTimeout(async () => {
      atlasTimer = null;
      if (String(input.value ?? "").trim() !== trimmed || !isSignedIn?.()) {
        atlasStatus = "hidden";
        return;
      }
      const controller = typeof AbortController === "function" ? new AbortController() : null;
      atlasController = controller;
      try {
        const data = await fetchAtlas(trimmed, controller?.signal);
        if (atlasController !== controller) return;
        const rows = Array.isArray(data?.results) ? data.results.filter(Boolean) : [];
        if (String(input.value ?? "").trim() !== trimmed) return;
        if (rows.length > 0) {
          atlasStatus = "ready";
          atlasResults = rows;
        } else {
          atlasStatus = "hidden";
          atlasResults = [];
        }
        if (isOpen) renderDropdown(trimmed);
      } catch {
        if (atlasController !== controller) return;
        atlasStatus = "hidden";
        atlasResults = [];
        if (isOpen) renderDropdown(trimmed);
      } finally {
        if (atlasController === controller) atlasController = null;
      }
    }, atlasDebounceMs);
  }

  function activate(index) {
    const item = options[index];
    if (!item) return;
    close();
    if (item.type === "app") {
      onSelectApp?.(item.payload);
    } else if (item.type === "filter") {
      onSelectFilter?.(item.payload);
    } else if (item.type === "atlas") {
      if (onSelectAtlas) onSelectAtlas(item.payload);
      else if (isSafeResultUrl(item.payload?.url) && typeof globalThis.location?.assign === "function") {
        globalThis.location.assign(item.payload.url.trim());
      }
    }
  }

  function handleInput() {
    clearBlurTimer();
    userDismissed = false;
    const raw = String(input.value ?? "");
    const trimmed = raw.trim();
    lastRenderedQuery = trimmed;
    if (isIdShortcut(trimmed)) {
      cancelAtlas();
      atlasStatus = "hidden";
      atlasQuery = "";
      close({ dismissed: false });
      return;
    }
    onQueryChange?.(trimmed);
    scheduleAtlas(trimmed);
    renderDropdown(trimmed);
  }

  function handleKeydown(event) {
    if (event.isComposing || event.altKey || event.ctrlKey || event.metaKey) return;
    const trimmed = String(input.value ?? "").trim();

    if (event.key === "Enter" && isIdShortcut(trimmed)) {
      event.preventDefault();
      close();
      onIdShortcut?.(trimmed);
      return;
    }

    if (event.key === "Escape") {
      if (isOpen) {
        event.preventDefault();
        event.stopPropagation?.();
        close();
      }
      return;
    }

    if (event.key === "ArrowDown") {
      if (isOpen && options.length > 0) {
        event.preventDefault();
        const next = activeIndex < 0 ? 0 : (activeIndex + 1) % options.length;
        setActive(next);
        return;
      }
      if (!isOpen && trimmed && !isIdShortcut(trimmed)) {
        userDismissed = false;
        lastRenderedQuery = trimmed;
        if (atlasQuery !== trimmed) scheduleAtlas(trimmed);
        renderDropdown(trimmed);
        if (isOpen && options.length > 0) {
          event.preventDefault();
          setActive(0);
          return;
        }
      }
      onFallbackKey?.(event);
      return;
    }

    if (event.key === "ArrowUp") {
      if (isOpen && options.length > 0) {
        event.preventDefault();
        const prev = activeIndex <= 0 ? options.length - 1 : activeIndex - 1;
        setActive(prev);
        return;
      }
      return;
    }

    if (event.key === "Enter") {
      if (isOpen && activeIndex >= 0 && options[activeIndex]) {
        event.preventDefault();
        activate(activeIndex);
        return;
      }
      close();
      onFallbackKey?.(event);
    }
  }

  function handleFocus() {
    clearBlurTimer();
    clearOutsidePointerPending();
    userDismissed = false;
    const trimmed = String(input.value ?? "").trim();
    if (trimmed && !isIdShortcut(trimmed) && !isOpen) {
      lastRenderedQuery = trimmed;
      if (atlasQuery !== trimmed) scheduleAtlas(trimmed);
      renderDropdown(trimmed);
    }
  }

  function handleBlur() {
    if (outsidePointerActive) return;
    clearBlurTimer();
    blurTimer = setTimeout(() => {
      blurTimer = null;
      if (!outsidePointerActive && doc?.activeElement !== input) {
        close();
      }
    }, 0);
  }

  function handleListboxOptionDown(event) {
    if (!isOpen) return;
    if (typeof event?.button === "number" && event.button !== 0) return;
    const target = event.target?.closest?.('[role="option"]');
    if (!target) {
      event.preventDefault();
      clearBlurTimer();
      return;
    }
    const rawIdx = target.dataset?.optionIndex ?? target.getAttribute?.("data-option-index");
    const idx = Number(rawIdx);
    if (!Number.isInteger(idx) || idx < 0 || idx >= options.length) return;
    event.preventDefault();
    clearBlurTimer();
    activate(idx);
  }

  function handleDocumentPointerdown(event) {
    if (!isOpen) return;
    const target = event?.target;
    if (target === input || listbox.contains?.(target)) return;
    // Non-primary buttons (e.g. right-click button === 2 opening a context menu)
    // do not activate an underlying click target and may never emit pointerup.
    if (typeof event?.button === "number" && event.button !== 0) {
      clearOutsidePointerPending();
      close();
      return;
    }
    // If the listbox is rendered in normal document flow (static/relative), closing
    // immediately on pointerdown shifts targets below it upward before mouseup/click.
    // Defer closing until after pointerup/click finishes so clicked buttons stay put.
    if (isInFlowListbox()) {
      clearBlurTimer();
      clearOutsidePointerPending();
      outsidePointerActive = true;
      const win =
        typeof doc?.defaultView?.addEventListener === "function"
          ? doc.defaultView
          : null;
      const finishOutside = () => {
        if (outsidePointerFallbackTimer !== null) {
          clearTimeout(outsidePointerFallbackTimer);
          outsidePointerFallbackTimer = null;
        }
        if (pendingOutsideUpCleanup) {
          const cleanup = pendingOutsideUpCleanup;
          pendingOutsideUpCleanup = null;
          cleanup();
        }
        if (outsideCloseTimer !== null) return;
        outsideCloseTimer = setTimeout(() => {
          outsideCloseTimer = null;
          outsidePointerActive = false;
          close();
        }, 0);
      };
      const finishImmediate = () => {
        clearOutsidePointerPending();
        close();
      };
      doc?.addEventListener?.("pointerup", finishOutside, CAPTURE_OPTS);
      doc?.addEventListener?.("pointercancel", finishOutside, CAPTURE_OPTS);
      doc?.addEventListener?.("contextmenu", finishImmediate, CAPTURE_OPTS);
      win?.addEventListener?.("blur", finishImmediate);
      outsidePointerFallbackTimer = setTimeout(finishImmediate, outsideTimeoutMs);
      pendingOutsideUpCleanup = () => {
        doc?.removeEventListener?.("pointerup", finishOutside, CAPTURE_OPTS);
        doc?.removeEventListener?.("pointercancel", finishOutside, CAPTURE_OPTS);
        doc?.removeEventListener?.("contextmenu", finishImmediate, CAPTURE_OPTS);
        win?.removeEventListener?.("blur", finishImmediate);
      };
      return;
    }
    close();
  }

  input.addEventListener("input", handleInput);
  input.addEventListener("keydown", handleKeydown);
  input.addEventListener("focus", handleFocus);
  input.addEventListener("blur", handleBlur);
  listbox.addEventListener("pointerdown", handleListboxOptionDown);
  listbox.addEventListener("mousedown", handleListboxOptionDown);
  doc?.addEventListener?.("pointerdown", handleDocumentPointerdown);

  return {
    open,
    close: () => close(),
    refresh() {
      const trimmed = String(input.value ?? "").trim();
      if (isOpen || (!userDismissed && trimmed && trimmed === lastRenderedQuery && doc?.activeElement === input)) {
        renderDropdown(trimmed);
      } else {
        options = [];
        optionNodes = [];
        listbox.replaceChildren();
        close({ dismissed: userDismissed });
      }
    },
    isOpen: () => isOpen,
    getActiveIndex: () => activeIndex,
    getOptions: () => [...options],
    destroy() {
      cancelAtlas();
      clearBlurTimer();
      clearOutsidePointerPending();
      input.removeEventListener("input", handleInput);
      input.removeEventListener("keydown", handleKeydown);
      input.removeEventListener("focus", handleFocus);
      input.removeEventListener("blur", handleBlur);
      listbox.removeEventListener("pointerdown", handleListboxOptionDown);
      listbox.removeEventListener("mousedown", handleListboxOptionDown);
      doc?.removeEventListener?.("pointerdown", handleDocumentPointerdown);
      close();
    },
  };
}
