// Per-store publication policy. Run changes and admissions inside the
// owning catalog's transactionSync, alongside the release or R2 reservation.
export const DEFAULT_ALLOWANCE = Object.freeze({
  apps: 64, storageBytes: 128 * 1024 * 1024, uploadsPerMinute: 60,
});
const WINDOW = 60_000;

function requireValue(ok, message, status = 400) {
  if (!ok) throw Object.assign(new Error(message), { status });
}

export class PublicationAllowances {
  constructor(catalog, publicPages = false) {
    // Keep existing private keys stable. A slash cannot occur in a valid
    // namespace, even when test bindings share the same SQLite storage.
    this.key = namespace => publicPages ? "public/" + namespace : namespace;
    this.catalog = catalog;
    catalog.rows(`CREATE TABLE IF NOT EXISTS publication_allowances (
      namespace TEXT PRIMARY KEY, apps INTEGER NOT NULL, storageBytes INTEGER NOT NULL,
      uploadsPerMinute INTEGER NOT NULL)`);
    catalog.rows("CREATE TABLE IF NOT EXISTS publication_uploads (namespace TEXT NOT NULL, at INTEGER NOT NULL)");
    catalog.rows("CREATE INDEX IF NOT EXISTS publication_window ON publication_uploads(namespace,at)");
    catalog.rows("CREATE INDEX IF NOT EXISTS publication_expiry ON publication_uploads(at)");
    catalog.rows("CREATE INDEX IF NOT EXISTS publication_objects ON package_objects(namespace,name,phase)");
  }

  #usage(namespace, now, except = "") {
    const { one } = this.catalog;
    // Charge current releases, including hidden ones. A pending replacement
    // reserves only its positive growth. Shrinking uploads cannot donate
    // space to another transfer until their transaction actually commits.
    const live = one(`SELECT count(*) AS apps,
      coalesce(sum(coalesce(o.size,length(r.package))),0) AS bytes FROM releases r
      LEFT JOIN package_objects o ON o.release_id=r.id
      WHERE r.namespace=? AND r.name<>?`, namespace, except);
    const pending = one(`SELECT count(*) FILTER(WHERE r.id IS NULL) AS apps,
      coalesce(sum(max(0,p.size-coalesce(o.size,length(r.package),0))),0) AS bytes
      FROM package_objects p
      LEFT JOIN releases r ON r.namespace=p.namespace AND r.name=p.name
      LEFT JOIN package_objects o ON o.release_id=r.id
      WHERE p.namespace=? AND p.name<>? AND p.phase IN ('ready','writing')`, namespace, except);
    const { uploads } = one(`SELECT count(*) AS uploads FROM publication_uploads
      WHERE namespace=? AND at>?`, this.key(namespace), now - WINDOW);
    return { apps: live.apps + pending.apps, storageBytes: live.bytes + pending.bytes,
      uploadsPerMinute: uploads, reservedApps: pending.apps, reservedBytes: pending.bytes };
  }

  #override(namespace) {
    return this.catalog.one(`SELECT apps, storageBytes, uploadsPerMinute
      FROM publication_allowances WHERE namespace=?`, this.key(namespace));
  }

  describe(namespace, now) {
    const override = this.#override(namespace);
    return { namespace, defaults: DEFAULT_ALLOWANCE, limits: override ?? DEFAULT_ALLOWANCE,
      overridden: Boolean(override), usage: this.#usage(namespace, now), observedAt: new Date(now).toISOString() };
  }

  configure(namespace, limits) {
    if (limits === null) {
      this.catalog.rows("DELETE FROM publication_allowances WHERE namespace=?", this.key(namespace));
      return;
    }
    const keys = Object.keys(DEFAULT_ALLOWANCE);
    requireValue(limits && typeof limits === "object" && !Array.isArray(limits) &&
      Object.keys(limits).length === keys.length && keys.every(key =>
        Object.hasOwn(limits, key) && Number.isSafeInteger(limits[key]) && limits[key] >= 0),
    "Provide nonnegative whole numbers for publication limits.");
    this.catalog.rows(`INSERT INTO publication_allowances(namespace,apps,storageBytes,uploadsPerMinute)
      VALUES(?,?,?,?) ON CONFLICT(namespace) DO UPDATE SET apps=excluded.apps,
      storageBytes=excluded.storageBytes, uploadsPerMinute=excluded.uploadsPerMinute`,
    this.key(namespace), limits.apps, limits.storageBytes, limits.uploadsPerMinute);
  }

  admit(namespace, name, size, now, chargeUpload) {
    const limits = this.#override(namespace) ?? DEFAULT_ALLOWANCE;
    const usage = this.#usage(namespace, now, name);
    requireValue(usage.apps < limits.apps, "Publication count allowance reached.", 409);
    requireValue(Number.isSafeInteger(size) && size > 0 && size <= limits.storageBytes - usage.storageBytes,
      "Publication storage allowance reached.", 409);
    if (!chargeUpload) return;
    requireValue(usage.uploadsPerMinute < limits.uploadsPerMinute,
      "Publication upload rate reached. Try again in a minute.", 429);
    // A successful reservation consumes one upload even if the transfer
    // fails. Completing a reserved transfer does not consume a second one.
    this.catalog.rows(`DELETE FROM publication_uploads WHERE rowid IN
      (SELECT rowid FROM publication_uploads WHERE at<=? ORDER BY at LIMIT 128)`, now - WINDOW);
    this.catalog.rows("INSERT INTO publication_uploads(namespace,at) VALUES(?,?)", this.key(namespace), now);
  }
}
