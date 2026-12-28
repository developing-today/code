// Private anti-nagging state. No grant, app text or authorization data
// is restored from these rows. Scope keys come from the permission gate.
const positive = n => Number.isSafeInteger(n) && n > 0;
const capacity = 512;
const abandonedMs = 600_000;

function check(ok) {
  if (!ok) throw Error("permission-queue-unavailable");
}

export function permissionLimits({ storage, user, provider, active, signal }) {
  const rows = (stmt, ...args) => storage.sql.exec(stmt, ...args).toArray();
  const live = () => !signal.aborted && active(user, provider, null) === true;
  check(live());
  rows(`CREATE TABLE IF NOT EXISTS wallet_permission_requests(
    user TEXT NOT NULL, provider TEXT NOT NULL, publisher TEXT NOT NULL, app TEXT NOT NULL,
    token TEXT NOT NULL, scope TEXT NOT NULL, started INTEGER NOT NULL, rate_until INTEGER NOT NULL,
    pending_until INTEGER NOT NULL, blocked_until INTEGER NOT NULL,
    PRIMARY KEY(user,provider,publisher,app,token))`);

  return function bind(publisher, app, maxRequests, windowMs) {
    const scope = [user, provider, publisher, app];
    const where = "user=? AND provider=? AND publisher=? AND app=?";
    const expired = "rate_until<=? AND pending_until<=? AND blocked_until<=?";
    function inspect(keys, at) {
      check(live() && positive(at) && keys.length > 0 && keys.length <= 8 &&
        new Set(keys).size === keys.length && keys.every(key => typeof key === "string" && key.length <= 256));
      const history = rows(`SELECT scope,started,rate_until,pending_until,blocked_until
        FROM wallet_permission_requests WHERE ${where} AND NOT (${expired}) LIMIT ?`,
      ...scope, at, at, at, capacity + 1);
      check(history.every(row => positive(row.started) && row.started <= at && positive(row.rate_until) &&
        row.rate_until > row.started && (row.pending_until === 0 || positive(row.pending_until)) &&
        (row.blocked_until === 0 || positive(row.blocked_until))));
      if (history.some(r => keys.includes(r.scope) && r.blocked_until > at)) return "deny";
      if (history.some(r => keys.includes(r.scope) && r.pending_until > at)) return "pending";
      return history.length + keys.length > capacity ||
        history.filter(r => r.rate_until > at).length + keys.length > maxRequests ? "deny" : null;
    }

    function reserve(keys, at) {
      return storage.transactionSync(() => {
        const status = inspect(keys, at);
        if (status) return { status };
        const rate = at + windowMs, pending = at + abandonedMs;
        check(positive(rate) && positive(pending));
        rows(`DELETE FROM wallet_permission_requests WHERE ${where} AND ${expired}`, ...scope, at, at, at);
        const tickets = keys.map(key => {
          const token = crypto.randomUUID();
          rows("INSERT INTO wallet_permission_requests VALUES(?,?,?,?,?,?,?,?,?,0)",
            ...scope, token, key, at, rate, pending);
          // A closing wallet may retire only its own reservation. A new
          // wallet cannot release a concurrent prompt or extend its grant.
          return (now, blocked) => {
            check(positive(now) && now >= at && now < pending && (blocked === 0 || positive(blocked)));
            const result = rows(`UPDATE wallet_permission_requests SET pending_until=0,blocked_until=?
              WHERE ${where} AND token=? AND pending_until=? RETURNING token`, blocked, ...scope, token, pending);
            return result.length === 1 && live();
          };
        });
        return { tickets };
      });
    }
    return Object.freeze({ inspect, reserve });
  };
}
