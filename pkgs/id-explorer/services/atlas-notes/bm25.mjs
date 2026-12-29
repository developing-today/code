// Pure JavaScript Okapi BM25 inverted index builder and query scorer (#28661).
//
// Formula (Lucene / Robertson-Sparck Jones positive IDF):
//   IDF(t)      = ln(1 + (N - df(t) + 0.5) / (df(t) + 0.5))
//   tf(t, d)    = sum_f(weight[f] * count_f(t, d))
//   dl(d)       = sum_f(weight[f] * len_f(d))
//   score(t, d) = IDF(t) * (tf * (k1 + 1)) / (tf + k1 * (1 - b + b * (dl / avgdl)))
//
// Query terms are deduplicated via NFC-normalized Unicode tokenization.

export const BM25_SCHEMA = "id.atlas.bm25-index/v1";
export const DEFAULT_K1 = 1.2;
export const DEFAULT_B = 0.75;
export const DEFAULT_WEIGHTS = Object.freeze({
  title: 3,
  tags: 2,
  slug: 2,
  body: 1,
});

const TOKEN_RE = /[\p{L}\p{M}\p{N}]+/gu;

function compareLex(a, b) {
  return a < b ? -1 : a > b ? 1 : 0;
}

/**
 * Unicode-safe NFC lowercase tokenization matching Atlas Notes semantics.
 */
export function tokenize(text) {
  if (text === null || text === undefined) return [];
  const normalized = String(text).normalize("NFC").toLowerCase();
  return normalized.match(TOKEN_RE) ?? [];
}

function normalizeTags(tags) {
  if (Array.isArray(tags)) return tags.map(t => String(t ?? "").trim()).filter(Boolean);
  if (typeof tags === "string") {
    return tags
      .split(/[,;]+/)
      .map(t => t.trim())
      .filter(Boolean);
  }
  return [];
}

function countFieldTokens(tokens, weight, termCounts) {
  if (!weight || tokens.length === 0) return 0;
  for (const token of tokens) {
    termCounts.set(token, (termCounts.get(token) ?? 0) + weight);
  }
  return weight * tokens.length;
}

/**
 * Build a compact, deterministic, JSON-serializable BM25 inverted index.
 */
export function createBm25Index(docs, options = {}) {
  const k1 = Number.isFinite(options.k1) && options.k1 >= 0 ? options.k1 : DEFAULT_K1;
  const b =
    Number.isFinite(options.b) && options.b >= 0 && options.b <= 1 ? options.b : DEFAULT_B;
  const weights = {
    title: options.weights?.title ?? DEFAULT_WEIGHTS.title,
    tags: options.weights?.tags ?? DEFAULT_WEIGHTS.tags,
    slug: options.weights?.slug ?? DEFAULT_WEIGHTS.slug,
    body: options.weights?.body ?? DEFAULT_WEIGHTS.body,
  };

  const ordered = [...(docs ?? [])].sort((a, bDoc) =>
    compareLex(String(a?.id ?? ""), String(bDoc?.id ?? "")),
  );

  const indexedDocs = [];
  const postingLists = new Map();
  let totalDl = 0;

  for (let docIdx = 0; docIdx < ordered.length; docIdx++) {
    const raw = ordered[docIdx];
    const id = String(raw.id ?? docIdx);
    const kind = raw.kind ? String(raw.kind) : "note";
    const slug = raw.slug ? String(raw.slug) : "";
    const title = raw.title ? String(raw.title) : "";
    const tags = normalizeTags(raw.tags);
    const body = raw.body ?? raw.text ?? "";

    const termCounts = new Map();
    let dl = 0;
    dl += countFieldTokens(tokenize(title), weights.title, termCounts);
    dl += countFieldTokens(tokenize(tags.join(" ")), weights.tags, termCounts);
    dl += countFieldTokens(tokenize(slug), weights.slug, termCounts);
    dl += countFieldTokens(tokenize(body), weights.body, termCounts);

    totalDl += dl;

    const entry = {
      id,
      kind,
      slug,
      title,
      tags,
      dl,
    };
    if (raw.category !== undefined && raw.category !== null) entry.category = String(raw.category);
    if (raw.path !== undefined && raw.path !== null) entry.path = String(raw.path);
    if (raw.url !== undefined && raw.url !== null) entry.url = String(raw.url);
    if (raw.storeUrl !== undefined && raw.storeUrl !== null) entry.storeUrl = String(raw.storeUrl);
    if (raw.provenance_id !== undefined && raw.provenance_id !== null) {
      entry.provenance_id = String(raw.provenance_id);
    }

    indexedDocs.push(entry);

    for (const [term, tf] of termCounts) {
      let list = postingLists.get(term);
      if (!list) {
        list = [];
        postingLists.set(term, list);
      }
      list.push([docIdx, tf]);
    }
  }

  const sortedTerms = [...postingLists.keys()].sort(compareLex);
  const df = {};
  const postings = {};
  for (const term of sortedTerms) {
    const list = postingLists.get(term);
    df[term] = list.length;
    postings[term] = list;
  }

  const docCount = indexedDocs.length;
  const avgdl = docCount > 0 ? totalDl / docCount : 0;

  return {
    schema: BM25_SCHEMA,
    k1,
    b,
    weights,
    docCount,
    avgdl,
    docs: indexedDocs,
    df,
    postings,
  };
}

/**
 * Score and rank documents in a BM25 index (live or JSON-parsed).
 */
export function searchBm25(index, query, options = {}) {
  if (!index || !index.docCount || !index.postings) return [];
  const queryTerms = [...new Set(tokenize(query))];
  if (queryTerms.length === 0) return [];

  const k1 = Number.isFinite(index.k1) ? index.k1 : DEFAULT_K1;
  const b = Number.isFinite(index.b) ? index.b : DEFAULT_B;
  const docCount = index.docCount;
  const avgdl = index.avgdl > 0 ? index.avgdl : 0;

  const allowedKinds =
    options.kind === undefined || options.kind === null || options.kind === ""
      ? null
      : options.kind instanceof Set
        ? options.kind
        : Array.isArray(options.kind)
          ? new Set(options.kind)
          : new Set([String(options.kind)]);

  const filterFn = typeof options.filter === "function" ? options.filter : null;
  const scores = new Map();
  const matched = new Map();

  for (const term of queryTerms) {
    if (!Object.prototype.hasOwnProperty.call(index.postings, term)) continue;
    const list = index.postings[term];
    const termDf = Object.prototype.hasOwnProperty.call(index.df, term)
      ? index.df[term]
      : list.length;
    const idf = Math.log(1 + (docCount - termDf + 0.5) / (termDf + 0.5));

    for (const [docIdx, tf] of list) {
      const doc = index.docs[docIdx];
      if (!doc) continue;
      if (allowedKinds && !allowedKinds.has(doc.kind)) continue;
      if (filterFn && !filterFn(doc)) continue;

      const norm = avgdl > 0 ? 1 - b + b * (doc.dl / avgdl) : 1;
      const denom = tf + k1 * norm;
      const contrib = denom > 0 ? idf * ((tf * (k1 + 1)) / denom) : 0;

      scores.set(docIdx, (scores.get(docIdx) ?? 0) + contrib);
      let terms = matched.get(docIdx);
      if (!terms) {
        terms = [];
        matched.set(docIdx, terms);
      }
      terms.push(term);
    }
  }

  const hits = [];
  for (const [docIdx, score] of scores) {
    const doc = index.docs[docIdx];
    hits.push({
      id: doc.id,
      doc,
      score,
      terms: matched.get(docIdx),
    });
  }

  hits.sort((a, bHit) => bHit.score - a.score || compareLex(a.id, bHit.id));

  if (options.limit !== undefined && options.limit !== null) {
    const limit = Number(options.limit);
    if (Number.isFinite(limit) && limit >= 0) {
      return hits.slice(0, Math.floor(limit));
    }
  }
  return hits;
}
