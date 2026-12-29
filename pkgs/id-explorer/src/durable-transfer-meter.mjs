// This adapter owns the alarm in a dedicated transfer Durable Object.
// The private host supplies all policy, identity and clock inputs.
import { transferMeter, transferWritable } from "./transfer-meter.mjs";

function oldest(storage) {
  return storage.sql.exec("SELECT min(at) AS at FROM transfer_log").one().at;
}

async function arm(storage, due) {
  if (!Number.isSafeInteger(due) || due < 0) throw Error("Invalid transfer deadline");
  const prior = await storage.getAlarm();
  if (prior === null || prior > due) await storage.setAlarm(due);
}

export async function durableTransferMeter(ctx, options) {
  const { storage } = ctx;
  const { now = Date.now, retentionMs = 86_400_000, scope } = options;
  const meter = transferMeter({ ...options, storage });
  const writable = () => transferWritable(storage, options);
  // Also arm when an authorized host adopts a pre-alarm partition.
  if (writable()) {
    await ctx.blockConcurrencyWhile(async () => {
      const at = oldest(storage);
      if (at !== null) await arm(storage, at + retentionMs);
    });
  }
  function observe(value) {
    return ctx.blockConcurrencyWhile(async () => {
      try {
        if (!writable()) return false;
        const at = now();
        await arm(storage, Math.min(at, oldest(storage) ?? at) + retentionMs);
        return meter.observe(value);
      } catch {
        try {
          if (writable()) storage.sql.exec("UPDATE transfer_scope SET dropped=dropped+1 WHERE id=1 AND scope=?", scope);
        } catch { /* A storage outage can also lose the loss count. */ }
        return false;
      }
    });
  }
  return Object.freeze({ ...meter, observe });
}

export function transferMeterAlarm(ctx, now = Date.now) {
  return ctx.blockConcurrencyWhile(async () => {
    const { storage } = ctx;
    const [row] = storage.sql.exec("SELECT scope,window_ms,capacity,last_at FROM transfer_scope JOIN transfer_policy USING(id) WHERE id=1").toArray();
    if (!row) return;
    const meter = transferMeter({ storage, scope: row.scope, retentionMs: row.window_ms,
      capacity: row.capacity, now: () => Math.max(row.last_at, now()), allowed: role => role === "prune" });
    const next = meter.prune();
    if (next !== null) await storage.setAlarm(next);
    else if (await storage.getAlarm() !== null) await storage.deleteAlarm();
  });
}
