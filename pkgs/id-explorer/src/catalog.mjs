// SQL and all mutations stay synchronous. The owning Durable Object wraps
// each write or download in storage.transactionSync, including quota checks.
import { preparePageIndex, refreshPageIndex, selectPage } from "./catalog-pages.mjs";
import { DEFAULT_ALLOWANCE, PublicationAllowances } from "./publication-allowances.mjs";
import { DEFAULT_ALIASES } from "./default-aliases.mjs";
import {
  computeClusterOverlay,
  createPlacementState,
  moveCabinetManual,
  placeNextCabinet,
  rerollAllCabinets,
  shuffleWarehouse,
  syncCabinetRegistration,
} from "../super/warehouse-placement.mjs";

const PERSONAL = /^u-[a-f0-9]{64}$/;
const GROUP = /^g-[a-z0-9][a-z0-9-]{0,62}$/;
const TTL = 90_000;
const THROTTLE_GRACE_TTL = 5 * 60_000;
const START_WINDOW = 5 * 60_000;
const MAX_VISITS = 100_000;
const REPLAY_COUNTS_TTL = 5 * 60_000;

export function playHoursFromMs(ms) {
  return Math.round(((ms || 0) / 3_600_000) * 10) / 10;
}

export function playMinutesFromMs(ms) {
  const safe = Number.isFinite(ms) && ms > 0 ? ms : 0;
  return Math.floor(safe / 60_000);
}

/**
 * Computes the server-timed play duration delta between `seen` and `now`.
 * When `allowGrace` is enabled (background-tab throttled intervals), elapsed
 * times inside `(ttl, graceTtl]` are clamped to `ttl` instead of dropping to 0.
 */
export function computePlayDelta(seen, now, { ttl = TTL, graceTtl = THROTTLE_GRACE_TTL, allowGrace = false } = {}) {
  if (seen === null || seen === undefined || !Number.isFinite(seen) || !Number.isFinite(now)) return 0;
  const elapsed = now - seen;
  if (elapsed <= 0) return 0;
  if (elapsed < ttl) return elapsed;
  if (allowGrace && elapsed <= graceTtl) return ttl;
  return 0;
}

// One replaceable public snapshot per SQLite handle. No actor, permissions,
// admin view or user-specific lists ever enter it. Separate Catalog instances
// backed by the same database must invalidate one another's snapshot.
const shared = new WeakMap();
const publicationWatchers = new WeakMap();
const seedPlacementCache = new Map();
const decisionId = /^content\/raw-blake3-256\.[a-f0-9]{64}$/;
const rationales = new Set(["impersonation", "misattribution", "fraud-deception",
  "abusive-content", "not-substantiated", "other-with-note"]);
// Keep the manual listing hide and local object suspension independent.
// All callers bind r to the current publisher release, never its manifest.
const visiblePackage = `NOT EXISTS (SELECT 1 FROM hidden_releases h WHERE h.id = r.id)
  AND NOT EXISTS (SELECT 1 FROM package_decisions d WHERE d.sha256 = r.sha256 AND d.suspended = 1)`;

function requireValue(ok, message, status = 400) {
  if (!ok) throw Object.assign(new Error(message), { status });
}

function checkedName(value) {
  requireValue(typeof value === "string" && value.trim() &&
    !/[\0\uD800-\uDFFF]/u.test(value), "Enter a valid name.");
  const name = value.normalize("NFC");
  requireValue([...name].length <= 256, "Use at most 256 characters.");
  return name;
}

function personal(id) {
  return typeof id === "string" && PERSONAL.test(id);
}

// Lifetime users per title and the visit_order size, kept by triggers so a
// first visit and a projection no longer count every lifetime row (#29589).
// A store that cannot create triggers keeps counting the tables.
// Lifetime users only ever grow. A visit record that leaves the table (it
// is recycled at capacity) keeps its account-title key in visit_retired, so
// the account is not counted a second time when it returns. Only the newest
// RETIRED_KEYS keys are kept: an account retired before those is counted again.
const RETIRED_KEYS = 1_000_000;
const COUNT_TRIGGERS = ["visits_users_first", "visits_retire_delete", "visits_count_insert", "visits_count_delete",
  "visit_order_count_insert", "visit_order_count_delete"];
// The counters written before retired keys existed; such a store keeps them.
const COUNTED_BEFORE_RETIRED = ["visits_users_insert", "visits_count_insert", "visits_count_delete",
  "visit_order_count_insert", "visit_order_count_delete"];
const RETIRED_TRIGGERS = ["visits_users_delete", "visits_users_insert"];
function retireTriggers(rows) {
  rows(`CREATE TABLE IF NOT EXISTS visit_retired (
    seq INTEGER PRIMARY KEY, id TEXT NOT NULL, actor TEXT NOT NULL, UNIQUE(id, actor))`);
  rows(`CREATE TRIGGER visits_users_first AFTER INSERT ON visits BEGIN
    INSERT INTO visit_users(id, n) SELECT NEW.id, 1
      WHERE NOT EXISTS (SELECT 1 FROM visit_retired WHERE id = NEW.id AND actor = NEW.actor)
      ON CONFLICT(id) DO UPDATE SET n = n + 1;
    DELETE FROM visit_retired WHERE id = NEW.id AND actor = NEW.actor;
  END`);
  rows(`CREATE TRIGGER visits_retire_delete AFTER DELETE ON visits BEGIN
    INSERT OR IGNORE INTO visit_retired(id, actor) VALUES (OLD.id, OLD.actor);
  END`);
}
function countedTables(rows) {
  try {
    rows("CREATE TABLE IF NOT EXISTS visit_users (id TEXT PRIMARY KEY, n INTEGER NOT NULL)");
    rows("CREATE TABLE IF NOT EXISTS table_counts (name TEXT PRIMARY KEY, n INTEGER NOT NULL)");
    const present = new Set(rows("SELECT name FROM sqlite_master WHERE type = 'trigger'").map(r => r.name));
    if (COUNT_TRIGGERS.every(name => present.has(name))) return true;
    if (COUNTED_BEFORE_RETIRED.every(name => present.has(name))) {
      // Its counters already include records recycled earlier, so keep them.
      // Accounts recycled before this upgrade count again if they return.
      rows("DROP TRIGGER IF EXISTS visits_users_insert");
      retireTriggers(rows);
      return true;
    }
    for (const name of [...COUNT_TRIGGERS, ...RETIRED_TRIGGERS]) rows(`DROP TRIGGER IF EXISTS ${name}`);
    rows("DROP TABLE IF EXISTS visit_retired");
    retireTriggers(rows);
    rows(`CREATE TRIGGER visits_count_insert AFTER INSERT ON visits BEGIN
      INSERT INTO table_counts(name, n) VALUES ('visits', 1) ON CONFLICT(name) DO UPDATE SET n = n + 1;
    END`);
    rows(`CREATE TRIGGER visits_count_delete AFTER DELETE ON visits BEGIN
      UPDATE table_counts SET n = n - 1 WHERE name = 'visits';
    END`);
    rows(`CREATE TRIGGER visit_order_count_insert AFTER INSERT ON visit_order BEGIN
      INSERT INTO table_counts(name, n) VALUES ('visit_order', 1) ON CONFLICT(name) DO UPDATE SET n = n + 1;
    END`);
    rows(`CREATE TRIGGER visit_order_count_delete AFTER DELETE ON visit_order BEGIN
      UPDATE table_counts SET n = n - 1 WHERE name = 'visit_order';
    END`);
    // Rows written before the triggers existed are counted once, here.
    rows("DELETE FROM visit_users");
    rows("DELETE FROM table_counts");
    if (rows("SELECT 1 FROM visits LIMIT 1").length) {
      rows("INSERT INTO visit_users(id, n) SELECT id, count(*) FROM visits GROUP BY id");
      rows("INSERT INTO table_counts(name, n) SELECT 'visits', count(*) FROM visits");
    }
    if (rows("SELECT 1 FROM visit_order LIMIT 1").length) rows("INSERT INTO table_counts(name, n) SELECT 'visit_order', count(*) FROM visit_order");
    return true;
  } catch {
    return false;
  }
}

function checkActor(actor) {
  requireValue(personal(actor?.id), "A personal identity is required.", 403);
}

function groupedGrants(rows) {
  const groups = new Map();
  for (const { namespace, member } of rows) {
    if (!groups.has(namespace)) groups.set(namespace, []);
    groups.get(namespace).push(member);
  }
  return Array.from(groups, ([namespace, members]) => ({ namespace, members }));
}

export class Catalog {
  #sql;
  #localPackageDecision;
  #counted = false;
  #allowances;
  #drafts = new WeakSet();
  #publicPages = false;
  #retiredKeys;
  #replaysRefreshed = null;

  constructor(sql, seeds, { retiredKeys = RETIRED_KEYS, localPackageDecision } = {}) {
    this.#sql = sql;
    this.#localPackageDecision = localPackageDecision;
    this.#retiredKeys = retiredKeys;
    this.rows = (query, ...params) => sql.exec(query, ...params).toArray();
    this.one = (...args) => this.rows(...args)[0];
    this.seeds = new Map(seeds.map(seed => [seed.id, seed]));
    this.defaults = new Map(seeds.map(seed => [checkedName(seed.name), seed.id]));
    // Keep published app IDs and existing links stable. As with any other
    // bundled alias, an explicit admin assignment or removal wins.
    for (const [id, alias] of DEFAULT_ALIASES) {
      if (this.seeds.get(id)?.namespace === "id" && !this.defaults.has(alias)) this.defaults.set(alias, id);
    }
    this.rows(`CREATE TABLE IF NOT EXISTS releases (
      id TEXT PRIMARY KEY, namespace TEXT NOT NULL, name TEXT NOT NULL,
      manifest TEXT NOT NULL, filename TEXT NOT NULL, sha256 TEXT NOT NULL,
      package BLOB NOT NULL, UNIQUE(namespace, name))`);
    this.rows(`CREATE TABLE IF NOT EXISTS publishers (
      namespace TEXT NOT NULL, member TEXT NOT NULL, PRIMARY KEY(namespace, member))`);
    this.rows("CREATE INDEX IF NOT EXISTS publisher_memberships ON publishers(member, namespace)");
    // A token belongs to one upload attempt. Only live rows identify
    // downloadable objects. Keep tombstones until the bucket confirms deletion.
    this.rows(`CREATE TABLE IF NOT EXISTS package_objects (
      token TEXT PRIMARY KEY, actor TEXT NOT NULL, namespace TEXT NOT NULL, name TEXT NOT NULL,
      size INTEGER NOT NULL, phase TEXT NOT NULL, expires INTEGER, metadata TEXT, release_id TEXT)`);
    this.rows("CREATE UNIQUE INDEX IF NOT EXISTS package_release ON package_objects(release_id)");
    this.rows("CREATE TABLE IF NOT EXISTS hidden_releases (id TEXT PRIMARY KEY)");
    this.rows(`CREATE TABLE IF NOT EXISTS package_decisions (
      sha256 TEXT PRIMARY KEY, decision TEXT NOT NULL UNIQUE, suspended INTEGER NOT NULL)`);
    this.rows(`CREATE TABLE IF NOT EXISTS publication_revisions (
      id TEXT PRIMARY KEY, revision INTEGER NOT NULL)`);
    this.rows("CREATE TABLE IF NOT EXISTS aliases (name TEXT PRIMARY KEY, id TEXT NOT NULL)");
    this.rows(`CREATE TABLE IF NOT EXISTS counters (
      id TEXT PRIMARY KEY, featured INTEGER, downloads INTEGER NOT NULL DEFAULT 0,
      peak INTEGER NOT NULL DEFAULT 0, shardPeak INTEGER NOT NULL DEFAULT 0)`);
    // Version pins are private to a publisher. Store no package bytes,
    // player state, room addresses or guest history in a bookmark.
    this.rows(`CREATE TABLE IF NOT EXISTS library (
      actor TEXT NOT NULL, id TEXT NOT NULL, version TEXT NOT NULL,
      digest TEXT, PRIMARY KEY(actor, id))`);
    // Only the viewing account can see its follows. These do not grant
    // publication rights or create public graph edges.
    this.rows(`CREATE TABLE IF NOT EXISTS follows (
      actor TEXT NOT NULL, namespace TEXT NOT NULL, PRIMARY KEY(actor,namespace))`);
    // Keep one record per distinct user and title for lifetime counts.
    // A leave clears only the current lease. Refreshes never append events.
    this.rows(`CREATE TABLE IF NOT EXISTS visits (
      id TEXT NOT NULL, actor TEXT NOT NULL, shard INTEGER NOT NULL, seen INTEGER,
      play_ms INTEGER NOT NULL DEFAULT 0, opens INTEGER NOT NULL DEFAULT 0,
      PRIMARY KEY(id, actor))`);
    this.rows("CREATE INDEX IF NOT EXISTS live ON visits(id, seen, shard)");
    this.rows("CREATE INDEX IF NOT EXISTS visits_actor ON visits(actor)");
    // At most one row per single-shard listing. Keep it in the visits
    // transaction so rollbacks and object restarts preserve the same count.
    this.rows(`CREATE TABLE IF NOT EXISTS single_occupancy (
      id TEXT PRIMARY KEY, n INTEGER NOT NULL, oldest INTEGER NOT NULL, counted INTEGER NOT NULL)`);
    // One ordering record per account and title, never per tab or heartbeat.
    // A leave arriving first must not manufacture a lifetime visitor.
    this.rows(`CREATE TABLE IF NOT EXISTS visit_order (
      id TEXT NOT NULL, actor TEXT NOT NULL, session TEXT NOT NULL,
      started INTEGER NOT NULL, revision INTEGER, PRIMARY KEY(id, actor))`);
    this.rows("CREATE INDEX IF NOT EXISTS closed_visits ON visit_order(started) WHERE revision IS NULL");
    this.#counted = countedTables(this.rows);
    this.#ensureStoreTables();
  }

  #ensureStoreTables() {
    // A reopened SQL handle already has these tables and indexes. Check
    // their presence once instead of attempting eleven individual CREATEs.
    // A fresh or partially migrated catalog still runs every idempotent DDL.
    const existing = this.one(`SELECT count(*) AS n FROM sqlite_master
      WHERE (type = 'table' AND name IN ('release_history', 'publisher_tokens',
        'app_usage', 'replay_counts', 'cabinet_placements', 'cabinet_location_history', 'arcade_layout'))
      OR (type = 'index' AND name IN ('release_history_lookup', 'publisher_tokens_actor',
        'cabinet_placements_station', 'cabinet_history_lookup'))`);
    if (existing?.n === 11) {
      this.#ensureGuestPlayMsColumn();
      return;
    }
    this.rows(`CREATE TABLE IF NOT EXISTS release_history (
      seq INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT NOT NULL, namespace TEXT NOT NULL,
      name TEXT NOT NULL, version TEXT NOT NULL, manifest TEXT NOT NULL,
      filename TEXT NOT NULL, sha256 TEXT NOT NULL, package BLOB NOT NULL,
      r2_token TEXT, size INTEGER NOT NULL, created INTEGER NOT NULL)`);
    this.rows("CREATE INDEX IF NOT EXISTS release_history_lookup ON release_history(id, seq DESC)");
    this.rows(`CREATE TABLE IF NOT EXISTS publisher_tokens (
      token_hash TEXT PRIMARY KEY, actor TEXT NOT NULL, prefix TEXT NOT NULL,
      label TEXT NOT NULL, scopes TEXT NOT NULL, created INTEGER NOT NULL,
      last_used INTEGER, revoked INTEGER)`);
    this.rows("CREATE INDEX IF NOT EXISTS publisher_tokens_actor ON publisher_tokens(actor, created DESC)");
    // Per-app aggregate usage counters (signed-in opens, guest opens, server-timed play_ms, bounded guest_play_ms).
    this.rows(`CREATE TABLE IF NOT EXISTS app_usage (
      id TEXT PRIMARY KEY,
      opens INTEGER NOT NULL DEFAULT 0,
      play_ms INTEGER NOT NULL DEFAULT 0,
      guest_opens INTEGER NOT NULL DEFAULT 0,
      guest_play_ms INTEGER NOT NULL DEFAULT 0)`);
    this.#ensureGuestPlayMsColumn();
    // Cached public replay counts refreshed asynchronously from D1 runs_public.
    this.rows(`CREATE TABLE IF NOT EXISTS replay_counts (
      id TEXT PRIMARY KEY,
      replays INTEGER NOT NULL DEFAULT 0,
      refreshed INTEGER NOT NULL DEFAULT 0)`);
    // Persistent Super Warehouse cabinet placements (first location preserved across updates/hides).
    this.rows(`CREATE TABLE IF NOT EXISTS cabinet_placements (
      id TEXT PRIMARY KEY,
      title TEXT NOT NULL DEFAULT '',
      slot_x INTEGER NOT NULL,
      slot_y INTEGER NOT NULL,
      slot_index INTEGER NOT NULL,
      world_x REAL NOT NULL,
      world_y REAL NOT NULL,
      slot_dx REAL NOT NULL DEFAULT 0,
      slot_dy REAL NOT NULL DEFAULT 0,
      family_accent TEXT NOT NULL,
      kind TEXT NOT NULL,
      vm_family TEXT,
      origin TEXT NOT NULL,
      is_vm_host INTEGER NOT NULL DEFAULT 0,
      placed_at TEXT NOT NULL,
      seed TEXT NOT NULL,
      telemetry TEXT,
      updated_at TEXT NOT NULL,
      UNIQUE(slot_x, slot_y, slot_index))`);
    this.rows("CREATE INDEX IF NOT EXISTS cabinet_placements_station ON cabinet_placements(slot_x, slot_y)");
    // Append-only forever cabinet location history (NEVER DELETE or UPDATE rows).
    this.rows(`CREATE TABLE IF NOT EXISTS cabinet_location_history (
      entry_id INTEGER PRIMARY KEY AUTOINCREMENT,
      id TEXT NOT NULL,
      seq INTEGER NOT NULL,
      timestamp TEXT NOT NULL,
      actor TEXT NOT NULL,
      reason TEXT NOT NULL,
      prev_slot TEXT,
      next_slot TEXT NOT NULL,
      prev_world_pos TEXT,
      next_world_pos TEXT NOT NULL,
      prev_slot_offset TEXT,
      next_slot_offset TEXT NOT NULL,
      telemetry TEXT,
      UNIQUE(id, seq))`);
    this.rows("CREATE INDEX IF NOT EXISTS cabinet_history_lookup ON cabinet_location_history(id, seq DESC)");
    // Custom 24-slot Arcade room cabinet arrangement (slot 0..23).
    this.rows(`CREATE TABLE IF NOT EXISTS arcade_layout (
      slot INTEGER PRIMARY KEY CHECK(slot >= 0 AND slot < 24),
      id TEXT NOT NULL,
      updated_at INTEGER NOT NULL,
      updated_by TEXT NOT NULL)`);
  }

  #account(actor) {
    checkActor(actor);
    const namespaces = actor.guest ? [] : [actor.id, ...this.rows(
      "SELECT namespace FROM publishers WHERE member = ? ORDER BY namespace", actor.id
    ).map(row => row.namespace)];
    const grants = actor.guest || actor.admin !== true ? { groups: [] } :
      this.#allowances ? this.publisherGrants(actor) :
        { groups: groupedGrants(this.rows("SELECT * FROM publishers ORDER BY namespace, member")) };
    return {
      actor: actor.guest ? { id:actor.id, guest:true, admin:false } : { id:actor.id, admin:actor.admin === true },
      namespaces,
      ...grants,
    };
  }

  #ensureGuestPlayMsColumn() {
    const cols = this.rows("PRAGMA table_info(app_usage)");
    if (cols.length > 0 && !cols.some(c => c.name === "guest_play_ms")) {
      this.rows("ALTER TABLE app_usage ADD COLUMN guest_play_ms INTEGER NOT NULL DEFAULT 0");
    }
    const visitCols = this.rows("PRAGMA table_info(visits)");
    if (visitCols.length > 0) {
      if (!visitCols.some(c => c.name === "play_ms")) {
        this.rows("ALTER TABLE visits ADD COLUMN play_ms INTEGER NOT NULL DEFAULT 0");
      }
      if (!visitCols.some(c => c.name === "opens")) {
        this.rows("ALTER TABLE visits ADD COLUMN opens INTEGER NOT NULL DEFAULT 0");
      }
    }
  }

  #projection(admin, now, ids = null) {
    const args = ids ? [JSON.stringify(ids)] : [];
    const subset = ids ? " WHERE id IN (SELECT value FROM json_each(?))" : "";
    const releaseSubset = ids ? " WHERE r.id IN (SELECT value FROM json_each(?))" : "";
    const hidden = new Set();
    const releases = this.rows(`SELECT r.id, r.namespace, r.name, r.manifest, r.filename, r.sha256,
      NOT (${visiblePackage}) AS withheld, coalesce(o.size, length(r.package)) AS size FROM releases r
      LEFT JOIN package_objects o ON o.release_id = r.id${releaseSubset} ORDER BY r.namespace, r.name`, ...args)
      .filter(row => {
        if (row.withheld) hidden.add(row.id);
        return admin || !row.withheld;
      })
      .map(({ manifest, withheld, ...row }) => ({ ...JSON.parse(manifest), ...row, hidden:!!withheld }));
    // Read independent counter sets together within the fixed catalog read budget.
    const counters = new Map(), users = new Map();
    const counts = this.#counted ? `SELECT id, n FROM visit_users${subset}` :
      `SELECT id, count(*) AS n FROM visits${subset} GROUP BY id`;
    for (const row of this.rows(`SELECT id, featured, downloads, peak, shardPeak, NULL AS n FROM counters${subset}
      UNION ALL SELECT id, NULL, NULL, NULL, NULL, n FROM (${counts})`, ...args, ...args)) {
      if (row.n === null) counters.set(row.id, row);
      else users.set(row.id, row.n);
    }
    const usage = new Map();
    const replays = new Map();
    for (const row of this.rows(
      `SELECT id, opens, play_ms, guest_opens, guest_play_ms, NULL AS replays FROM app_usage${subset}
      UNION ALL SELECT id, 0, 0, 0, 0, replays FROM replay_counts${subset}`, ...args, ...args
    )) {
      if (row.replays !== null) replays.set(row.id, row.replays);
      else usage.set(row.id, row);
    }
    const live = new Map();
    let expires = Infinity;
    for (const { id, shard, n, oldest } of this.rows(
      `SELECT id, shard, count(*) AS n, min(seen) AS oldest FROM visits
      ${subset || " WHERE 1"} AND seen > ? GROUP BY id, shard`, ...args, now - TTL
    )) {
      expires = Math.min(expires, oldest + TTL);
      if (!live.has(id)) live.set(id, {});
      live.get(id)[shard] = n;
    }
    const placements = new Map();
    for (const row of this.rows(`SELECT * FROM cabinet_placements${subset}`, ...args)) {
      placements.set(row.id, this.#placementFromRow(row));
    }
    const seeds = ids ? ids.map(id => this.seeds.get(id)).filter(Boolean) : this.seeds.values();
    const listings = [...seeds, ...releases].map(listing => {
      const { id } = listing;
      const stats = counters.get(id);
      const appUsage = usage.get(id);
      const activeByShard = live.get(id) ?? {};
      const rawPlayMs = (appUsage?.play_ms ?? 0) + (appUsage?.guest_play_ms ?? 0);
      const playMinutes = playMinutesFromMs(rawPlayMs);
      const playHours = playHoursFromMs(rawPlayMs);
      return {
        sha256: null, filename: null, ...listing,
        category: typeof listing.category === "string" && listing.category
          ? listing.category
          : (listing.namespace !== "id" ? "community" : "tools"),
        featured: Boolean(stats?.featured ?? (this.seeds.has(id) && listing.featured)),
        downloads: stats?.downloads ?? 0, users: users.get(id) ?? 0,
        opens: (appUsage?.opens ?? 0) + (appUsage?.guest_opens ?? 0),
        playMs: playMinutes * 60_000,
        playMinutes,
        playHours,
        replays: replays.get(id) ?? 0,
        active: Object.values(activeByShard).reduce((sum, n) => sum + n, 0),
        activeByShard, peak: stats?.peak ?? 0, shardPeak: stats?.shardPeak ?? 0,
        cabinetPlacement: placements.get(id) ?? null,
      };
    });
    const available = new Set(listings.map(row => row.id));
    const aliases = ids ? new Map([...this.defaults].filter(([, id]) => available.has(id))) : new Map(this.defaults);
    const publishers = new Set(listings.filter(row=>!row.hidden).map(row=>row.namespace));
    for (const { name, id } of this.rows("SELECT * FROM aliases")) {
      if (available.has(id)) aliases.set(name, id);
      else aliases.delete(name);
    }
    return { aliases:Object.fromEntries(aliases), listings, publishers, available, hidden, expires };
  }

  #preferences(actor, { publishers, available, hidden }, scoped = false) {
    const restrict = field => scoped ? ` AND ${field} IN (SELECT value FROM json_each(?))` : "";
    const args = values => scoped ? [JSON.stringify([...values])] : [];
    return {
      following: actor.guest ? [] : this.rows(
        `SELECT namespace FROM follows WHERE actor=?${restrict("namespace")} ORDER BY namespace`, actor.id, ...args(publishers)
      ).map(row=>row.namespace).filter(ns=>publishers.has(ns)),
      library: actor.guest ? [] : this.rows(
        `SELECT id,version,digest FROM library WHERE actor=?${restrict("id")} ORDER BY id`, actor.id, ...args(available)
      ).filter(row=>available.has(row.id) && !hidden.has(row.id)),
    };
  }

  // Only published rows are discoverable, even for curators. The host
  // wraps this in transactionSync for consistent counts and first-use setup.
  page(actor, query = {}, now = Date.now()) {
    checkActor(actor);
    requireValue(this.#publicPages || !actor.guest, "Sign in to browse the private catalog.", 403);
    const { ids, ...page } = selectPage(this, query, visiblePackage, now);
    const view = this.#projection(false, now, ids);
    const byId = new Map(view.listings.map(row => [row.id, row]));
    return {
      schema: "id.catalog-page/v1", ...page, ...this.#account(actor),
      listings: ids.map(id => byId.get(id)).filter(Boolean), aliases: view.aliases,
      ...this.#preferences(actor, view, true),
    };
  }

  // The landing view keeps the finite, checked-in set (including app links
  // and saved launch targets). Arbitrarily many uploads never enter a GET.
  // Subsequent pages and filtered results each contain at most 40 rows.
  storeWindow(actor, query = {}, now = Date.now()) {
    checkActor(actor);
    requireValue(this.#publicPages || !actor.guest, "Sign in to browse the private catalog.", 403);
    const { q, category, genre, kind, systemId, cursor, mode = "catalog", publisher = "" } = query;
    const filters = { q, category, genre, kind, systemId, cursor, limit: 40 };
    const landing = mode === "catalog" && !q && !category && !genre && !kind && !systemId && !cursor;
    const admin = mode === "moderate";
    requireValue(!admin || (actor.admin === true && !actor.guest && !actor.apiToken), "Administrator required.", 403);
    requireValue(mode !== "saved" || (!actor.guest && !actor.apiToken), "Sign in to view bookmarks.", 403);
    requireValue(!publisher || mode === "publisher", "Invalid catalog view.");
    let page;
    if (mode === "publisher") {
      requireValue(personal(publisher) || GROUP.test(publisher) || publisher === "id", "Invalid publisher.");
      page = selectPage(this, { ...filters, publisher }, visiblePackage, now);
    } else if (mode === "catalog") {
      page = selectPage(this, filters, visiblePackage, now, landing);
      // A link, newly published listing or saved selection may lie outside
      // the first release window. Resolve just that target, through the
      // same visibility filter. Never change the window's continuation.
      if (landing) {
        const { alias, namespace, name } = query;
        let id = query.id;
        if (namespace && name && name.length <= 512 && namespace.length <= 66) {
          id = this.one("SELECT id FROM releases WHERE namespace=? AND name=?",
            namespace, name.normalize("NFC"))?.id;
        } else if (alias && alias.length <= 512) {
          const key = alias.normalize("NFC");
          const row = this.one("SELECT id FROM aliases WHERE name=?", key);
          id = row ? row.id : this.defaults.get(key);
        }
        if (typeof id === "string" && id.length <= 256 && id && !page.ids.includes(id)) page.ids.push(id);
      }
    } else {
      requireValue(!q && !category && !genre && !kind && !systemId, "Invalid catalog view.");
      requireValue(admin || mode === "saved", "Invalid catalog view.");
      const encode = value => btoa(encodeURIComponent(JSON.stringify([mode, publisher, value])));
      let key = "";
      if (cursor) {
        try { key = JSON.parse(decodeURIComponent(atob(cursor)))[2]; }
        catch { requireValue(false, "Invalid continuation."); }
        requireValue(typeof key === "string" && key.length <= 512 && encode(key) === cursor,
          "Invalid continuation.");
      }
      const rows = mode === "saved" ? this.rows(
        "SELECT id, id AS key FROM library WHERE actor=? AND id>? ORDER BY id LIMIT 41", actor.id, key
      ) : this.rows("SELECT id, id AS key FROM releases WHERE id>? ORDER BY id LIMIT 41", key);
      page = { ids: rows.slice(0,40).map(row => row.id), nextCursor: rows.length > 40 ? encode(rows[39].key) : null };
      // Keep a newly hidden item available for restoration. Only this
      // authorized moderation view can include an off-page hidden target.
      if (admin && !cursor && typeof query.id === "string" && query.id.length <= 256 &&
          !page.ids.includes(query.id) && this.one("SELECT 1 FROM releases WHERE id=?", query.id)) {
        page.ids.push(query.id);
      }
    }
    const { ids, ...metadata } = page;
    const view = this.#projection(admin, now, ids);
    const byId = new Map(view.listings.map(row => [row.id, row]));
    return {
      ...this.#account(actor), aliases: view.aliases,
      listings: ids.map(id => byId.get(id)).filter(Boolean),
      ...this.#preferences(actor, view, true),
      window: { mode, publisher, ...metadata },
    };
  }

  // Callers of the object API receive fresh, independently mutable rows.
  read(actor, now = Date.now()) {
    const account = this.#account(actor);
    const view = this.#projection(account.actor.admin, now);
    const arcadeSlots = this.getArcadeLayout().slots;
    return {
      ...account,
      aliases: view.aliases,
      listings: view.listings,
      arcadeSlots,
      arcadeLineup: arcadeSlots,
      ...this.#preferences(actor, view),
    };
  }

  // Only the HTTP read path reuses serialized public fields. Build and consume
  // the snapshot synchronously, outside write transactions. Serialize every
  // component with JSON.stringify so untrusted values never become JSON syntax.
  responseBody(actor, maxPackageBytes, now = Date.now()) {
    if (!this.#publicPages && actor?.admin === true) return JSON.stringify({ ...this.read(actor, now), maxPackageBytes });
    const account = this.#account(actor);
    let view = shared.get(this.#sql);
    if (view?.catalog !== this || now < view.since || now >= view.expires) {
      // Reuse just the public landing window across viewers. A cached
      // floor retains the time of its observation, even on a later hit.
      const { ids, ...page } = this.#publicPages
        ? selectPage(this, { limit: 40 }, visiblePackage, now, true) : {};
      const { aliases, listings, ...index } = this.#projection(false, now, ids);
      const arcadeSlots = this.getArcadeLayout().slots;
      const fields = { aliases, listings, arcadeSlots, arcadeLineup: arcadeSlots };
      if (ids) {
        const byId = new Map(listings.map(row => [row.id, row]));
        fields.listings = ids.map(id => byId.get(id)).filter(Boolean);
        fields.window = { mode: "catalog", publisher: "", ...page };
      }
      view = { ...index, catalog: this, since: now, fields: JSON.stringify(fields).slice(1, -1) };
      shared.set(this.#sql, view);
    }
    const tail = { ...this.#preferences(actor, view, this.#publicPages), maxPackageBytes };
    return JSON.stringify(account).slice(0, -1) + "," + view.fields + "," + JSON.stringify(tail).slice(1);
  }

  lookup(id) {
    return this.#lookup(id, false);
  }

  #lookup(id, management) {
    requireValue(typeof id === "string" && id.length <= 256, "Invalid listing ID.");
    if (this.seeds.has(id)) return this.seeds.get(id);
    const row = this.one(`SELECT r.manifest, (${visiblePackage}) AS visible FROM releases r WHERE r.id = ?`, id);
    requireValue(row, "Unknown listing.", 404);
    requireValue(management || row.visible, "Listing unavailable.", 404);
    return JSON.parse(row.manifest);
  }

  // Private projection of a *recorded*, effective local operator decision.
  // The trusted journal resolves a stable ID inside the same transaction.
  // No catalog command, uploaded manifest, report or annotation can supply it.
  applyPackageDecision(id) {
    const deny = "Package decision unavailable.";
    requireValue(typeof this.#localPackageDecision === "function" && typeof id === "string" &&
      decisionId.test(id), deny, 403);
    const event = this.#localPackageDecision(id);
    requireValue(event?.id === id && event.local === true && event.scope === "object" &&
      personal(event.operator) && rationales.has(event.rationale) &&
      (event.action === "suspend" || event.action === "restore") &&
      typeof event.sha256 === "string" && /^[a-f0-9]{64}$/.test(event.sha256), deny, 403);
    const { sha256, action, previous } = event;
    const suspended = Number(action === "suspend");
    const prior = this.one("SELECT decision, suspended FROM package_decisions WHERE sha256 = ?", sha256);
    if (prior?.decision === id) {
      requireValue(prior.suspended === suspended, deny, 409);
      return false;
    }
    requireValue(previous === (prior?.decision ?? null) && (prior || suspended), deny, 409);
    this.rows(`INSERT INTO package_decisions(sha256,decision,suspended) VALUES(?,?,?)
      ON CONFLICT(sha256) DO UPDATE SET decision=excluded.decision, suspended=excluded.suspended`,
    sha256, id, suspended);
    if (prior?.suspended !== suspended) {
      shared.delete(this.#sql);
      for (const row of this.rows("SELECT id FROM releases WHERE sha256 = ?", sha256))
        this.#visibilityChanged(row.id);
    }
    return true;
  }

  publicationRevision(id) {
    return this.one("SELECT revision FROM publication_revisions WHERE id = ?", id)?.revision ?? 0;
  }

  // Internal distribution check for an exact publisher package. Never trust
  // a public projection, an admin's view, a historical row or a mutable alias.
  // This says nothing about whether the package was admitted for execution.
  published(id, namespace, sha256, revision = null) {
    return !this.seeds.has(id) && !!this.one(`SELECT 1 FROM releases r
      LEFT JOIN publication_revisions v ON v.id = r.id
      WHERE r.id = ? AND r.namespace = ? AND r.sha256 = ? AND ${visiblePackage}
      AND (? IS NULL OR coalesce(v.revision,0) = ?)`, id, namespace, sha256, revision, revision);
  }

  watchPublication(id, refresh) {
    let byId = publicationWatchers.get(this.#sql);
    if (!byId) publicationWatchers.set(this.#sql, byId = new Map());
    let watchers = byId.get(id);
    if (!watchers) byId.set(id, watchers = new Set());
    watchers.add(refresh);
    return () => {
      if (watchers.delete(refresh) && !watchers.size) byId.delete(id);
    };
  }

  #visibilityChanged(id) {
    refreshPageIndex(this, id, visiblePackage);
    this.#publicationChanged(id);
  }

  #publicationChanged(id) {
    // A hide and restore can both commit before a queued watcher executes.
    // Old leases must still expire. A rolled-back change leaves no revision.
    this.rows(`INSERT INTO publication_revisions(id,revision) VALUES(?,1)
      ON CONFLICT(id) DO UPDATE SET revision=revision+1`, id);
    const watchers = publicationWatchers.get(this.#sql)?.get(id);
    // Writes happen inside transactionSync. Inspect only committed state,
    // including when a later statement rolls the transaction back.
    if (watchers) queueMicrotask(() => {
      for (const refresh of watchers) refresh();
    });
  }

  // Configured once by the trusted host, never selected by a request field.
  enablePrivateAllowances() {
    this.enableStorePages(false);
  }

  enableStorePages(publicPages) {
    if (this.#allowances) {
      requireValue(this.#publicPages === publicPages, "Store binding changed.", 403);
      return;
    }
    preparePageIndex(this, visiblePackage);
    this.#allowances = new PublicationAllowances(this, publicPages);
    this.#publicPages = publicPages;
    shared.delete(this.#sql);
  }

  publisherGrants(actor, cursor = "") {
    checkActor(actor);
    requireValue(this.#allowances && actor.admin === true && !actor.guest && !actor.apiToken,
      "Administrator required.", 403);
    let namespace = "", member = "";
    if (cursor !== "") {
      requireValue(typeof cursor === "string" && cursor.length <= 256, "Invalid grants cursor.");
      try { [namespace, member] = JSON.parse(atob(cursor)); }
      catch { requireValue(false, "Invalid grants cursor."); }
      requireValue(typeof namespace === "string" && GROUP.test(namespace) && personal(member) &&
        btoa(JSON.stringify([namespace,member])) === cursor, "Invalid grants cursor.");
    }
    const rows = this.rows(`SELECT namespace,member FROM publishers
      WHERE (namespace,member) > (?,?) ORDER BY namespace,member LIMIT 41`, namespace, member);
    return {
      groups: groupedGrants(rows.slice(0,40)),
      grantCursor: rows.length > 40 ? btoa(JSON.stringify([rows[39].namespace,rows[39].member])) : null,
    };
  }

  // Never count another namespace's releases or manifest bytes. Standalone
  // catalogs without a configured host retain the default per-owner limit.
  #checkManifestBudget(namespace, id, size) {
    const usage = this.one(`SELECT count(*) AS owned, coalesce(sum(length(CAST(manifest AS BLOB))), 0) AS bytes
      FROM releases WHERE namespace = ? AND id != ?`, namespace, id);
    requireValue(this.#allowances || usage.owned < DEFAULT_ALLOWANCE.apps, "Publication count allowance reached.", 409);
    requireValue(usage.bytes + size <= 524288, "Namespace manifest capacity reached.", 409);
  }

  publicationAllowance(actor, command, now = Date.now()) {
    checkActor(actor);
    const { namespace, op, limits } = command;
    requireValue(this.#allowances && !actor.guest && !actor.apiToken, "Publisher membership required.", 403);
    requireValue(typeof namespace === "string" && (personal(namespace) || GROUP.test(namespace)),
      "Choose a personal or group namespace.");
    if (op === "set_allowance") {
      requireValue(actor.admin === true, "Administrator required.", 403);
      this.#allowances.configure(namespace, limits);
    } else {
      requireValue(op === "allowance", "Unknown allowance command.");
      requireValue(actor.admin === true || actor.id === namespace || (GROUP.test(namespace) &&
        this.one("SELECT 1 FROM publishers WHERE namespace=? AND member=?", namespace, actor.id)),
      "Publisher membership required.", 403);
    }
    return this.#allowances.describe(namespace, now);
  }

  reservePublication(namespace, name, size, now) {
    this.#allowances?.admit(namespace, name, size, now, true);
  }

  checkPublisher(actor, listing, token = "") {
    checkActor(actor);
    requireValue(!actor.guest, "Sign in to publish.", 403);
    const namespace = listing?.namespace;
    requireValue(namespace === actor.id || (typeof namespace === "string" && GROUP.test(namespace) &&
      this.one("SELECT 1 FROM publishers WHERE namespace = ? AND member = ?", namespace, actor.id)),
    "You cannot publish in this namespace.", 403);
    const name = checkedName(listing.name);
    requireValue(Number.isSafeInteger(listing.shards) && listing.shards >= 1, "Invalid shard count.");
    const other = this.one(`SELECT 1 FROM package_objects WHERE namespace = ? AND name = ?
      AND phase IN ('ready','writing') AND token != ?`, namespace, name, token);
    requireValue(!other, "Another upload is in progress for this listing.", 409);
    return { name, namespace };
  }

  // Internal only. Give the compiler a stable app ID without inserting a
  // downloadable placeholder, reserving a name or granting publication.
  // A draft is local to this Catalog and cannot be supplied in a command.
  planPublication(actor, listing) {
    const { namespace, name } = this.checkPublisher(actor, listing);
    this.publicationAllowance(actor, { op: "allowance", namespace });
    const metadata = JSON.stringify(listing);
    requireValue(new TextEncoder().encode(metadata).length <= 65536, "Manifest exceeds 64 KiB.", 413);
    const draft = Object.freeze({ id: crypto.randomUUID(), actor: actor.id,
      namespace, name, shards: listing.shards, metadata });
    this.#drafts.add(draft);
    this.checkDraft(actor, draft);
    return draft;
  }

  checkDraft(actor, draft, token) {
    requireValue(this.#drafts.has(draft) && this.#allowances && !actor.apiToken && actor.id === draft.actor,
      "Invalid publication draft.", 403);
    this.checkPublisher(actor, draft, token);
    requireValue(!this.one("SELECT 1 FROM releases WHERE namespace=? AND name=?", draft.namespace, draft.name),
      "Listing already exists.", 409);
  }

  // The optional third argument comes only from the completed R2 transfer,
  // and a draft only from the private host. Neither comes from a command.
  publish(actor, { listing, bytes, sha256, filename }, token, now = Date.now(), draft, beforeCommit) {
    const { name, namespace } = this.checkPublisher(actor, listing, token);
    if (draft !== undefined) {
      this.checkDraft(actor, draft, token);
      requireValue(namespace === draft.namespace && name === draft.name && listing.shards === draft.shards,
        "Publication draft changed.", 409);
    }
    let totalSize = bytes instanceof ArrayBuffer ? bytes.byteLength : 0;
    if (token) {
      const obj = this.one(`SELECT size FROM package_objects WHERE token = ? AND actor = ?
        AND namespace = ? AND name = ? AND phase = 'writing'`, token, actor.id, namespace, name);
      requireValue(obj, "Upload no longer active.", 409);
      totalSize = obj.size;
      // Keep the original non-null BLOB column, preserving older releases in place.
      bytes = new Uint8Array([0]).buffer;
    }
    requireValue(bytes instanceof ArrayBuffer && (bytes.byteLength > 0 || token), "Attach a package.");
    requireValue(bytes.byteLength <= 1024 * 1024, "Package exceeds 1 MiB.", 413);
    requireValue(typeof filename === "string" && filename.length > 0 && filename.length <= 256 &&
      typeof sha256 === "string" && /^[a-f0-9]{64}$/.test(sha256), "Invalid package metadata.");
    this.#checkPackage(sha256);

    // The host provides the validated manifest, filename, digest and bytes.
    // Only bundled apps may reference a same-origin asset.
    const data = { ...listing, name };
    for (const key of ["id", "asset", "featured", "downloads", "users", "opens", "playHours", "replays",
      "active", "activeByShard", "peak", "shardPeak", "sha256", "filename", "bytes", "cabinetPlacement"]) delete data[key];
    const manifest = JSON.stringify(data);
    const size = new TextEncoder().encode(manifest).length;
    requireValue(size <= 65536, "Manifest exceeds 64 KiB.", 413);
    const existing = this.one("SELECT id, sha256 FROM releases WHERE namespace = ? AND name = ?", namespace, name);
    const id = existing?.id ?? draft?.id ?? crypto.randomUUID();
    this.#checkManifestBudget(namespace, id, size);
    this.#allowances?.admit(namespace, name, totalSize, now, !token);
    // Private first releases by groups always need a grant guard. The
    // private review host also guards updates, including identical bytes.
    // No guard or callback comes from the serialized command.
    if (beforeCommit || (draft && namespace !== actor.id))
      requireValue(beforeCommit?.(draft, listing, sha256, token) === true, "Missing group promotion grant.", 403);
    // Invalidate before writing. A rollback costs one cold read, never an
    // uncommitted view. Both inline publication and finalized R2 uploads pass here.
    shared.delete(this.#sql);
    this.rows(`INSERT INTO releases(id, namespace, name, manifest, filename, sha256, package)
      VALUES(?, ?, ?, ?, ?, ?, ?) ON CONFLICT(namespace, name) DO UPDATE SET
      manifest = excluded.manifest, filename = excluded.filename,
      sha256 = excluded.sha256, package = excluded.package`,
    id, namespace, name, manifest, filename, sha256, bytes);
    this.rows("UPDATE package_objects SET phase = 'trash', release_id = NULL WHERE release_id = ?", id);
    if (token) this.rows(`UPDATE package_objects SET phase = 'live', release_id = ?, expires = NULL,
      metadata = NULL WHERE token = ?`, id, token);
    this.#recordHistory({
      id, namespace, name, version: String(data.version || ""),
      manifest, filename, sha256, bytes, r2Token: token || null, size: totalSize, created: now,
    });
    if (existing) {
      this.rows("UPDATE visits SET seen = NULL WHERE id = ? AND shard > ?", id, listing.shards);
      this.rows("DELETE FROM single_occupancy WHERE id = ?", id);
    }
    refreshPageIndex(this, id, visiblePackage);
    if (beforeCommit || existing?.sha256 !== sha256) this.#publicationChanged(id);
    this.#ensureSeedPlacements(now, "system:seed");
    const existingPlacement = this.one("SELECT * FROM cabinet_placements WHERE id = ?", id);
    let placement;
    if (existingPlacement) {
      placement = this.#placementFromRow(existingPlacement);
    } else {
      const state = this.#loadPlacementState();
      const descriptor = this.#cabinetDescriptor({ ...data, id, namespace, name });
      const placed = placeNextCabinet(state, descriptor, {
        reason: "auto",
        actor: actor.id,
        timestamp: new Date(now).toISOString(),
      });
      this.#insertPlacement(placed.placement, placed.placement.placedAt);
      this.#insertHistoryEntry(placed.historyEntry);
      placement = placed.placement;
    }
    return { id, placement };
  }

  #checkPackage(sha256) {
    requireValue(!this.one("SELECT 1 FROM package_decisions WHERE sha256 = ? AND suspended = 1", sha256),
      "Package unavailable.", 403);
  }

  #recordHistory({ id, namespace, name, version, manifest, filename, sha256, bytes, r2Token, size, created }) {
    this.rows(`INSERT INTO release_history(id, namespace, name, version, manifest, filename, sha256, package, r2_token, size, created)
      VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
    id, namespace, name, version, manifest, filename, sha256, bytes, r2Token, size, created);
    const expired = this.rows(`SELECT seq FROM release_history
      WHERE id = ? ORDER BY seq DESC LIMIT -1 OFFSET 10`, id);
    for (const old of expired) {
      this.rows("DELETE FROM release_history WHERE seq = ?", old.seq);
    }
  }

  releases(actor, id) {
    checkActor(actor);
    requireValue(!actor.guest, "Sign in to view release history.", 403);
    const listing = this.#lookup(id, true);
    if (actor.admin !== true) {
      this.checkPublisher(actor, { namespace: listing.namespace, name: listing.name, shards: listing.shards || 1 });
    }
    const current = this.one("SELECT sha256 FROM releases WHERE id = ?", id);
    const versions = this.rows(`SELECT seq, version, filename, sha256, size, created
      FROM release_history WHERE id = ? ORDER BY seq DESC LIMIT 10`, id).map((row) => ({
      seq: row.seq,
      version: row.version,
      filename: row.filename,
      sha256: row.sha256,
      size: row.size,
      created: row.created,
      current: current?.sha256 === row.sha256,
    }));
    return { id, versions };
  }

  rollback(actor, { id, seq }, now = Date.now()) {
    checkActor(actor);
    requireValue(!actor.guest, "Sign in to rollback a release.", 403);
    requireValue(typeof id === "string" && id.length >= 1 && id.length <= 256, "Choose a valid release ID.");
    requireValue(Number.isSafeInteger(seq) && seq > 0, "Choose a valid release version.");
    const current = this.one("SELECT id, namespace, name, sha256 FROM releases WHERE id = ?", id);
    requireValue(current, "Unknown publisher release.", 404);
    // Verify namespace authority before querying release_history to prevent seq probing.
    this.checkPublisher(actor, { namespace: current.namespace, name: current.name, shards: 1 });
    const target = this.one("SELECT * FROM release_history WHERE id = ? AND seq = ?", id, seq);
    requireValue(target, "Release version not found.", 404);
    this.#checkPackage(target.sha256);
    const targetManifest = JSON.parse(target.manifest);
    if (this.#allowances) {
      this.#checkManifestBudget(current.namespace, id, new TextEncoder().encode(target.manifest).length);
      this.#allowances.admit(current.namespace, current.name, target.size, now, false);
    }
    this.checkPublisher(actor, {
      namespace: current.namespace,
      name: current.name,
      shards: targetManifest.shards || 1,
    });
    if (target.r2_token) {
      const obj = this.one("SELECT phase FROM package_objects WHERE token = ? AND phase = 'live'",
        target.r2_token);
      requireValue(obj, "Historical large package bytes are no longer retained.", 409);
    }
    shared.delete(this.#sql);
    this.rows(`UPDATE releases SET manifest = ?, filename = ?, sha256 = ?, package = ? WHERE id = ?`,
      target.manifest, target.filename, target.sha256, target.package, id);
    if (!target.r2_token) {
      this.rows("UPDATE package_objects SET phase = 'trash', release_id = NULL WHERE release_id = ?", id);
    } else {
      this.rows("UPDATE package_objects SET phase = 'trash', release_id = NULL WHERE release_id = ? AND token != ?",
        id, target.r2_token);
      this.rows("UPDATE package_objects SET phase = 'live', release_id = ? WHERE token = ?", id, target.r2_token);
    }
    this.rows("UPDATE visits SET seen = NULL WHERE id = ? AND shard > ?", id, targetManifest.shards || 1);
    this.rows("DELETE FROM single_occupancy WHERE id = ?", id);
    this.#recordHistory({
      id, namespace: current.namespace, name: current.name, version: target.version,
      manifest: target.manifest, filename: target.filename, sha256: target.sha256,
      bytes: target.package, r2Token: target.r2_token, size: target.size, created: now,
    });
    refreshPageIndex(this, id, visiblePackage);
    if (current.sha256 !== target.sha256) this.#publicationChanged(id);
    return { id, rolledBackTo: seq, version: target.version, sha256: target.sha256 };
  }

  createToken(actor, { tokenHash, prefix, label, scopes }, now = Date.now()) {
    checkActor(actor);
    requireValue(!actor.guest && !actor.apiToken && !actor.switched,
      "Sign in directly with your original ID to manage tokens.", 403);
    requireValue(typeof tokenHash === "string" && /^[a-f0-9]{64}$/.test(tokenHash), "Invalid token digest.");
    requireValue(typeof prefix === "string" && /^idp_[a-f0-9]{8}$/.test(prefix), "Invalid token prefix.");
    const cleanLabel = typeof label === "string" ? label.trim().normalize("NFC") : "";
    requireValue(cleanLabel.length >= 1 && cleanLabel.length <= 64 && !/[\0-\x1f\x7f]/.test(cleanLabel),
      "Enter a token label up to 64 characters.");
    const validScopes = ["read", "publish", "rollback"];
    requireValue(Array.isArray(scopes) && scopes.length >= 1 && scopes.length <= 3 &&
      scopes.every((s) => validScopes.includes(s)), "Choose token scopes from read, publish, rollback.");
    const uniqueScopes = [...new Set(scopes)];
    this.rows(`DELETE FROM publisher_tokens WHERE actor = ? AND revoked IS NOT NULL AND token_hash NOT IN (
      SELECT token_hash FROM publisher_tokens WHERE actor = ? AND revoked IS NOT NULL ORDER BY revoked DESC LIMIT 16)`,
    actor.id, actor.id);
    const activeCount = this.one("SELECT count(*) AS n FROM publisher_tokens WHERE actor = ? AND revoked IS NULL",
      actor.id).n;
    requireValue(activeCount < 16, "Revoke an existing token before creating another (max 16).", 409);
    this.rows(`INSERT INTO publisher_tokens(token_hash, actor, prefix, label, scopes, created, last_used, revoked)
      VALUES(?, ?, ?, ?, ?, ?, NULL, NULL)`,
    tokenHash, actor.id, prefix, cleanLabel, JSON.stringify(uniqueScopes), now);
    return { prefix, label: cleanLabel, scopes: uniqueScopes, created: now };
  }

  listTokens(actor) {
    checkActor(actor);
    requireValue(!actor.guest && !actor.apiToken && !actor.switched,
      "Sign in directly with your original ID to view tokens.", 403);
    const rows = this.rows(`SELECT prefix, label, scopes, created, last_used, revoked
      FROM publisher_tokens WHERE actor = ? ORDER BY created DESC LIMIT 32`, actor.id);
    return {
      tokens: rows.map((r) => ({
        prefix: r.prefix,
        label: r.label,
        scopes: JSON.parse(r.scopes),
        created: r.created,
        lastUsed: r.last_used,
        revoked: r.revoked,
      })),
    };
  }

  revokeToken(actor, prefix, now = Date.now()) {
    checkActor(actor);
    requireValue(!actor.guest && !actor.apiToken && !actor.switched,
      "Sign in directly with your original ID to revoke tokens.", 403);
    requireValue(typeof prefix === "string" && /^idp_[a-f0-9]{8}$/.test(prefix), "Invalid token prefix.");
    const updated = this.rows(`UPDATE publisher_tokens SET revoked = ?
      WHERE actor = ? AND prefix = ? AND revoked IS NULL RETURNING prefix`, now, actor.id, prefix);
    requireValue(updated.length === 1, "Active token not found.", 404);
    this.rows(`DELETE FROM publisher_tokens WHERE actor = ? AND revoked IS NOT NULL AND token_hash NOT IN (
      SELECT token_hash FROM publisher_tokens WHERE actor = ? AND revoked IS NOT NULL ORDER BY revoked DESC LIMIT 16)`,
    actor.id, actor.id);
    return { revoked: true, prefix };
  }

  verifyToken(tokenHash, now = Date.now()) {
    if (typeof tokenHash !== "string" || !/^[a-f0-9]{64}$/.test(tokenHash)) return null;
    const row = this.one(`SELECT actor, scopes, created FROM publisher_tokens
      WHERE token_hash = ? AND revoked IS NULL`, tokenHash);
    if (!row) return null;
    if (row.created + 90 * 86400_000 <= now) return null;
    this.rows("UPDATE publisher_tokens SET last_used = ? WHERE token_hash = ?", now, tokenHash);
    return { id: row.actor, admin: false, guest: false, apiToken: true, scopes: JSON.parse(row.scopes) };
  }

  // Older clients omit lease. A v2 launch supplies a fresh random session,
  // a strictly increasing start time (epoch ms), and revisions starting at 1.
  // Independent devices may have skewed clocks. Bound the ordering window on
  // admission, use session as a deterministic tie-break, and always measure
  // presence and expiry on the server. Long sessions can renew past the window.
  #advance(actor, { id, op, shard, lease }, current, now) {
    const { session, started, revision } = lease ?? {};
    requireValue(typeof session === "string" && /^[A-Za-z0-9_-]{8,64}$/.test(session) &&
      Number.isSafeInteger(started) && started >= 0 &&
      Number.isSafeInteger(revision) && revision >= (op === "leave" ? 2 : 1), "Invalid session lease.");

    // NULL revision is terminal, even for an out-of-order higher revision.
    const next = op === "leave" ? null : revision;
    if (session === current.session) {
      if (started !== current.started || shard !== current.shard || current.seen === null ||
          current.revision === null || revision <= current.revision) return false;
      this.rows("UPDATE visit_order SET revision = ? WHERE id = ? AND actor = ?", next, id, actor.id);
      return true;
    }
    // Only the opening ping can replace a session. An early leave records
    // the tombstone even if its opening ping has yet to reach this object.
    if ((op === "ping" && revision !== 1) || Math.abs(now - started) > START_WINDOW) return false;
    if (current.session !== null && (started < current.started ||
        (started === current.started && session <= current.session))) return false;
    if (current.session === null && this.#visitOrderSize() >= MAX_VISITS) {
      // At capacity, recycle closed rows that can no longer admit a replay.
      let evicted = this.rows(`DELETE FROM visit_order WHERE rowid IN (
        SELECT rowid FROM visit_order WHERE revision IS NULL AND started < ? LIMIT 32
      ) RETURNING id`, now - START_WINDOW);
      // A tab that closes without its leave keeps an open row. Once its lease
      // has expired and its start is past the admission window, no ping or
      // leave from that session can apply again, so recycle it too (#29589).
      if (!evicted.length) evicted = this.rows(`DELETE FROM visit_order WHERE rowid IN (
        SELECT o.rowid FROM visit_order o WHERE o.started < ? AND NOT EXISTS (
          SELECT 1 FROM visits v WHERE v.id = o.id AND v.actor = o.actor AND v.seen > ?) LIMIT 32
      ) RETURNING id`, now - START_WINDOW, now - TTL);
      requireValue(evicted.length, "Visitor capacity reached.", 409);
    }
    this.rows(`INSERT INTO visit_order(id, actor, session, started, revision) VALUES (?, ?, ?, ?, ?)
      ON CONFLICT(id, actor) DO UPDATE SET session = excluded.session,
        started = excluded.started, revision = excluded.revision`, id, actor.id, session, started, next);
    return true;
  }

  #visitsSize() {
    return this.#counted ? this.one("SELECT coalesce(sum(n), 0) AS n FROM table_counts WHERE name = 'visits'").n
      : this.one("SELECT count(*) AS n FROM visits").n;
  }

  // At capacity, recycle the oldest visit records with no live lease so a
  // new account is still recorded (#29589). Their lifetime users stay
  // counted, and their keys move to visit_retired so a returning account is
  // not counted twice. Only a directory full of live leases refuses a new visitor.
  #admitVisitor(now) {
    if (this.#visitsSize() < MAX_VISITS) return;
    const recycled = this.#counted ? this.rows(`DELETE FROM visits WHERE rowid IN (
      SELECT rowid FROM visits WHERE seen IS NULL OR seen <= ? LIMIT 32
    ) RETURNING id`, now - TTL) : [];
    requireValue(recycled.length, "Visitor capacity reached.", 409);
    // Keys only ever get higher sequence numbers, so this keeps at most the
    // newest retiredKeys keys with one indexed delete.
    this.rows(`DELETE FROM visit_retired WHERE seq <= (SELECT max(seq) FROM visit_retired) - ?`, this.#retiredKeys);
  }

  #visitOrderSize() {
    return this.#counted ? this.one("SELECT coalesce(sum(n), 0) AS n FROM table_counts WHERE name = 'visit_order'").n
      : this.one("SELECT count(*) AS n FROM visit_order").n;
  }

  write(actor, command, now = Date.now()) {
    checkActor(actor);
    requireValue(!actor.guest, "Sign in to change the catalog.", 403);
    const { op, id, namespace, member, featured, shard } = command ?? {};
    if (op === "follow") {
      requireValue(command.owner === actor.id, "Your account changed. Reload the store.", 409);
      requireValue(typeof command.following === "boolean", "Choose whether to follow this publisher.");
      // Bind to the visible listing so an alias change cannot redirect a follow.
      requireValue(this.lookup(id).namespace === namespace, "Publisher unavailable.", 404);
      this.rows(command.following
        ? "INSERT OR IGNORE INTO follows(actor,namespace) VALUES(?,?)"
        : "DELETE FROM follows WHERE actor=? AND namespace=?", actor.id, namespace);
      return {namespace, following:command.following};
    }
    if (op === "bookmark") {
      requireValue(typeof command.saved === "boolean", "Choose whether to save this release.");
      requireValue(command.owner === actor.id, "Your account changed. Reload the store.", 409);
      const listing = this.lookup(id);
      if (!command.saved) {
        this.rows("DELETE FROM library WHERE actor=? AND id=?", actor.id, id);
        return {id, saved:false};
      }
      const version = listing.version ?? "";
      const digest = this.seeds.has(id) ? null : this.one("SELECT sha256 FROM releases WHERE id=?",id).sha256;
      requireValue(version === command.version && digest === command.digest,
        "The release changed. Refresh to review the current version.", 409);
      this.rows(`INSERT INTO library(actor,id,version,digest) VALUES (?,?,?,?)
        ON CONFLICT(actor,id) DO UPDATE SET version=excluded.version,digest=excluded.digest`,
        actor.id, id, version, digest);
      return {id, saved:true, version, digest};
    }
    if (op === "publish") return this.publish(actor, command, undefined, now);
    if ([
      "grant", "revoke", "feature", "alias", "hide",
      "cabinet_move", "cabinet_sync", "cabinet_shuffle", "warehouse_shuffle", "cabinet_reroll", "arcade_layout",
    ].includes(op)) {
      requireValue(actor.admin === true, "Administrator required.", 403);
    }
    if (op === "cabinet_move") return this.moveCabinet(actor, command, now);
    if (op === "cabinet_sync") return this.syncCabinet(actor, command, now);
    if (op === "cabinet_shuffle" || op === "warehouse_shuffle") return this.shuffleCabinets(actor, command, now);
    if (op === "cabinet_reroll") return this.rerollCabinets(actor, command, now);
    if (op === "arcade_layout") return this.setArcadeLayout(actor, command, now);
    if (op === "grant" || op === "revoke") {
      requireValue(typeof namespace === "string" && GROUP.test(namespace) && personal(member),
        "Use a g- group name and a valid personal ID.");
      if (op === "grant") {
        this.rows("INSERT OR IGNORE INTO publishers(namespace, member) VALUES (?, ?)", namespace, member);
        // Each member's namespace list has its own budget.
        const grants = this.one("SELECT count(*) AS n FROM publishers WHERE member = ?", member);
        requireValue(grants.n <= 4096, "Grant capacity reached.", 409);
      } else {
        this.rows("DELETE FROM publishers WHERE namespace = ? AND member = ?", namespace, member);
      }
      return { namespace };
    }
    if (op === "hide" || op === "alias" || op === "feature") shared.delete(this.#sql);
    if (op === "hide") {
      this.#lookup(id, true);
      requireValue(typeof command.hidden === "boolean" && !this.seeds.has(id), "Choose a publisher release.");
      const changed = this.one(command.hidden ?
        "INSERT OR IGNORE INTO hidden_releases(id) VALUES(?) RETURNING id" :
        "DELETE FROM hidden_releases WHERE id=? RETURNING id", id);
      if (changed) this.#visibilityChanged(id);
      return {id};
    }
    if (op === "alias") {
      const alias = checkedName(command.alias);
      if (id !== "") this.#lookup(id, true);
      // Persist an explicit removal only when hiding a bundled default.
      if ((!id && !this.defaults.has(alias)) || id === this.defaults.get(alias)) {
        this.rows("DELETE FROM aliases WHERE name = ?", alias);
      } else {
        this.rows("INSERT OR REPLACE INTO aliases(name, id) VALUES (?, ?)", alias, id);
        requireValue(this.one("SELECT count(*) AS n FROM aliases").n <= 1024, "Alias capacity reached.", 409);
      }
      return { id };
    }
    if (op === "feature") {
      this.#lookup(id, true);
      requireValue(typeof featured === "boolean", "Invalid featured flag.");
      this.rows(`INSERT INTO counters(id, featured) VALUES (?, ?)
        ON CONFLICT(id) DO UPDATE SET featured = excluded.featured`, id, Number(featured));
      return { id };
    }
    requireValue(op === "ping" || op === "leave", "Unknown catalog command.");
    if (command.owner !== undefined || command.lease !== undefined)
      requireValue(command.owner === actor.id, "Your account changed. End this session to refresh.", 409);
    const listing = this.lookup(id);
    // One indexed lookup covering visit lease, ordering and occupancy.
    const current = this.one(`SELECT v.shard, v.seen, o.session, o.started, o.revision, s.counted, s.oldest
      FROM (SELECT ? AS id, ? AS actor) AS k
      LEFT JOIN visits v USING(id, actor) LEFT JOIN visit_order o USING(id, actor)
      LEFT JOIN single_occupancy s ON s.id = k.id`, id, actor.id);
    requireValue(Number.isSafeInteger(shard) && shard >= 1 && shard <= listing.shards, "Invalid shard.");
    const ordered = command.lease !== undefined;
    if (ordered) {
      if (!this.#advance(actor, command, current, now)) return { id, applied:false };
    } else if (current.revision !== null) {
      // A legacy tab cannot close or move a live ordered session. Once it
      // expires, fence old renewals before accepting a legacy replacement.
      if (current.seen !== null && current.seen > now - TTL) return { id };
      this.rows("UPDATE visit_order SET revision = NULL WHERE id = ? AND actor = ?", id, actor.id);
    }
    const result = ordered ? { id, applied:true } : { id };
    const live = current.seen !== null && current.seen > now - TTL;
    const allowGrace = command.throttled === true && (ordered ? current.session === command.lease.session : current.shard === shard);
    const delta = (live || allowGrace) ? computePlayDelta(current.seen, now, { ttl: TTL, graceTtl: THROTTLE_GRACE_TTL, allowGrace }) : 0;
    const single = listing.shards === 1;
    const forward = current.counted !== null && current.counted <= now;
    const fresh = forward && current.oldest > now - TTL;
    if (op === "leave") {
      if (current.seen !== null && (ordered || current.shard === shard)) {
        shared.delete(this.#sql);
        this.rows("UPDATE visits SET seen = NULL, play_ms = play_ms + ? WHERE id = ? AND actor = ?", delta, id, actor.id);
        if (delta > 0) this.#recordUsage(id, 0, delta, false);
        if (fresh && live) {
          this.rows("UPDATE single_occupancy SET n = n - 1, counted = ? WHERE id = ?", now, id);
        } else if (!fresh && current.counted !== null) {
          this.rows("DELETE FROM single_occupancy WHERE id = ?", id);
        }
      }
      return result;
    }
    const isOpen = ordered ? command.lease.revision === 1 : !live;
    // A renewal cannot create a new occupancy peak. Use the primary key
    // rather than aggregating every active visitor on each heartbeat.
    // A reversal past the last count can revive other expired leases.
    if (current.shard === shard && live && current.seen <= now && (!single || forward)) {
      // The shard and lifetime count stay the same. A renewal only moves
      // expiry later, so the old deadline is conservative. Invalidate on
      // opening launches, clock reversals, or when playMinutes / playHours changes.
      if (isOpen || now < shared.get(this.#sql)?.since) shared.delete(this.#sql);
      this.rows("UPDATE visits SET seen = ?, play_ms = play_ms + ?, opens = opens + ? WHERE id = ? AND actor = ?",
        now, delta, isOpen ? 1 : 0, id, actor.id);
      this.#recordUsage(id, isOpen ? 1 : 0, delta, !isOpen);
      return result;
    }
    if (current.shard === null) this.#admitVisitor(now);
    shared.delete(this.#sql);
    this.rows(`INSERT INTO visits(id, actor, shard, seen, play_ms, opens) VALUES (?, ?, ?, ?, ?, ?)
      ON CONFLICT(id, actor) DO UPDATE SET shard = excluded.shard, seen = excluded.seen,
        play_ms = visits.play_ms + excluded.play_ms, opens = visits.opens + excluded.opens`,
      id, actor.id, shard, now, delta, isOpen ? 1 : 0);
    this.#recordUsage(id, isOpen ? 1 : 0, delta, false);
    if (single) {
      // A conservative oldest timestamp can re-count early after a renewal
      // or leave. It never skips an expiry. A future seen timestamp is still
      // live under the read predicate, so don't count that account twice.
      if (fresh && !live) {
        this.rows("UPDATE single_occupancy SET n = n + 1, counted = ? WHERE id = ?", now, id);
      } else {
        this.rows(`INSERT OR REPLACE INTO single_occupancy(id, n, oldest, counted)
          SELECT ?, count(*), min(seen), ? FROM visits WHERE id = ? AND seen > ?`, id, now, id, now - TTL);
      }
      this.rows(`INSERT INTO counters(id, peak, shardPeak)
        SELECT id, n, n FROM single_occupancy WHERE id = ?
        ON CONFLICT(id) DO UPDATE SET peak = max(peak, excluded.peak),
        shardPeak = max(shardPeak, excluded.shardPeak)`, id);
      return result;
    }
    this.rows(`INSERT INTO counters(id, peak, shardPeak)
      SELECT ?, count(*), count(*) FILTER(WHERE shard = ?) FROM visits WHERE id = ? AND seen > ?
      ON CONFLICT(id) DO UPDATE SET peak = max(peak, excluded.peak),
      shardPeak = max(shardPeak, excluded.shardPeak)`, id, shard, id, now - TTL);
    return result;
  }

  #recordUsage(id, openDelta, playDelta, checkCache) {
    if (!openDelta && !playDelta) return;
    const row = this.one(`INSERT INTO app_usage(id, opens, play_ms) VALUES (?, ?, ?)
      ON CONFLICT(id) DO UPDATE SET opens = opens + excluded.opens,
        play_ms = play_ms + excluded.play_ms
      RETURNING play_ms, guest_play_ms`, id, openDelta, playDelta);
    const total = (row.play_ms ?? 0) + (row.guest_play_ms ?? 0);
    const prev = total - playDelta;
    if (openDelta || (checkCache && (
      playMinutesFromMs(total) !== playMinutesFromMs(prev) ||
      playHoursFromMs(total) !== playHoursFromMs(prev)
    ))) {
      shared.delete(this.#sql);
    }
  }

  getUserUsage(actorId) {
    return readUserUsage(this.#sql, actorId);
  }

  recordGuestPlay(id, guestPlayMs) {
    this.lookup(id);
    const raw = Number(guestPlayMs);
    const clamped = Number.isFinite(raw) && raw > 0 ? Math.min(Math.floor(raw), TTL) : 0;
    if (!clamped) return { id, guestPlayMs: 0 };
    const row = this.one(`INSERT INTO app_usage(id, guest_play_ms) VALUES (?, ?)
      ON CONFLICT(id) DO UPDATE SET guest_play_ms = guest_play_ms + excluded.guest_play_ms
      RETURNING play_ms, guest_play_ms`, id, clamped);
    const total = (row.play_ms ?? 0) + (row.guest_play_ms ?? 0);
    const prev = total - clamped;
    if (playMinutesFromMs(total) !== playMinutesFromMs(prev) ||
        playHoursFromMs(total) !== playHoursFromMs(prev)) {
      shared.delete(this.#sql);
    }
    return { id, guestPlayMs: clamped };
  }

  open(id, options = undefined) {
    this.lookup(id);
    shared.delete(this.#sql);
    const raw = options?.guestPlayMs ?? options?.guest_play_ms;
    const clamped = Number.isFinite(Number(raw)) && Number(raw) > 0 ? Math.min(Math.floor(Number(raw)), TTL) : 0;
    if (clamped > 0) {
      this.rows(`INSERT INTO app_usage(id, guest_opens, guest_play_ms) VALUES (?, 1, ?)
        ON CONFLICT(id) DO UPDATE SET guest_opens = guest_opens + 1,
          guest_play_ms = guest_play_ms + excluded.guest_play_ms`, id, clamped);
      return { id, opened: true, guestPlayMs: clamped };
    }
    this.rows(`INSERT INTO app_usage(id, guest_opens) VALUES (?, 1)
      ON CONFLICT(id) DO UPDATE SET guest_opens = guest_opens + 1`, id);
    return { id, opened: true };
  }

  replayCountsStale(now = Date.now(), ttlMs = REPLAY_COUNTS_TTL) {
    if (this.#replaysRefreshed === null) {
      this.#replaysRefreshed = this.one("SELECT max(refreshed) AS t FROM replay_counts")?.t ?? 0;
    }
    return !this.#replaysRefreshed || now - this.#replaysRefreshed >= ttlMs;
  }

  setReplayCounts(counts, now = Date.now()) {
    const entries = counts instanceof Map ? counts.entries()
      : Array.isArray(counts) ? counts
      : Object.entries(counts ?? {});
    const next = new Map();
    for (const [id, raw] of entries) {
      const n = Number(raw);
      if (typeof id === "string" && id.length > 0 && id.length <= 256 && Number.isSafeInteger(n) && n > 0) {
        next.set(id, n);
      }
    }
    const existing = new Map(this.rows("SELECT id, replays FROM replay_counts").map(row => [row.id, row.replays]));
    let changed = false;
    for (const id of existing.keys()) {
      if (!next.has(id)) {
        this.rows("DELETE FROM replay_counts WHERE id = ?", id);
        changed = true;
      }
    }
    for (const [id, replays] of next) {
      if (existing.get(id) !== replays) changed = true;
      this.rows(`INSERT INTO replay_counts(id, replays, refreshed) VALUES (?, ?, ?)
        ON CONFLICT(id) DO UPDATE SET replays = excluded.replays, refreshed = excluded.refreshed`,
      id, replays, now);
    }
    this.#replaysRefreshed = now;
    if (changed) shared.delete(this.#sql);
    return { changed, count: next.size, refreshed: now };
  }

  remote(id) {
    requireValue(typeof id === "string" && id.length <= 256, "Invalid listing ID.");
    requireValue(!this.one(`SELECT 1 FROM releases r WHERE r.id=? AND NOT (${visiblePackage})`, id),
      "Listing unavailable.",404);
    return this.one(`SELECT o.token, o.size, r.sha256, coalesce(v.revision,0) AS revision FROM package_objects o
      JOIN releases r ON r.id = o.release_id LEFT JOIN publication_revisions v ON v.id=r.id
      WHERE o.release_id = ? AND o.phase = 'live'`, id);
  }

  download(id, expectedToken, expectedRevision) {
    requireValue(typeof id === "string" && id.length <= 256, "Invalid listing ID.");
    const current = this.remote(id);
    requireValue(current?.token === expectedToken && current?.revision === expectedRevision,
      "Release changed. Please refresh.", 409);
    const seed = this.seeds.get(id);
    const file = seed ? { asset: seed.asset, filename: seed.filename } :
      this.one("SELECT package AS bytes, filename FROM releases WHERE id = ?", id);
    requireValue(file?.asset || file?.bytes, "No download for this listing.", 404);
    shared.delete(this.#sql);
    this.rows(`INSERT INTO counters(id, downloads) VALUES (?, 1)
      ON CONFLICT(id) DO UPDATE SET downloads = downloads + 1`, id);
    return file;
  }

  #placementFromRow(row) {
    if (!row) return null;
    return {
      id: row.id,
      title: row.title,
      slot: { x: row.slot_x, y: row.slot_y, slotIndex: row.slot_index },
      worldPos: { x: row.world_x, y: row.world_y },
      slotOffset: { dx: row.slot_dx, dy: row.slot_dy },
      familyAccent: row.family_accent,
      kind: row.kind,
      vmFamily: row.vm_family ?? null,
      origin: row.origin,
      isVmHost: Boolean(row.is_vm_host),
      placedAt: row.placed_at,
      seed: row.seed,
      telemetry: row.telemetry ? JSON.parse(row.telemetry) : null,
    };
  }

  #historyFromRow(row) {
    return {
      id: row.id,
      seq: row.seq,
      timestamp: row.timestamp,
      actor: row.actor,
      reason: row.reason,
      prevSlot: row.prev_slot ? JSON.parse(row.prev_slot) : null,
      nextSlot: JSON.parse(row.next_slot),
      prevWorldPos: row.prev_world_pos ? JSON.parse(row.prev_world_pos) : null,
      nextWorldPos: JSON.parse(row.next_world_pos),
      prevSlotOffset: row.prev_slot_offset ? JSON.parse(row.prev_slot_offset) : null,
      nextSlotOffset: JSON.parse(row.next_slot_offset),
      telemetry: row.telemetry ? JSON.parse(row.telemetry) : null,
    };
  }

  #insertPlacement(p, updatedAt = p.placedAt) {
    this.rows(
      `INSERT INTO cabinet_placements(
        id, title, slot_x, slot_y, slot_index, world_x, world_y, slot_dx, slot_dy,
        family_accent, kind, vm_family, origin, is_vm_host, placed_at, seed, telemetry, updated_at
      ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
      p.id,
      p.title ?? "",
      p.slot.x,
      p.slot.y,
      p.slot.slotIndex,
      p.worldPos.x,
      p.worldPos.y,
      p.slotOffset?.dx ?? 0,
      p.slotOffset?.dy ?? 0,
      p.familyAccent,
      p.kind,
      p.vmFamily ?? null,
      p.origin,
      p.isVmHost ? 1 : 0,
      p.placedAt,
      p.seed,
      p.telemetry ? JSON.stringify(p.telemetry) : null,
      updatedAt,
    );
  }

  #insertHistoryEntry(e) {
    this.rows(
      `INSERT INTO cabinet_location_history(
        id, seq, timestamp, actor, reason,
        prev_slot, next_slot, prev_world_pos, next_world_pos,
        prev_slot_offset, next_slot_offset, telemetry
      ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
      e.id,
      e.seq,
      e.timestamp,
      e.actor,
      e.reason,
      e.prevSlot ? JSON.stringify(e.prevSlot) : null,
      JSON.stringify(e.nextSlot),
      e.prevWorldPos ? JSON.stringify(e.prevWorldPos) : null,
      JSON.stringify(e.nextWorldPos),
      e.prevSlotOffset ? JSON.stringify(e.prevSlotOffset) : null,
      JSON.stringify(e.nextSlotOffset),
      e.telemetry ? JSON.stringify(e.telemetry) : null,
    );
  }

  #cabinetDescriptor(listing) {
    const origin = listing.namespace === "id" ? "repo" : "web";
    const isVmHost = listing.kind === "cartridge-machine";
    let kind;
    if (isVmHost) {
      kind = typeof listing.programKind === "string" && listing.programKind.startsWith("roc")
        ? "roc"
        : "custom-wasm";
    } else if (listing.kind === "cartridge") {
      kind = "cartridge";
    } else if (
      listing.programKind === "roc-world" ||
      listing.programKind === "roc-web-wasm" ||
      listing.programKind === "roc-stdio" ||
      (!listing.programKind && origin === "web")
    ) {
      kind = "roc";
    } else {
      kind = "custom-wasm";
    }
    const vmFamily = kind === "cartridge" ? (listing.systemId || null) : null;
    return {
      id: listing.id,
      kind,
      vmFamily,
      origin,
      isVmHost,
      title: listing.title || listing.name || listing.id,
    };
  }

  #upsertPlacement(p, updatedAt = p.placedAt) {
    this.rows(
      `INSERT INTO cabinet_placements(
        id, title, slot_x, slot_y, slot_index, world_x, world_y, slot_dx, slot_dy,
        family_accent, kind, vm_family, origin, is_vm_host, placed_at, seed, telemetry, updated_at
      ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
      ON CONFLICT(id) DO UPDATE SET
        title = excluded.title,
        slot_x = excluded.slot_x,
        slot_y = excluded.slot_y,
        slot_index = excluded.slot_index,
        world_x = excluded.world_x,
        world_y = excluded.world_y,
        slot_dx = excluded.slot_dx,
        slot_dy = excluded.slot_dy,
        family_accent = excluded.family_accent,
        kind = excluded.kind,
        vm_family = excluded.vm_family,
        origin = excluded.origin,
        is_vm_host = excluded.is_vm_host,
        placed_at = excluded.placed_at,
        seed = excluded.seed,
        telemetry = excluded.telemetry,
        updated_at = excluded.updated_at`,
      p.id,
      p.title ?? "",
      p.slot.x,
      p.slot.y,
      p.slot.slotIndex,
      p.worldPos.x,
      p.worldPos.y,
      p.slotOffset?.dx ?? 0,
      p.slotOffset?.dy ?? 0,
      p.familyAccent,
      p.kind,
      p.vmFamily ?? null,
      p.origin,
      p.isVmHost ? 1 : 0,
      p.placedAt,
      p.seed,
      p.telemetry ? JSON.stringify(p.telemetry) : null,
      updatedAt,
    );
  }

  #ensureSeedPlacements(now = Date.now(), actorId = "system:seed") {
    if (this.seeds.size === 0) return;
    const existingRows = this.rows("SELECT id FROM cabinet_placements");
    const existingIds = new Set(existingRows.map((r) => r.id));
    const missingSeeds = [];
    for (const seed of this.seeds.values()) {
      if (!existingIds.has(seed.id)) missingSeeds.push(seed);
    }
    if (missingSeeds.length === 0) return;

    const timestamp = new Date(now).toISOString();
    shared.delete(this.#sql);

    if (existingIds.size === 0) {
      const descriptors = missingSeeds.map((seed) => this.#cabinetDescriptor(seed));
      const cacheKey = descriptors
        .map((d) => `${d.id}:${d.kind}:${d.vmFamily ?? ""}:${d.origin}:${d.isVmHost ? 1 : 0}`)
        .join("|");
      let template = seedPlacementCache.get(cacheKey);
      if (!template) {
        let state = createPlacementState();
        const placements = [];
        const history = [];
        for (const descriptor of descriptors) {
          const placed = placeNextCabinet(state, descriptor, {
            reason: "auto",
            actor: "system:seed",
            timestamp: "1970-01-01T00:00:00.000Z",
          });
          state = placed.state;
          placements.push(placed.placement);
          history.push(placed.historyEntry);
        }
        template = { placements, history };
        seedPlacementCache.set(cacheKey, template);
      }
      const seqMap = new Map();
      for (const row of this.rows("SELECT id, max(seq) AS max_seq FROM cabinet_location_history GROUP BY id")) {
        seqMap.set(row.id, row.max_seq);
      }
      for (let i = 0; i < template.placements.length; i++) {
        const p = { ...template.placements[i], placedAt: timestamp };
        this.#insertPlacement(p, timestamp);
        const h = template.history[i];
        const nextSeq = (seqMap.get(h.id) ?? 0) + 1;
        seqMap.set(h.id, nextSeq);
        this.#insertHistoryEntry({
          ...h,
          seq: nextSeq,
          timestamp,
          actor: actorId,
        });
      }
      return;
    }

    let state = this.#loadPlacementState();
    for (const seed of missingSeeds) {
      const placed = placeNextCabinet(state, this.#cabinetDescriptor(seed), {
        reason: "auto",
        actor: actorId,
        timestamp,
      });
      state = placed.state;
      this.#insertPlacement(placed.placement, timestamp);
      this.#insertHistoryEntry(placed.historyEntry);
    }
  }

  #loadPlacementState() {
    const state = createPlacementState();
    const rows = this.rows("SELECT * FROM cabinet_placements ORDER BY placed_at ASC, id ASC");
    for (const row of rows) {
      const p = this.#placementFromRow(row);
      state.placements[p.id] = p;
      state.placementOrder.push(p.id);
      state.occupiedSlots[`${p.slot.x},${p.slot.y},${p.slot.slotIndex}`] = p.id;
      const stKey = `${p.slot.x},${p.slot.y}`;
      if (!state.stationOccupancy[stKey]) state.stationOccupancy[stKey] = [];
      state.stationOccupancy[stKey].push(p.id);
    }
    for (const row of this.rows("SELECT id, max(seq) AS max_seq FROM cabinet_location_history GROUP BY id")) {
      state.seqByCabinet[row.id] = row.max_seq;
    }
    return state;
  }

  listPlacements({ includeOverlay = false } = {}) {
    this.#ensureSeedPlacements();
    const state = this.#loadPlacementState();
    const placements = state.placementOrder.map((id) => state.placements[id]);
    return includeOverlay
      ? { placements, overlay: computeClusterOverlay(state) }
      : { placements };
  }

  getPlacement(id) {
    requireValue(typeof id === "string" && id.length > 0 && id.length <= 256, "Invalid listing ID.");
    return this.#placementFromRow(this.one("SELECT * FROM cabinet_placements WHERE id = ?", id));
  }

  cabinetHistory(id, { limit = 200 } = {}) {
    requireValue(typeof id === "string" && id.length > 0 && id.length <= 256, "Invalid listing ID.");
    const safeLimit = Math.max(1, Math.min(500, Number.isSafeInteger(limit) ? limit : 200));
    const rows = this.rows(
      "SELECT * FROM cabinet_location_history WHERE id = ? ORDER BY seq ASC LIMIT ?",
      id,
      safeLimit,
    );
    return { id, history: rows.map((row) => this.#historyFromRow(row)) };
  }

  maxHistoryRowId() {
    return Number(this.one("SELECT coalesce(max(rowid), 0) AS n FROM cabinet_location_history")?.n ?? 0);
  }

  historyAfterRowId(rowId, limit = 500) {
    const safeAfter = Number.isSafeInteger(rowId) && rowId >= 0 ? rowId : 0;
    const safeLimit = Math.max(1, Math.min(5000, Number.isSafeInteger(limit) ? limit : 500));
    const rows = this.rows(
      "SELECT * FROM cabinet_location_history WHERE rowid > ? ORDER BY rowid ASC LIMIT ?",
      safeAfter,
      safeLimit,
    );
    return rows.map((row) => this.#historyFromRow(row));
  }

  getArcadeLayout() {
    const slots = new Array(24).fill(null);
    for (const row of this.rows("SELECT slot, id FROM arcade_layout ORDER BY slot ASC")) {
      if (row.slot >= 0 && row.slot < 24) slots[row.slot] = row.id;
    }
    return { slots };
  }

  moveCabinet(actor, command, now = Date.now()) {
    checkActor(actor);
    requireValue(!actor.guest && actor.admin === true, "Administrator required.", 403);
    const { id, worldPos, slot, reason } = command ?? {};
    const listing = this.#lookup(id, true);
    requireValue(worldPos !== undefined || slot !== undefined, "Specify worldPos or slot.");
    const timestamp = new Date(now).toISOString();
    let state = this.#loadPlacementState();
    let placed = null;
    if (!Object.hasOwn(state.placements, id)) {
      placed = placeNextCabinet(state, this.#cabinetDescriptor({ ...listing, id }), {
        reason: "auto",
        actor: actor.id,
        timestamp,
      });
      state = placed.state;
    }
    let moved;
    try {
      moved = moveCabinetManual(state, id, {
        ...(worldPos !== undefined ? { worldPos } : {}),
        ...(slot !== undefined ? { slot } : {}),
        actor: actor.id,
        reason:
          reason === "admin-pickup-drop" || reason === "admin-web-move"
            ? reason
            : "admin-move",
        timestamp,
      });
    } catch (error) {
      const msg = error?.message || "Invalid cabinet move.";
      throw Object.assign(new Error(msg), { status: msg.includes("already occupied") ? 409 : 400 });
    }
    shared.delete(this.#sql);
    if (placed) {
      this.#insertPlacement(placed.placement, timestamp);
      this.#insertHistoryEntry(placed.historyEntry);
    }
    this.rows(
      `UPDATE cabinet_placements SET
        slot_x = ?, slot_y = ?, slot_index = ?,
        world_x = ?, world_y = ?, slot_dx = ?, slot_dy = ?, updated_at = ?
      WHERE id = ?`,
      moved.placement.slot.x,
      moved.placement.slot.y,
      moved.placement.slot.slotIndex,
      moved.placement.worldPos.x,
      moved.placement.worldPos.y,
      moved.placement.slotOffset.dx,
      moved.placement.slotOffset.dy,
      timestamp,
      id,
    );
    this.#insertHistoryEntry(moved.historyEntry);
    return { ok: true, placement: moved.placement, historyEntry: moved.historyEntry };
  }

  syncCabinet(actor, command, now = Date.now()) {
    checkActor(actor);
    requireValue(!actor.guest && actor.admin === true, "Administrator required.", 403);
    const { id } = command ?? {};
    requireValue(typeof id === "string" && id.length > 0 && id.length <= 256, "Invalid listing ID.");
    this.#ensureSeedPlacements(now, "system:seed");
    const state = this.#loadPlacementState();
    requireValue(Object.hasOwn(state.placements, id), "Cabinet has no placement.", 404);
    const timestamp = new Date(now).toISOString();
    let synced;
    try {
      synced = syncCabinetRegistration(state, id, { actor: actor.id, timestamp });
    } catch (error) {
      const msg = error?.message || "Failed to sync cabinet registration.";
      throw Object.assign(new Error(msg), { status: 400 });
    }
    shared.delete(this.#sql);
    this.rows(
      `UPDATE cabinet_placements SET
        slot_x = ?, slot_y = ?, slot_index = ?,
        slot_dx = ?, slot_dy = ?, updated_at = ?
      WHERE id = ?`,
      synced.placement.slot.x,
      synced.placement.slot.y,
      synced.placement.slot.slotIndex,
      synced.placement.slotOffset.dx,
      synced.placement.slotOffset.dy,
      timestamp,
      id,
    );
    this.#insertHistoryEntry(synced.historyEntry);
    return { ok: true, placement: synced.placement, historyEntry: synced.historyEntry };
  }

  shuffleCabinets(actor, command, now = Date.now()) {
    checkActor(actor);
    requireValue(!actor.guest && actor.admin === true, "Administrator required.", 403);
    const mode = command?.mode ?? "nudge";
    const cycles = command?.cycles ?? 1;
    requireValue(mode === "nudge" || mode === "reroll", "Invalid shuffle mode.");
    requireValue(Number.isInteger(cycles) && cycles >= 1 && cycles <= 3, "Shuffle cycles must be 1, 2, or 3.");
    this.#ensureSeedPlacements(now, "system:seed");
    const state = this.#loadPlacementState();
    if (state.placementOrder.length === 0) {
      return { ok: true, count: 0, placements: [], historyCount: 0 };
    }
    const timestamp = new Date(now).toISOString();
    const extraOpts = command?.options && typeof command.options === "object" ? command.options : {};
    const shuffled = shuffleWarehouse(state, {
      ...extraOpts,
      mode,
      cycles,
      ...(command?.seed !== undefined ? { seed: command.seed } : {}),
      actor: actor.id,
      timestamp,
    });
    shared.delete(this.#sql);
    this.rows("DELETE FROM cabinet_placements");
    for (const p of shuffled.placements) {
      this.#insertPlacement(p, timestamp);
    }
    for (const entry of shuffled.history) {
      this.#insertHistoryEntry(entry);
    }
    return {
      ok: true,
      count: shuffled.placements.length,
      placements: shuffled.placements,
      historyCount: shuffled.history.length,
    };
  }

  rerollCabinets(actor, command, now = Date.now()) {
    checkActor(actor);
    requireValue(!actor.guest && actor.admin === true, "Administrator required.", 403);
    const includeSeeds = command?.includeSeeds !== false;
    const descriptors = [];
    const seenIds = new Set();
    if (includeSeeds) {
      for (const seed of this.seeds.values()) {
        seenIds.add(seed.id);
        descriptors.push(this.#cabinetDescriptor(seed));
      }
    }
    for (const row of this.rows(
      `SELECT r.id, r.namespace, r.name, r.manifest FROM releases r ORDER BY r.namespace, r.name`,
    )) {
      if (seenIds.has(row.id)) continue;
      seenIds.add(row.id);
      const manifest = JSON.parse(row.manifest);
      descriptors.push(this.#cabinetDescriptor({ ...manifest, id: row.id, namespace: row.namespace, name: row.name }));
    }
    const prevMap = new Map();
    for (const row of this.rows("SELECT * FROM cabinet_placements")) {
      prevMap.set(row.id, this.#placementFromRow(row));
    }
    const seqMap = new Map();
    for (const row of this.rows("SELECT id, max(seq) AS max_seq FROM cabinet_location_history GROUP BY id")) {
      seqMap.set(row.id, row.max_seq);
    }
    const timestamp = new Date(now).toISOString();
    const extraOpts = command?.options && typeof command.options === "object" ? command.options : {};
    const reason = typeof extraOpts.reason === "string" && extraOpts.reason ? extraOpts.reason : "reroll";
    const rerolled = rerollAllCabinets(descriptors, {
      ...extraOpts,
      ...(command?.seed !== undefined ? { seed: command.seed } : {}),
      reason,
      actor: actor.id,
      timestamp,
    });
    shared.delete(this.#sql);
    this.rows("DELETE FROM cabinet_placements");
    for (const p of rerolled.placements) {
      this.#insertPlacement(p, timestamp);
    }
    for (const entry of rerolled.history) {
      const nextSeq = (seqMap.get(entry.id) ?? 0) + 1;
      seqMap.set(entry.id, nextSeq);
      const prev = prevMap.get(entry.id) ?? null;
      this.#insertHistoryEntry({
        ...entry,
        seq: nextSeq,
        prevSlot: prev?.slot ?? entry.prevSlot ?? null,
        prevWorldPos: prev?.worldPos ?? entry.prevWorldPos ?? null,
        prevSlotOffset: prev?.slotOffset ?? entry.prevSlotOffset ?? null,
      });
    }
    return {
      ok: true,
      count: rerolled.placements.length,
      placements: rerolled.placements,
      historyCount: rerolled.history.length,
    };
  }

  setArcadeLayout(actor, command, now = Date.now()) {
    checkActor(actor);
    requireValue(!actor.guest && actor.admin === true, "Administrator required.", 403);
    const rawSlots = command?.slots;
    if (rawSlots !== null) {
      requireValue(Array.isArray(rawSlots) && rawSlots.length <= 24, "Arcade layout accepts up to 24 slots.");
    }
    const seen = new Set();
    const normalized = new Array(24).fill(null);
    if (Array.isArray(rawSlots)) {
      for (let i = 0; i < rawSlots.length; i++) {
        const val = rawSlots[i];
        if (val === null || val === undefined || val === "") continue;
        requireValue(typeof val === "string" && val.length > 0 && val.length <= 256, "Invalid arcade slot listing ID.");
        requireValue(!seen.has(val), `Duplicate listing "${val}" in arcade layout.`);
        try {
          this.#lookup(val, true);
        } catch (err) {
          if (err?.status === 404) requireValue(false, `Unknown listing "${val}" in arcade layout.`, 400);
          throw err;
        }
        seen.add(val);
        normalized[i] = val;
      }
    }
    shared.delete(this.#sql);
    this.rows("DELETE FROM arcade_layout");
    for (let i = 0; i < 24; i++) {
      if (normalized[i] !== null) {
        this.rows(
          "INSERT INTO arcade_layout(slot, id, updated_at, updated_by) VALUES (?, ?, ?, ?)",
          i,
          normalized[i],
          now,
          actor.id,
        );
      }
    }
    return { ok: true, slots: normalized };
  }

  applyExternalPlacements(placements, { history = [], replace = false, now = Date.now() } = {}) {
    const list = Array.isArray(placements) ? placements : [];
    const timestamp = new Date(now).toISOString();
    shared.delete(this.#sql);
    if (replace) {
      this.rows("DELETE FROM cabinet_placements");
    }
    let applied = 0;
    for (const p of list) {
      if (
        !p ||
        typeof p.id !== "string" ||
        !p.id ||
        p.id.length > 256 ||
        !p.slot ||
        !Number.isInteger(p.slot.x) ||
        !Number.isInteger(p.slot.y) ||
        !Number.isInteger(p.slot.slotIndex) ||
        !p.worldPos ||
        !Number.isFinite(p.worldPos.x) ||
        !Number.isFinite(p.worldPos.y)
      ) {
        continue;
      }
      this.#upsertPlacement(
        {
          id: p.id,
          title: typeof p.title === "string" ? p.title : "",
          slot: { x: p.slot.x, y: p.slot.y, slotIndex: p.slot.slotIndex },
          worldPos: { x: p.worldPos.x, y: p.worldPos.y },
          slotOffset: {
            dx: Number.isFinite(p.slotOffset?.dx) ? p.slotOffset.dx : 0,
            dy: Number.isFinite(p.slotOffset?.dy) ? p.slotOffset.dy : 0,
          },
          familyAccent: typeof p.familyAccent === "string" && p.familyAccent ? p.familyAccent : "#64d898",
          kind: typeof p.kind === "string" && p.kind ? p.kind : "roc",
          vmFamily: typeof p.vmFamily === "string" && p.vmFamily ? p.vmFamily : null,
          origin: typeof p.origin === "string" && p.origin ? p.origin : "repo",
          isVmHost: Boolean(p.isVmHost),
          placedAt: typeof p.placedAt === "string" && p.placedAt ? p.placedAt : timestamp,
          seed: typeof p.seed === "string" && p.seed ? p.seed : p.id,
          telemetry: p.telemetry ?? null,
        },
        timestamp,
      );
      applied++;
    }
    const histList = Array.isArray(history) ? history : [];
    let historyApplied = 0;
    if (histList.length > 0) {
      const seqMap = new Map();
      for (const row of this.rows("SELECT id, max(seq) AS max_seq FROM cabinet_location_history GROUP BY id")) {
        seqMap.set(row.id, row.max_seq);
      }
      for (const h of histList) {
        if (!h || typeof h.id !== "string" || !h.id || !h.nextSlot || !h.nextWorldPos) continue;
        const nextSeq = (seqMap.get(h.id) ?? 0) + 1;
        seqMap.set(h.id, nextSeq);
        this.#insertHistoryEntry({
          id: h.id,
          seq: nextSeq,
          timestamp: typeof h.timestamp === "string" && h.timestamp ? h.timestamp : timestamp,
          actor: typeof h.actor === "string" && h.actor ? h.actor : "super-world",
          reason: typeof h.reason === "string" && h.reason ? h.reason : "admin-move",
          prevSlot: h.prevSlot ?? null,
          nextSlot: h.nextSlot,
          prevWorldPos: h.prevWorldPos ?? null,
          nextWorldPos: h.nextWorldPos,
          prevSlotOffset: h.prevSlotOffset ?? null,
          nextSlotOffset: h.nextSlotOffset ?? { dx: 0, dy: 0 },
          telemetry: h.telemetry ?? null,
        });
        historyApplied++;
      }
    }
    return { ok: true, count: applied, historyCount: historyApplied };
  }

  applyExternalArcadeLayout(rawSlots, actorId = "super-world", now = Date.now()) {
    if (rawSlots !== null) {
      requireValue(Array.isArray(rawSlots) && rawSlots.length <= 24, "Arcade layout accepts up to 24 slots.");
    }
    const seen = new Set();
    const normalized = new Array(24).fill(null);
    if (Array.isArray(rawSlots)) {
      for (let i = 0; i < rawSlots.length; i++) {
        const val = rawSlots[i];
        if (val === null || val === undefined || val === "") continue;
        requireValue(typeof val === "string" && val.length > 0 && val.length <= 256, "Invalid arcade slot listing ID.");
        requireValue(!seen.has(val), `Duplicate listing "${val}" in arcade layout.`);
        seen.add(val);
        normalized[i] = val;
      }
    }
    shared.delete(this.#sql);
    this.rows("DELETE FROM arcade_layout");
    const safeActor = typeof actorId === "string" && actorId ? actorId : "super-world";
    for (let i = 0; i < 24; i++) {
      if (normalized[i] !== null) {
        this.rows(
          "INSERT INTO arcade_layout(slot, id, updated_at, updated_by) VALUES (?, ?, ?, ?)",
          i,
          normalized[i],
          now,
          safeActor,
        );
      }
    }
    return { ok: true, slots: normalized };
  }
}

export function readUserUsage(sql, actorId, limit = 12) {
  const empty = { usageMs: 0, usageHours: 0, totalOpens: 0, topApps: [] };
  if (!sql || typeof sql.exec !== "function" || typeof actorId !== "string" || !actorId) return empty;
  try {
    const visitCols = sql.exec("PRAGMA table_info(visits)").toArray();
    const hasVisitUsage = visitCols.some((c) => c.name === "play_ms") && visitCols.some((c) => c.name === "opens");
    const table = hasVisitUsage ? "visits" : (
      sql.exec("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'user_app_usage'").toArray().length
        ? "user_app_usage" : null
    );
    if (!table) return empty;
    const totals = sql.exec(
      `SELECT coalesce(sum(play_ms), 0) AS ms, coalesce(sum(opens), 0) AS opens FROM ${table} WHERE actor = ?`,
      actorId,
    ).toArray()[0];
    const usageMs = Number(totals?.ms ?? 0);
    const totalOpens = Number(totals?.opens ?? 0);
    const usageHours = Math.round((usageMs / 3_600_000) * 10) / 10;
    const topRows = sql.exec(
      `SELECT id, play_ms, opens FROM ${table} WHERE actor = ? AND (play_ms > 0 OR opens > 0) ORDER BY play_ms DESC, opens DESC, id ASC LIMIT ?`,
      actorId,
      Math.max(1, Math.min(32, Math.floor(Number(limit) || 12))),
    ).toArray();
    const topApps = topRows.map((row) => ({
      id: row.id,
      playMs: Number(row.play_ms ?? 0),
      playHours: Math.round((Number(row.play_ms ?? 0) / 3_600_000) * 10) / 10,
      opens: Number(row.opens ?? 0),
    }));
    return { usageMs, usageHours, totalOpens, topApps };
  } catch {
    return empty;
  }
}

export function getUserUsage(storageOrSql, actorId, limit = 12) {
  const sql = storageOrSql?.sql ?? storageOrSql;
  return readUserUsage(sql, actorId, limit);
}

