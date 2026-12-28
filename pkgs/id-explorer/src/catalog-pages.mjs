// Current, visible publications only. A token is an exact Unicode word,
// category or genre. Index rows carry no manifest, history or package bytes.
const BATCH = 128;
const MAX_PAGE = 40;
const seedIndexes = new WeakMap();

function valid(condition) {
  if (!condition) throw Object.assign(new Error("Invalid catalog page."), { status: 400 });
}

function words(text) {
  return text.normalize("NFKC").toLowerCase().match(/[\p{L}\p{M}\p{N}]+/gu) ?? [];
}

function entry(listing, id) {
  const tokens = new Set(["all", "publisher:" + listing.namespace]);
  const category = listing.category || (listing.namespace === "id" ? "tools" : "community");
  tokens.add("category:" + category);
  if (listing.kind) tokens.add("kind:" + listing.kind);
  if (listing.systemId) tokens.add("systemId:" + listing.systemId);
  const list = values => Array.isArray(values) ? values : [];
  for (const genre of [listing.primaryGenre, ...list(listing.genres)]) {
    if (typeof genre === "string" && genre) tokens.add("genre:" + genre);
  }
  for (const text of [listing.name, listing.title, ...list(listing.tags)]) {
    if (typeof text === "string") for (const word of words(text)) tokens.add("word:" + word);
  }
  const apps = Number(listing.kind === "app" && !listing.service);
  const versions = Number(apps && typeof listing.version === "string" && !!listing.version.trim());
  // One visible binding per app. Never infer a variant from a platform
  // claim or count the publisher's private version history.
  const variants = Number(versions && /^[0-9a-f]{64}$/.test(listing.sha256 ?? listing.wasmSha256));
  return { id, tokens, apps, versions, variants };
}

function parse({ publisher = "", q = "", genre = "", category = "", kind, systemId, limit = 20, cursor = "" }) {
  valid(Number.isSafeInteger(limit) && limit > 0 && limit <= MAX_PAGE);
  valid(typeof q === "string" && q.length <= 128);
  const terms = [...new Set(words(q).map(word => "word:" + word))].sort();
  valid(terms.length <= 6 && (!q.trim() || terms.length > 0));
  for (const [key, value] of [["genre", genre], ["category", category]]) {
    valid(typeof value === "string" && (!value || /^[a-z0-9][a-z0-9-]{0,63}$/.test(value)));
    if (value) terms.push(key + ":" + value);
  }
  if (kind !== undefined) {
    valid(["app", "platform", "cartridge", "cartridge-machine", "fixture-subset", "fixture"].includes(kind));
    terms.push("kind:" + kind);
  }
  if (systemId !== undefined) {
    valid(typeof systemId === "string" && systemId.length <= 64 && /^[a-z0-9]+(?:-[a-z0-9]+)*$/.test(systemId));
    terms.push("systemId:" + systemId);
  }
  if (publisher) terms.push("publisher:" + publisher);
  if (!terms.length) terms.push("all");
  // The continuation is an opaque seek position, never authorization or
  // a trusted count. Every request rechecks the currently visible rows.
  const encode = key => btoa(encodeURIComponent(JSON.stringify([1, terms, key])))
    .replaceAll("+", "-").replaceAll("/", "_").replace(/=+$/, "");
  let key = "";
  if (cursor !== "") {
    valid(typeof cursor === "string" && cursor.length <= 4096 && /^[A-Za-z0-9_-]+$/.test(cursor));
    try {
      key = JSON.parse(decodeURIComponent(atob(cursor.replaceAll("-", "+").replaceAll("_", "/"))))[2];
    } catch {
      valid(false);
    }
    valid(typeof key === "string" && /^[br].{1,256}$/u.test(key) && encode(key) === cursor);
  }
  return { terms, limit, key, encode };
}

const zero = () => ({ listings: 0, apps: 0, versions: 0, variants: 0 });
function add(sum, row) {
  sum.listings += row.listings ?? 1;
  sum.apps += row.apps;
  sum.versions += row.versions;
  sum.variants += row.variants;
  return sum;
}

function bundled(seeds) {
  if (seedIndexes.has(seeds)) return seedIndexes.get(seeds);
  const terms = new Map();
  for (const id of [...seeds.keys()].sort()) {
    const row = entry(seeds.get(id), id);
    for (const term of row.tokens) {
      if (!terms.has(term)) terms.set(term, { rows: [], count: zero() });
      const group = terms.get(term);
      group.rows.push(row);
      add(group.count, row);
    }
  }
  seedIndexes.set(seeds, terms);
  return terms;
}

function after(rows, id) {
  let lo = 0, hi = rows.length;
  while (lo < hi) {
    const mid = Math.floor((lo + hi) / 2);
    if (rows[mid].id <= id) lo = mid + 1;
    else hi = mid;
  }
  return lo;
}

function indexed(catalog) {
  return !!catalog.one("SELECT 1 FROM sqlite_master WHERE type='table' AND name='catalog_hits'");
}

function insert(catalog, rows) {
  const hits = [];
  for (const { id, namespace, name, manifest, sha256 } of rows) {
    const row = entry({ ...JSON.parse(manifest), namespace, name, sha256 }, id);
    for (const term of row.tokens) hits.push([term, id, row.apps, row.versions, row.variants]);
  }
  if (!hits.length) return;
  catalog.rows(`INSERT INTO catalog_hits(term,id,apps,versions,variants)
    SELECT json_extract(value,'$[0]'),json_extract(value,'$[1]'),json_extract(value,'$[2]'),
      json_extract(value,'$[3]'),json_extract(value,'$[4]') FROM json_each(?)`, JSON.stringify(hits));
}

export function preparePageIndex(catalog, visible) {
  if (catalog.one("SELECT 1 FROM sqlite_master WHERE type='table' AND name='catalog_index_features'")) {
    if (catalog.one("SELECT 1 FROM catalog_index_features WHERE feature='publisher'")) return;
  } else {
    catalog.rows("CREATE TABLE catalog_index_features(feature TEXT PRIMARY KEY)");
  }
  if (!indexed(catalog)) {
    buildIndex(catalog, visible);
    catalog.rows("INSERT INTO catalog_index_features(feature) VALUES('kind-system')");
  } else {
    // Older private indexes predate publisher search. Copy only the
    // visible 'all' postings. A write before this first read may already
    // have contributed a publisher posting, so rebuild its tally once.
    catalog.rows(`INSERT OR IGNORE INTO catalog_hits(term,id,apps,versions,variants)
      SELECT 'publisher:'||r.namespace,h.id,h.apps,h.versions,h.variants
      FROM catalog_hits h JOIN releases r ON r.id=h.id WHERE h.term='all'`);
    catalog.rows(`INSERT OR REPLACE INTO catalog_tallies
      SELECT term,count(*),sum(apps),sum(versions),sum(variants)
      FROM catalog_hits WHERE term GLOB 'publisher:*' GROUP BY term`);
  }
  catalog.rows("INSERT INTO catalog_index_features(feature) VALUES('publisher')");
}

function buildIndex(catalog, visible) {
  // The store host initializes this in transactionSync before writes. Legacy installations
  // had at most 256 publisher rows. Migrate in bounded manifest batches.
  catalog.rows(`CREATE TABLE catalog_hits (term TEXT NOT NULL, id TEXT NOT NULL,
    apps INTEGER, versions INTEGER, variants INTEGER, PRIMARY KEY(term,id)) WITHOUT ROWID`);
  catalog.rows("CREATE INDEX catalog_hits_id ON catalog_hits(id)");
  catalog.rows(`CREATE TABLE catalog_tallies (term TEXT PRIMARY KEY, listings INTEGER,
    apps INTEGER, versions INTEGER, variants INTEGER)`);
  let last = "";
  while (true) {
    const rows = catalog.rows(`SELECT r.id,r.namespace,r.name,r.manifest,r.sha256
      FROM releases r WHERE r.id > ? AND ${visible} ORDER BY r.id LIMIT 32`, last);
    insert(catalog, rows);
    if (rows.length < 32) break;
    last = rows.at(-1).id;
  }
  catalog.rows(`INSERT INTO catalog_tallies SELECT term,count(*),sum(apps),sum(versions),
    sum(variants) FROM catalog_hits GROUP BY term`);
}

// Kept in the same transaction as the current release and moderation state.
// A second Catalog handle may write after another handle built the index.
export function refreshPageIndex(catalog, id, visible) {
  if (!indexed(catalog)) return;
  const old = catalog.one("SELECT apps,versions,variants FROM catalog_hits WHERE id=? LIMIT 1", id);
  if (old) {
    catalog.rows(`UPDATE catalog_tallies SET listings=listings-1,apps=apps-?,
      versions=versions-?,variants=variants-? WHERE term IN
      (SELECT term FROM catalog_hits WHERE id=?)`, old.apps, old.versions, old.variants, id);
    catalog.rows(`DELETE FROM catalog_tallies WHERE listings=0 AND term IN
      (SELECT term FROM catalog_hits WHERE id=?)`, id);
    catalog.rows("DELETE FROM catalog_hits WHERE id=?", id);
  }
  const rows = catalog.rows(`SELECT r.id,r.namespace,r.name,r.manifest,r.sha256
    FROM releases r WHERE r.id=? AND ${visible}`, id);
  if (!rows.length) return;
  insert(catalog, rows);
  catalog.rows(`INSERT INTO catalog_tallies
    SELECT term,1,apps,versions,variants FROM catalog_hits WHERE id=?
    ON CONFLICT(term) DO UPDATE SET listings=listings+1,apps=apps+excluded.apps,
      versions=versions+excluded.versions,variants=variants+excluded.variants`, id);
}

// Existing indexed stores need these postings only when a client first
// filters by type. Read just the visible IDs, including any writes made
// before migration, then replace their tallies once in the same transaction.
function prepareTypes(catalog) {
  if (catalog.one("SELECT 1 FROM catalog_index_features WHERE feature='kind-system'")) return;
  for (const field of ["kind", "systemId"]) {
    catalog.rows(`INSERT OR IGNORE INTO catalog_hits(term,id,apps,versions,variants)
      SELECT '${field}:'||json_extract(r.manifest,'$.${field}'),h.id,h.apps,h.versions,h.variants
      FROM catalog_hits h JOIN releases r ON r.id=h.id
      WHERE h.term='all' AND json_type(r.manifest,'$.${field}')='text'`);
    catalog.rows(`INSERT OR REPLACE INTO catalog_tallies
      SELECT term,count(*),sum(apps),sum(versions),sum(variants)
      FROM catalog_hits WHERE term GLOB '${field}:*' GROUP BY term`);
  }
  catalog.rows("INSERT INTO catalog_index_features(feature) VALUES('kind-system')");
}

export function selectPage(catalog, query, visible, now, includeBundled = false) {
  const { terms, key, limit, encode } = parse(query);
  preparePageIndex(catalog, visible);
  if (query.kind || query.systemId) prepareTypes(catalog);
  const builtins = bundled(catalog.seeds);
  const counts = terms.map(term => {
    const sum = catalog.one("SELECT * FROM catalog_tallies WHERE term=?", term) ?? zero();
    return { term, ...add(sum, builtins.get(term)?.count ?? zero()) };
  });
  const [first] = counts.sort((a, b) => a.listings - b.listings);
  const candidates = [];
  if (!includeBundled && !key.startsWith("r")) {
    const rows = builtins.get(first.term)?.rows ?? [];
    const start = after(rows, key.slice(1));
    for (const row of rows.slice(start, start + BATCH + 1)) {
      candidates.push({ ...row, key: "b" + row.id, match: terms.every(term => row.tokens.has(term)) });
    }
  }
  // Limit the driving posting list before intersections. A sparse compound
  // query can produce a short page with a continuation. Never OFFSET or
  // scan unrelated manifests when searching for a hard-to-find match.
  if (candidates.length <= BATCH) {
    const others = terms.filter(term => term !== first.term);
    const predicates = others.map(() =>
      "EXISTS(SELECT 1 FROM catalog_hits x WHERE x.term=? AND x.id=h.id)").join(" AND ") || "1";
    const rows = catalog.rows(`SELECT h.id,h.apps,h.versions,h.variants,
      (${predicates}) AS matched FROM catalog_hits h WHERE h.term=? AND h.id>?
      ORDER BY h.id LIMIT ?`, ...others, first.term, key.startsWith("r") ? key.slice(1) : "",
    BATCH + 1 - candidates.length);
    for (const row of rows) candidates.push({ ...row, key: "r" + row.id, match: row.matched });
  }
  const matched = candidates.slice(0, BATCH).filter(row => row.match);
  const page = matched.slice(0, limit);
  const last = matched.length > limit ? page.at(-1) :
    candidates.length > BATCH ? candidates[BATCH - 1] : null;
  const totals = terms.length === 1 ? first : matched.reduce(add, zero());
  const { listings, apps, versions, variants } = totals;
  return {
    ids: [...(includeBundled ? catalog.seeds.keys() : []), ...page.map(row => row.id)],
    nextCursor: last ? encode(last.key) : null,
    counts: {
      scope: "Published listings visible to this server for this query",
      query: { ...(query.publisher ? { publisher: query.publisher } : {}),
        ...(query.kind ? { kind: query.kind } : {}), ...(query.systemId ? { systemId: query.systemId } : {}),
        q: query.q ?? "", category: query.category ?? "", genre: query.genre ?? "" },
      observedAt: new Date(now).toISOString(),
      atLeast: { listings, apps, versions, variants },
    },
  };
}
