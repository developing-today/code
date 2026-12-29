// One private, alarm-owning SQLite Durable Object per admitted partition.
// No request may select a storage handle, a policy, a clock or a deadline.
import { runMeterStore } from "./run-meter-store.mjs";
import { runScope } from "../player/run-metering.mjs";
import { stageSource } from "../player/run-trace.mjs";

function first(storage) {
  return storage.sql.exec("SELECT min(at) AS at FROM run_sample").one().at;
}

export function durableRunMeter(ctx, options) {
  const { storage } = ctx;
  const { now = Date.now, retentionMs = 900_000, scope, allowed } = options;
  const tags = runScope(options.tags);
  const meter = runMeterStore({ ...options, storage, tags });
  const write = (kind, commit, site, weight = 1) => ctx.blockConcurrencyWhile(async () => {
    const granted = () => allowed("write", scope, tags) === true &&
      (!site || allowed("span", scope, tags, site) === true);
    try {
      if (!granted()) return false;
      // Arm before appending. If the actor stops between these operations,
      // an extra wakeup is safe. A persisted sample without a timer isn't.
      const at = now();
      const due = Math.min(at, first(storage) ?? at) + retentionMs;
      if (!Number.isSafeInteger(due) || !Number.isSafeInteger(at) || at < 0) return false;
      const armed = await storage.getAlarm();
      if (armed === null || armed > due) await storage.setAlarm(due);
      // The synchronous store checks grants again at the point of commit.
      return commit();
    } catch {
      try {
        if (granted()) storage.sql.exec("UPDATE run_loss SET dropped=dropped+? WHERE kind=?", weight, kind);
      } catch { /* A storage outage may also prevent recording loss. */ }
      return false;
    }
  });
  return Object.freeze({
    ...meter,
    observe: (...args) => write("runs", () => meter.observe(...args)),
    frame: value => write("frames", () => meter.frame(value)),
    frames: values => write("frames", () => meter.frames(values), undefined,
      Array.isArray(values) && values.length ? values.length : 1),
    writer(origin) {
      const site = stageSource(origin);
      const append = meter.writer(site);
      return input => write("spans", () => append(input), site);
    },
  });
}

// Also safe to run at startup to adopt an existing, previously idle store.
// No caller grants survive a restart. Read only the stored policy and grant
// this maintenance pass permission to delete expired rows, never to read them.
export function runMeterAlarm(ctx, now = Date.now) {
  return ctx.blockConcurrencyWhile(async () => {
    const { storage } = ctx;
    const configs = storage.sql.exec("SELECT 1 FROM sqlite_master WHERE type='table' AND name='run_config'").toArray();
    if (!configs.length) return;
    const { policy, last_at } = storage.sql.exec("SELECT policy,last_at FROM run_config WHERE id=1").one();
    const [scope, tags, retentionMs, capacity, frameCapacity] = JSON.parse(policy);
    const meter = runMeterStore({ storage, scope, tags, retentionMs, capacity, frameCapacity,
      allowed: action => action === "prune", now: () => Math.max(last_at, now()) });
    const next = meter.prune();
    if (next !== null) await storage.setAlarm(next);
    else if (await storage.getAlarm() !== null) await storage.deleteAlarm();
  });
}
