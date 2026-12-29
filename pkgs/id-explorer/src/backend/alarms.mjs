// One SQLite Durable Object alarm per private pool. The committed world
// deadlines are authoritative. A timer is only a hint to rescan that state.
function check(ok) {
  if (!ok) throw Error("backend-alarm-refused");
}

export function backendAlarms(ctx, { resolve, now = Date.now, batch = 4 }) {
  check(Number.isInteger(batch) && batch > 0 && batch <= 16);
  const { storage } = ctx;
  const sql = (q, ...args) => storage.sql.exec(q, ...args).toArray();
  sql(`CREATE TABLE IF NOT EXISTS backend_retry(
    instance TEXT PRIMARY KEY, version TEXT, generation INTEGER, due INTEGER,
    attempts INTEGER, retry INTEGER, reason TEXT)`);
  function clock() {
    const at = now();
    check(Number.isSafeInteger(at) && at >= 0 && at <= Number.MAX_SAFE_INTEGER - 86400000);
    return at;
  }
  function pending() {
    if (!sql("SELECT 1 FROM sqlite_master WHERE type='table' AND name='backend_worlds'").length) return [];
    const deadlines = [];
    for (const { backend, state } of sql("SELECT backend,state FROM backend_worlds ORDER BY backend,shard")) {
      const { status, instance, version, generation, due } = JSON.parse(state);
      if (status !== "ready" || due === null ||
          sql("SELECT 1 FROM backend_revoked WHERE backend=? AND version=?", backend, version).length) continue;
      const prior = sql(`SELECT attempts,retry FROM backend_retry
        WHERE instance=? AND version=? AND generation=? AND due=?`, instance, version, generation, due)[0];
      deadlines.push({ instance, version, generation, due, attempts: prior?.attempts ?? 0,
        next: Math.max(due, prior?.retry ?? 0) });
    }
    return deadlines.sort((a, b) => a.next - b.next);
  }
  async function reconcile() {
    const [first] = pending();
    const armed = await storage.getAlarm();
    if (!first) {
      if (armed !== null) await storage.deleteAlarm();
      return null;
    }
    // Yield to control traffic between batches even after a long outage.
    const deadline = Math.max(clock() + 25, first.next);
    if (armed !== deadline) await storage.setAlarm(deadline);
    return deadline;
  }

  // Install and control changes run under the same serialization fence.
  // Arm first so a crash after committing a new deadline cannot strand it.
  function change(instance, action, ...args) {
    return ctx.blockConcurrencyWhile(async () => {
      check(action === "install" || action === "control");
      const fallback = clock() + 1000;
      const armed = await storage.getAlarm();
      if (armed === null || armed > fallback) await storage.setAlarm(fallback);
      try {
        const result = resolve(instance)[action](...args);
        sql("DELETE FROM backend_retry WHERE instance=?", instance);
        return result;
      } finally { await reconcile(); }
    });
  }

  function alarm() {
    return ctx.blockConcurrencyWhile(async () => {
      const at = clock();
      const wakeups = pending().filter(row => row.next <= at).slice(0, batch);
      if (wakeups.length) await storage.setAlarm(at + 1000);
      let committed = 0, deferred = 0;
      for (const { instance, version, generation, due, attempts } of wakeups) {
        let status;
        try {
          const result = await resolve(instance).turn("wake", { version, generation, due });
          status = result.status;
        } catch { status = "unavailable"; }
        if (["wake", "catch-up", "stale"].includes(status)) {
          sql("DELETE FROM backend_retry WHERE instance=?", instance);
          if (status !== "stale") committed++;
          continue;
        }
        // No replay of failed effects. Retry the same fenced deadline and
        // leave other worlds free to progress through their own timers.
        const reason = ["capacity", "backpressure"].includes(status) ? status : "unavailable";
        const retry = clock() + Math.min(60000, 1000 * 2 ** Math.min(6, attempts));
        sql("INSERT OR REPLACE INTO backend_retry VALUES(?,?,?,?,?,?,?)",
          instance, version, generation, due, attempts + 1, retry, reason);
        deferred++;
      }
      return { committed, deferred, next: await reconcile() };
    });
  }

  return Object.freeze({ change, alarm, startup: () => ctx.blockConcurrencyWhile(reconcile) });
}
