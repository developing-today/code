// #32542. One private purchase journal owns one Durable Object alarm.
// The host supplies the method list, initial report watermark and cadence.
// Never take these, or a payment outcome, from the browser.
import { purchaseHost } from "./purchase-host.mjs";
import { requireLedger } from "./stage.mjs";

const check = ok => requireLedger(ok, "purchase-alarm-unavailable");

export async function scheduledPurchases(storage, options, { since, interval = 60_000, limit = 8 }) {
  const { policy, now = Date.now } = options;
  const methods = Object.freeze({ ...options.methods });
  const names = Object.keys(methods).sort();
  check(names.length > 0 && names.every(name => Object.hasOwn(policy.windows, name) &&
    methods[name]?.name === name && typeof methods[name].check === "function" &&
    typeof methods[name].begin === "function") &&
    typeof since === "string" && /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$/.test(since) &&
    Number.isFinite(Date.parse(since)) && new Date(since).toISOString() === since.slice(0, -1) + ".000Z" &&
    Number.isSafeInteger(interval) && interval > 0 && Number.isSafeInteger(limit) && limit > 0 && limit <= 64);
  const host = purchaseHost(storage, { ...options, methods });
  const sql = (query, ...args) => storage.sql.exec(query, ...args).toArray();
  sql(`CREATE TABLE IF NOT EXISTS purchase_schedule(
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), last_method TEXT, due INTEGER NOT NULL)`);
  const clock = () => {
    const at = now();
    check(Number.isSafeInteger(at) && at >= 0 && Number.isSafeInteger(at + interval));
    return at;
  };
  const schedule = () => sql("SELECT last_method,due FROM purchase_schedule WHERE singleton=1")[0];
  sql("INSERT OR IGNORE INTO purchase_schedule VALUES(1,NULL,?)", clock() + interval);

  async function arm() {
    const alarm = await storage.getAlarm();
    const { due } = schedule();
    check(Number.isSafeInteger(due) && due >= 0);
    if (alarm === null || alarm > due) await storage.setAlarm(due);
  }
  async function tick() {
    // A restart after reserving a method must leave a wakeup. Persist
    // the wakeup before advancing the round-robin cursor, and advance
    // before awaiting a provider so a failing method cannot starve peers.
    const at = clock();
    const { due, last_method } = schedule();
    if (at < due) { await arm(); return; }
    const method = names.find(name => name > (last_method ?? "")) ?? names[0];
    await storage.setAlarm(at + interval);
    const changed = sql("UPDATE purchase_schedule SET last_method=?,due=? WHERE singleton=1 AND due=? RETURNING due",
      method, at + interval, due);
    if (!changed.length) return;
    try {
      return await host.service.reconcile(method, since, limit);
    } catch {
      // No private adapter, URL or storage errors in an alarm result.
      check(false);
    } finally {
      await arm();
    }
  }
  // Do not accept a new checkout before the first durable wakeup. The
  // same open path repairs a missing alarm on a later object activation.
  await arm();
  let active;
  function alarm() {
    active ??= tick().finally(() => { active = undefined; });
    return active;
  }
  return Object.freeze({ ...host, alarm });
}
