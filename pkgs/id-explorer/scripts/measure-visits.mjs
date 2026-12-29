// Launchpad first-visit and projection cost as lifetime visitors pass the
// 100,000-record cap (#29589).
// node scripts/measure-visits.mjs [visitors=1000000] [titles=4]
// Fills the catalog to its cap with closed records, then admits new accounts
// one at a time, so every 32nd visit recycles records and retires their keys.
// Prints p50/p99 of the first and last 5,000 first visits, an uncached
// projection at both ends, 5,000 returning visits whose keys were retired,
// the retired-key count and the stored bytes per lifetime visitor.
import { Catalog } from "../src/catalog.mjs";
import { catalogDb } from "../test/catalog-db.mjs";

const visitors = Number(process.argv[2] || 1_000_000);
const titleCount = Number(process.argv[3] || 4);
const CAP = 100_000;
const titles = Array.from({ length: titleCount }, (_, i) => ({ id: `app-${i}`, namespace: "id", name: `App ${i}`, shards: 1 }));
const actor = i => ({ id: "u-" + i.toString(16).padStart(64, "0") });
const db = catalogDb();
const c = new Catalog(db.sql, titles);
const count = q => db.sql.exec(q).toArray()[0].n;
db.transactionSync(() => db.sql.exec(`WITH RECURSIVE rows(n) AS (SELECT 0 UNION ALL SELECT n+1 FROM rows WHERE n<${CAP - 1})
  INSERT INTO visits(id,actor,shard,seen) SELECT 'app-' || (n % ${titleCount}),printf('u-%064x',n + 1000000000),1,NULL FROM rows`));
// Ten visits a second: a lease lasts 90 s, so about 900 leases are live at
// once and older records can be recycled, as on a busy day.
const STEP_MS = 100;
let now = 1_000;
const visit = (i, session = "burst-session") => {
  const { id } = actor(i);
  const title = titles[i % titleCount].id;
  const start = performance.now();
  const result = db.transactionSync(() => c.write(actor(i), { op: "ping", id: title, shard: 1, owner: id, lease: { session, started: now, revision: 1 } }, now));
  const ms = performance.now() - start;
  if (!result?.applied) throw Error(`visit ${i} was not applied`);
  return ms;
};
const project = () => {
  const start = performance.now();
  JSON.parse(c.responseBody(actor(0), 100, now));
  return performance.now() - start;
};
const quantile = (xs, q) => [...xs].sort((a, b) => a - b)[Math.min(xs.length - 1, Math.floor(xs.length * q))];
const summary = xs => ({ p50Ms: +quantile(xs, 0.5).toFixed(4), p99Ms: +quantile(xs, 0.99).toFixed(4) });
const window = Math.min(5000, Math.floor(visitors / 4));
const first = [], last = [];
visit(1); // invalidate the projection cache once before measuring it
const projectionFirstMs = project();
const started = performance.now();
for (let i = 2; i < visitors + 2; i++) {
  now += STEP_MS;
  const ms = visit(i);
  if (i - 2 < window) first.push(ms);
  else if (i >= visitors + 2 - window) last.push(ms);
}
const fillSeconds = (performance.now() - started) / 1000;
visit(visitors + 2);
const projectionLastMs = project();
const users = () => JSON.parse(c.responseBody(actor(0), 100, now)).listings.reduce((n, row) => n + row.users, 0);
const usersBefore = users();
// The newest retired keys belong to the accounts recycled last.
const retiredActors = db.sql.exec(`SELECT actor FROM visit_retired ORDER BY seq DESC LIMIT ${window}`).toArray().map(r => r.actor);
const returning = retiredActors.map(id => {
  now += STEP_MS;
  const i = parseInt(id.slice(2), 16);
  // A new tab opens a new session; the old session's row is still in visit_order.
  return visit(i, "return-session");
});
const usersAfter = users();
const pragma = name => db.sql.exec(`PRAGMA ${name}`).toArray()[0][name];
const bytes = pragma("page_count") * pragma("page_size");
const lifetime = CAP + visitors + 1;
console.log(JSON.stringify({
  visitors, titles: titleCount, lifetimeVisitors: lifetime,
  firstVisitFirst: summary(first), firstVisitLast: summary(last),
  returningVisit: summary(returning), returningAddedUsers: usersAfter - usersBefore,
  projectionFirstMs: +projectionFirstMs.toFixed(3), projectionLastMs: +projectionLastMs.toFixed(3),
  fillSeconds: +fillSeconds.toFixed(1),
  visitRecords: count("SELECT count(*) AS n FROM visits"), retiredKeys: count("SELECT count(*) AS n FROM visit_retired"),
  bytesPerLifetimeVisitor: +(bytes / lifetime).toFixed(1), mib: +(bytes / 2 ** 20).toFixed(1),
}));
