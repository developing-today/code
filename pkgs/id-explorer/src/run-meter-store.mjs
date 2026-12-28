// #32474. One SQLite Durable Object per principal and release variant.
// Its host chooses the opaque partition and access policy after admission.
// No shared user directory, client-selected SQL, or public read endpoint.
import { stageContributor } from "./run-admin-stages.mjs";
import { runFrame, runObservation, runReport, runScope } from "../player/run-metering.mjs";

import { runStage, stageSource, stageReport, stageViews } from "../player/run-trace.mjs";

const day = 86_400_000;
function check(value) {
  if (!value) throw new Error("Run meter unavailable");
}
const integer = n => Number.isSafeInteger(n) && n >= 0;
const capacityLimit = { runs: 4096, frames: 65536, spans: 4096 };

export function runMeterStore({ storage, scope, tags: input, allowed, allowContribution, activeSites, now = Date.now,
  retentionMs = 900_000, capacity = 512, frameCapacity = 4096 }) {
  check(typeof scope === "string" && /^[0-9a-f]{64}$/.test(scope) &&
    typeof allowed === "function" && typeof now === "function");
  const limits = { runs: capacity, frames: frameCapacity, spans: 4096 };
  check(integer(retentionMs) && retentionMs > 0 && retentionMs <= day);
  for (const [kind, value] of Object.entries(limits))
    check(integer(value) && value > 0 && value <= capacityLimit[kind]);

  // Reuse the host's exact scope validation and discard any unrelated tags.
  const tags = runScope(input);
  const policy = JSON.stringify([scope, tags, retentionMs, capacity, frameCapacity]);
  const sql = (q, ...params) => storage.sql.exec(q, ...params).toArray();
  const permitted = action => allowed(action, scope, tags) === true;
  const settings = () => sql("SELECT policy, last_at FROM run_config WHERE id=1")[0];
  // Do not let a reader or untrusted writer squat on an uninitialized scope.
  storage.transactionSync(() => {
    sql("CREATE TABLE IF NOT EXISTS run_config(id INTEGER PRIMARY KEY, policy TEXT NOT NULL, last_at INTEGER NOT NULL)");
    const config = settings();
    if (config) {
      check(config.policy === policy);
      return;
    }
    check(permitted("write"));
    sql("INSERT INTO run_config VALUES(1,?,0)", policy);
    sql("CREATE TABLE IF NOT EXISTS run_sample(seq INTEGER PRIMARY KEY, kind TEXT NOT NULL, at INTEGER NOT NULL, data TEXT NOT NULL)");
    sql("CREATE INDEX IF NOT EXISTS run_by_kind ON run_sample(kind,seq)");
    sql("CREATE INDEX IF NOT EXISTS run_by_time ON run_sample(at)");
    sql("CREATE TABLE IF NOT EXISTS run_loss(kind TEXT PRIMARY KEY, dropped INTEGER, overwritten INTEGER, lost_at INTEGER)");
    sql("INSERT OR IGNORE INTO run_loss VALUES ('runs',0,0,NULL),('frames',0,0,NULL),('spans',0,0,NULL)");
  });

  // Windows exclude their lower bound. Never reopen a future window on
  // rollback, even after restarting the actor or deleting the oldest row.
  function clock() {
    const at = now(), config = settings();
    check(integer(at) && at >= config.last_at && config.policy === policy);
    if (at > config.last_at) sql("UPDATE run_config SET last_at=? WHERE id=1", at);
    sql("DELETE FROM run_sample WHERE at<=?", at - retentionMs);
    return at;
  }

  function write(kind, build, weight = 1, grant = () => true) {
    try {
      if (!permitted("write") || !grant()) return false;
      // Upgrade old partitions lazily on the first authorized span.
      if (kind === "spans" && !sql("SELECT 1 FROM run_loss WHERE kind='spans'").length)
        sql("INSERT OR IGNORE INTO run_loss VALUES ('spans',0,0,NULL)");
      const records = build();
      storage.transactionSync(() => {
        check(permitted("write") && grant());
        const at = clock();
        for (const row of records)
          sql("INSERT INTO run_sample(kind,at,data) VALUES(?,?,?)", kind, at, JSON.stringify(row));
        const firstLost = sql("SELECT seq,at FROM run_sample WHERE kind=? ORDER BY seq DESC LIMIT 1 OFFSET ?",
          kind, limits[kind])[0];
        if (firstLost) {
          sql("DELETE FROM run_sample WHERE kind=? AND seq<=?", kind, firstLost.seq);
          sql("UPDATE run_loss SET overwritten=overwritten+changes(),lost_at=? WHERE kind=?", firstLost.at, kind);
        }
      });
      return true;
    } catch {
      // A metering error cannot authorize an effect or relax a budget.
      try {
        if (permitted("write") && grant() && settings().policy === policy)
          sql("UPDATE run_loss SET dropped=dropped+? WHERE kind=?", weight, kind);
      } catch { /* Storage may itself be unavailable. */ }
      return false;
    }
  }
  const observe = (receipt, measurements) => write("runs", () => [runObservation(tags, receipt, measurements)]);
  // Batch animation intervals under a single transaction. Their values
  // retain full precision. Timestamps are server ingestion times.
  const frames = values => write("frames", () => {
    check(Array.isArray(values) && values.length > 0 && values.length <= 256);
    return Array.from(values, runFrame);
  }, Array.isArray(values) && values.length ? values.length : 1);

  // Give each transport only its own write handle, with a host-pinned
  // origin. Never let a browser choose a server or peer identity.
  function writer(origin) {
    const site = stageSource(origin);
    const grant = () => allowed("span", scope, tags, site) === true;
    return input => write("spans", () => [runStage(site, input)], 1, grant);
  }

  function snapshot(action, windowMs = retentionMs, spansOnly = false) {
    check(permitted(action) && integer(windowMs) && windowMs > 0 && windowMs <= retentionMs);
    return storage.transactionSync(() => {
      const through = clock(), since = through - windowMs;
      const samples = kind => sql("SELECT at,data FROM run_sample WHERE kind=? AND at>? ORDER BY seq", kind, since)
        .map(({ at, data }) => Object.freeze({ ...JSON.parse(data), at }));
      const loss = Object.fromEntries(sql("SELECT * FROM run_loss").map(row => [row.kind, row]));
      const truncated = row => row.lost_at !== null && row.lost_at > since;
      if (spansOnly) {
        const spans = samples("spans");
        check(permitted(action));
        return { tags, since, through, spans, truncated: loss.spans ? truncated(loss.spans) : false,
          lifetimeLoss: { droppedSpans: loss.spans?.dropped ?? 0, overwrittenSpans: loss.spans?.overwritten ?? 0 } };
      }
      const result = {
        tags, since, through, receipts: samples("runs"), frames: samples("frames"),
        truncated: { runs: truncated(loss.runs), frames: truncated(loss.frames) },
        lifetimeLoss: { droppedRuns: loss.runs.dropped, droppedFrames: loss.frames.dropped,
          overwrittenRuns: loss.runs.overwritten, overwrittenFrames: loss.frames.overwritten },
      };
      check(permitted(action));
      return result;
    });
  }
  return Object.freeze({
    ...(typeof allowContribution === "function" && {
      contribute: stageContributor({ scope, tags, allowed: allowContribution,
        snapshot: () => snapshot("aggregate", retentionMs, true) }),
    }),
    observe, frames, frame: value => frames([value]), writer,
    spans: windowMs => snapshot("receipts", windowMs, true),
    stages(windowMs, filter) {
      const { spans, ...window } = snapshot("aggregate", windowMs, true);
      const result = stageReport(spans, filter);
      check(permitted("aggregate"));
      return { ...window, ...result };
    },
    views(windowMs, sites) {
      const { spans, ...window } = snapshot("aggregate", windowMs, true);
      const finish = roster => {
        check(activeSites === undefined || Array.isArray(roster));
        const views = stageViews(spans, roster, window.through);
        check(permitted("aggregate"));
        return { ...window, views };
      };
      // Take the complete local snapshot before contacting private actors.
      // No SQLite transaction crosses an await. Only the host can choose a
      // roster, and even an asynchronous reply requires a current grant.
      if (activeSites === undefined) return finish(sites);
      check(sites === undefined && typeof activeSites === "function");
      const roster = activeSites(scope, tags, window.through);
      if (!(roster instanceof Promise)) return finish(roster);
      return roster.then(sites => {
        // An alarm or another request can advance the actor while an
        // authority responds. Do not publish expired or rolled-back data.
        const at = now(), config = settings();
        check(integer(at) && config.policy === policy && at >= config.last_at && at >= window.through &&
          (!spans.length || spans[0].at > at - retentionMs));
        return finish(sites);
      });
    },
    read: windowMs => snapshot("receipts", windowMs),
    report: windowMs => runReport(snapshot("aggregate", windowMs)),
    prune() {
      check(permitted("prune"));
      return storage.transactionSync(() => {
        clock();
        const { at } = sql("SELECT min(at) AS at FROM run_sample")[0];
        return at === null ? null : at + retentionMs;
      });
    },
  });
}
