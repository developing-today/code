// SQL and all mutations stay synchronous. The owning Durable Object wraps
// each write or download in storage.transactionSync, including quota checks.
const PERSONAL = /^u-[a-f0-9]{64}$/;
const GROUP = /^g-[a-z0-9][a-z0-9-]{0,62}$/;
const TTL = 90_000;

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

function checkActor(actor) {
  requireValue(personal(actor?.id), "A personal identity is required.", 403);
}

export class Catalog {
  constructor(sql, seeds) {
    this.rows = (query, ...params) => sql.exec(query, ...params).toArray();
    this.one = (...args) => this.rows(...args)[0];
    this.seeds = new Map(seeds.map(seed => [seed.id, seed]));
    this.defaults = new Map(seeds.map(seed => [checkedName(seed.name), seed.id]));
    // Keep published app IDs and existing links stable. As with any other
    // bundled alias, an explicit admin assignment or removal wins.
    for (const [id, alias] of [["irc", "chat"], ["phpbb", "forums"], ["obsidian", "vault"]]) {
      if (this.seeds.get(id)?.namespace === "id" && !this.defaults.has(alias)) this.defaults.set(alias, id);
    }
    this.rows(`CREATE TABLE IF NOT EXISTS releases (
      id TEXT PRIMARY KEY, namespace TEXT NOT NULL, name TEXT NOT NULL,
      manifest TEXT NOT NULL, filename TEXT NOT NULL, sha256 TEXT NOT NULL,
      package BLOB NOT NULL, UNIQUE(namespace, name))`);
    this.rows(`CREATE TABLE IF NOT EXISTS publishers (
      namespace TEXT NOT NULL, member TEXT NOT NULL, PRIMARY KEY(namespace, member))`);
    // A token belongs to one upload attempt. Only live rows identify
    // downloadable objects. Keep tombstones until the bucket confirms deletion.
    this.rows(`CREATE TABLE IF NOT EXISTS package_objects (
      token TEXT PRIMARY KEY, actor TEXT NOT NULL, namespace TEXT NOT NULL, name TEXT NOT NULL,
      size INTEGER NOT NULL, phase TEXT NOT NULL, expires INTEGER, metadata TEXT, release_id TEXT)`);
    this.rows("CREATE UNIQUE INDEX IF NOT EXISTS package_release ON package_objects(release_id)");
    this.rows("CREATE TABLE IF NOT EXISTS hidden_releases (id TEXT PRIMARY KEY)");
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
      PRIMARY KEY(id, actor))`);
    this.rows("CREATE INDEX IF NOT EXISTS live ON visits(id, seen, shard)");
  }

  read(actor, now = Date.now()) {
    checkActor(actor);
    const namespaces = actor.guest ? [] : [actor.id, ...this.rows(
      "SELECT namespace FROM publishers WHERE member = ? ORDER BY namespace", actor.id
    ).map(row => row.namespace)];
    const groups = new Map();
    if (!actor.guest && actor.admin === true) {
      for (const { namespace, member } of this.rows("SELECT * FROM publishers ORDER BY namespace, member")) {
        if (!groups.has(namespace)) groups.set(namespace, []);
        groups.get(namespace).push(member);
      }
    }
    const hidden = new Set(this.rows("SELECT id FROM hidden_releases").map(r=>r.id));
    const releases = this.rows(`SELECT r.id, r.namespace, r.name, r.manifest, r.filename, r.sha256,
      coalesce(o.size, length(r.package)) AS size FROM releases r
      LEFT JOIN package_objects o ON o.release_id = r.id ORDER BY r.namespace, r.name`)
      .filter(row => actor.admin || !hidden.has(row.id))
      .map(({ manifest, ...row }) => ({ ...JSON.parse(manifest), ...row, hidden:hidden.has(row.id) }));
    const counters = new Map(this.rows("SELECT * FROM counters").map(row => [row.id, row]));
    const users = new Map(this.rows("SELECT id, count(*) AS n FROM visits GROUP BY id")
      .map(row => [row.id, row.n]));
    const live = new Map();
    for (const { id, shard, n } of this.rows(
      "SELECT id, shard, count(*) AS n FROM visits WHERE seen > ? GROUP BY id, shard", now - TTL
    )) {
      if (!live.has(id)) live.set(id, {});
      live.get(id)[shard] = n;
    }
    const listings = [...this.seeds.values(), ...releases].map(listing => {
      const { id } = listing;
      const stats = counters.get(id);
      const activeByShard = live.get(id) ?? {};
      return {
        sha256: null, filename: null, ...listing,
        featured: Boolean(stats?.featured ?? (this.seeds.has(id) && listing.featured)),
        downloads: stats?.downloads ?? 0, users: users.get(id) ?? 0,
        active: Object.values(activeByShard).reduce((sum, n) => sum + n, 0),
        activeByShard, peak: stats?.peak ?? 0, shardPeak: stats?.shardPeak ?? 0,
      };
    });
    const aliases = new Map(this.defaults);
    const available = new Set(listings.map(row => row.id));
    const publishers = new Set(listings.filter(row=>!row.hidden).map(row=>row.namespace));
    for (const { name, id } of this.rows("SELECT * FROM aliases")) {
      if (available.has(id)) aliases.set(name, id);
      else aliases.delete(name);
    }
    return {
      actor: actor.guest ? { id: actor.id, guest: true, admin: false } : { id: actor.id, admin: actor.admin === true }, namespaces,
      groups: Array.from(groups, ([namespace, members]) => ({ namespace, members })),
      aliases: Object.fromEntries(aliases), listings,
      following: actor.guest ? [] : this.rows(
        "SELECT namespace FROM follows WHERE actor=? ORDER BY namespace", actor.id
      ).map(row=>row.namespace).filter(ns=>publishers.has(ns)),
      library: actor.guest ? [] : this.rows(
        "SELECT id,version,digest FROM library WHERE actor=? ORDER BY id", actor.id
      ).filter(row=>available.has(row.id) && !hidden.has(row.id)),
    };
  }

  lookup(id) {
    requireValue(typeof id === "string" && id.length <= 256, "Invalid listing ID.");
    if (this.seeds.has(id)) return this.seeds.get(id);
    const row = this.one("SELECT manifest FROM releases WHERE id = ?", id);
    requireValue(row, "Unknown listing.", 404);
    return JSON.parse(row.manifest);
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

  // The optional third argument comes only from the completed R2 transfer,
  // never from a field on the client's command.
  publish(actor, { listing, bytes, sha256, filename }, token) {
    const { name, namespace } = this.checkPublisher(actor, listing, token);
    if (token) {
      requireValue(this.one(`SELECT 1 FROM package_objects WHERE token = ? AND actor = ?
        AND namespace = ? AND name = ? AND phase = 'writing'`, token, actor.id, namespace, name),
      "Upload no longer active.", 409);
      // Keep the original non-null BLOB column, preserving older releases in place.
      bytes = new Uint8Array([0]).buffer;
    }
    requireValue(bytes instanceof ArrayBuffer && (bytes.byteLength > 0 || token), "Attach a package.");
    requireValue(bytes.byteLength <= 1024 * 1024, "Package exceeds 1 MiB.", 413);
    requireValue(typeof filename === "string" && filename.length > 0 && filename.length <= 256 &&
      typeof sha256 === "string" && /^[a-f0-9]{64}$/.test(sha256), "Invalid package metadata.");

    // The host provides the validated manifest, filename, digest and bytes.
    // Only bundled apps may reference a same-origin asset.
    const data = { ...listing, name };
    for (const key of ["id", "asset", "featured", "downloads", "users", "active", "activeByShard",
      "peak", "shardPeak", "sha256", "filename", "bytes"]) delete data[key];
    const manifest = JSON.stringify(data);
    const size = new TextEncoder().encode(manifest).length;
    requireValue(size <= 65536, "Manifest exceeds 64 KiB.", 413);
    const existing = this.one("SELECT id FROM releases WHERE namespace = ? AND name = ?", namespace, name);
    const id = existing?.id ?? crypto.randomUUID();
    const usage = this.one(`SELECT count(*) AS total, count(*) FILTER(WHERE namespace = ?) AS owned,
      coalesce(sum(length(CAST(manifest AS BLOB))), 0) AS bytes FROM releases WHERE id != ?`, namespace, id);
    requireValue(usage.total < 256 && usage.owned < 64 && usage.bytes + size <= 4194304,
      "Catalog capacity reached.", 409);
    this.rows(`INSERT INTO releases(id, namespace, name, manifest, filename, sha256, package)
      VALUES(?, ?, ?, ?, ?, ?, ?) ON CONFLICT(namespace, name) DO UPDATE SET
      manifest = excluded.manifest, filename = excluded.filename,
      sha256 = excluded.sha256, package = excluded.package`,
    id, namespace, name, manifest, filename, sha256, bytes);
    this.rows("UPDATE package_objects SET phase = 'trash', release_id = NULL WHERE release_id = ?", id);
    if (token) this.rows(`UPDATE package_objects SET phase = 'live', release_id = ?, expires = NULL,
      metadata = NULL WHERE token = ?`, id, token);
    if (existing) this.rows("UPDATE visits SET seen = NULL WHERE id = ? AND shard > ?", id, listing.shards);
    return { id };
  }

  write(actor, command, now = Date.now()) {
    checkActor(actor);
    requireValue(!actor.guest, "Sign in to change the catalog.", 403);
    const { op, id, namespace, member, featured, shard } = command ?? {};
    if (op === "follow") {
      requireValue(command.owner === actor.id, "Your account changed. Reload the store.", 409);
      requireValue(typeof command.following === "boolean", "Choose whether to follow this publisher.");
      // Bind to the visible listing so an alias change cannot redirect a follow.
      requireValue(this.lookup(id).namespace === namespace &&
        !this.one("SELECT id FROM hidden_releases WHERE id=?", id), "Publisher unavailable.", 404);
      this.rows(command.following
        ? "INSERT OR IGNORE INTO follows(actor,namespace) VALUES(?,?)"
        : "DELETE FROM follows WHERE actor=? AND namespace=?", actor.id, namespace);
      return {namespace, following:command.following};
    }
    if (op === "bookmark") {
      requireValue(typeof command.saved === "boolean", "Choose whether to save this release.");
      requireValue(command.owner === actor.id, "Your account changed. Reload the store.", 409);
      const listing = this.lookup(id);
      requireValue(!this.one("SELECT id FROM hidden_releases WHERE id=?",id), "Listing unavailable.",404);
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
    if (op === "publish") return this.publish(actor, command);
    if (["grant", "revoke", "feature", "alias", "hide"].includes(op)) {
      requireValue(actor.admin === true, "Administrator required.", 403);
    }
    if (op === "grant" || op === "revoke") {
      requireValue(typeof namespace === "string" && GROUP.test(namespace) && personal(member),
        "Use a g- group name and a valid personal ID.");
      if (op === "grant") {
        this.rows("INSERT OR IGNORE INTO publishers(namespace, member) VALUES (?, ?)", namespace, member);
        requireValue(this.one("SELECT count(*) AS n FROM publishers").n <= 4096, "Grant capacity reached.", 409);
      } else {
        this.rows("DELETE FROM publishers WHERE namespace = ? AND member = ?", namespace, member);
      }
      return { namespace };
    }
    if (op === "hide") {
      this.lookup(id);
      requireValue(typeof command.hidden === "boolean" && !this.seeds.has(id), "Choose a publisher release.");
      if (command.hidden) this.rows("INSERT OR IGNORE INTO hidden_releases(id) VALUES(?)",id);
      else this.rows("DELETE FROM hidden_releases WHERE id=?",id);
      return {id};
    }
    if (op === "alias") {
      const alias = checkedName(command.alias);
      if (id !== "") this.lookup(id);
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
      this.lookup(id);
      requireValue(typeof featured === "boolean", "Invalid featured flag.");
      this.rows(`INSERT INTO counters(id, featured) VALUES (?, ?)
        ON CONFLICT(id) DO UPDATE SET featured = excluded.featured`, id, Number(featured));
      return { id };
    }
    requireValue(op === "ping" || op === "leave", "Unknown catalog command.");
    if (command.owner !== undefined)
      requireValue(command.owner === actor.id, "Your account changed. End this session to refresh.", 409);
    const listing = this.lookup(id);
    requireValue(!this.one("SELECT id FROM hidden_releases WHERE id=?",id), "Listing unavailable.",404);
    requireValue(Number.isSafeInteger(shard) && shard >= 1 && shard <= listing.shards, "Invalid shard.");
    if (op === "leave") {
      this.rows("UPDATE visits SET seen = NULL WHERE id = ? AND actor = ? AND shard = ?", id, actor.id, shard);
      return { id };
    }
    const existing = this.one("SELECT shard, seen FROM visits WHERE id = ? AND actor = ?", id, actor.id);
    // A renewal cannot create a new occupancy peak. Use the primary key
    // rather than aggregating every active visitor on each heartbeat.
    // Expiry is strict, matching read(). Rejoins and moves still recount.
    if (existing?.shard === shard && existing.seen !== null &&
        existing.seen > now - TTL && existing.seen <= now) {
      this.rows("UPDATE visits SET seen = ? WHERE id = ? AND actor = ?", now, id, actor.id);
      return {id};
    }
    if (!existing) requireValue(this.one("SELECT count(*) AS n FROM visits").n < 100000,
      "Visitor capacity reached.", 409);
    this.rows(`INSERT INTO visits(id, actor, shard, seen) VALUES (?, ?, ?, ?)
      ON CONFLICT(id, actor) DO UPDATE SET shard = excluded.shard, seen = excluded.seen`, id, actor.id, shard, now);
    this.rows(`INSERT INTO counters(id, peak, shardPeak)
      SELECT ?, count(*), count(*) FILTER(WHERE shard = ?) FROM visits WHERE id = ? AND seen > ?
      ON CONFLICT(id) DO UPDATE SET peak = max(peak, excluded.peak),
      shardPeak = max(shardPeak, excluded.shardPeak)`, id, shard, id, now - TTL);
    return { id };
  }

  remote(id) {
    requireValue(typeof id === "string" && id.length <= 256, "Invalid listing ID.");
    requireValue(!this.one("SELECT id FROM hidden_releases WHERE id=?",id), "Listing unavailable.",404);
    return this.one(`SELECT o.token, o.size, r.sha256 FROM package_objects o
      JOIN releases r ON r.id = o.release_id WHERE o.release_id = ? AND o.phase = 'live'`, id);
  }

  download(id, expectedToken) {
    requireValue(typeof id === "string" && id.length <= 256, "Invalid listing ID.");
    requireValue(this.remote(id)?.token === expectedToken, "Release changed. Please refresh.", 409);
    const seed = this.seeds.get(id);
    const file = seed ? { asset: seed.asset, filename: seed.filename } :
      this.one("SELECT package AS bytes, filename FROM releases WHERE id = ?", id);
    requireValue(file?.asset || file?.bytes, "No download for this listing.", 404);
    this.rows(`INSERT INTO counters(id, downloads) VALUES (?, 1)
      ON CONFLICT(id) DO UPDATE SET downloads = downloads + 1`, id);
    return file;
  }
}
