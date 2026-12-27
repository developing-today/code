// Private #32495 catalog operations. Claim rate and standing are
// independent. Neither operation counts the namespaces an account owns.
import { validPersonID } from "./linked-ids.mjs";
import { stableId } from "./namespace-registry.mjs";

const instant = n => Number.isSafeInteger(n) && n >= 0 && !Object.is(n, -0);
const graphId = value => typeof value === "string" && stableId.test(value);
const positive = new Set(["age", "activity", "verification", "good-use"]);

function check(ok, code = "standing") {
  if (!ok) throw Object.assign(Error("Namespace " + code + " refused"), { code });
}

function fields(value, keys, optional = false) {
  const code = optional ? "rate-policy" : "standing";
  check(value && typeof value === "object" && [Object.prototype, null].includes(Object.getPrototypeOf(value)), code);
  const actual = Reflect.ownKeys(value);
  check(optional || actual.length === keys.length, code);
  const row = {};
  for (const key of actual) {
    check(keys.includes(key), code);
    const field = Object.getOwnPropertyDescriptor(value, key);
    check(field?.enumerable && Object.hasOwn(field, "value") && field.value !== undefined, code);
    row[key] = field.value;
  }
  return row;
}

export function initializeStanding(sql) {
  // Retain commit times so a longer server window can include earlier
  // successes. The covering index keeps each check bounded by the limit.
  sql("CREATE TABLE IF NOT EXISTS namespace_claim_charges(actor TEXT NOT NULL, charged INTEGER NOT NULL)");
  sql("CREATE INDEX IF NOT EXISTS namespace_claim_recent ON namespace_claim_charges(actor,charged)");
  sql(`CREATE TABLE IF NOT EXISTS namespace_standing(
    seq INTEGER PRIMARY KEY, command TEXT UNIQUE NOT NULL, operator TEXT NOT NULL,
    account TEXT NOT NULL REFERENCES primary_namespaces(actor), namespace TEXT NOT NULL,
    era TEXT NOT NULL, fact TEXT NOT NULL, evidence TEXT NOT NULL, delta INTEGER NOT NULL,
    at INTEGER NOT NULL, recorded INTEGER NOT NULL, UNIQUE(account,evidence),
    CHECK((fact='lost-dispute' AND delta=-1) OR
      (fact IN ('age','activity','verification','good-use') AND delta=1)))`);
  sql("CREATE INDEX IF NOT EXISTS namespace_standing_latest ON namespace_standing(account,seq)");
  for (const op of ["UPDATE", "DELETE"]) sql(`CREATE TRIGGER IF NOT EXISTS preserve_standing_${op}
    BEFORE ${op} ON namespace_standing BEGIN SELECT RAISE(ABORT,'immutable standing fact'); END`);
}

// Invoke in the same synchronous write transaction as a NEW named claim,
// after all eligibility and replay checks. A later failure rolls this back.
// The sliding interval is (now - windowMs, now], including equal timestamps.
export function chargeClaim(sql, actor, now, policy = {}) {
  const { limit = 64, windowMs = 60_000 } = fields(policy, ["limit", "windowMs"], true);
  check(validPersonID(actor) && instant(now) && instant(limit) && limit > 0 &&
    instant(windowMs) && windowMs > 0, "rate-policy");
  const { n, last } = sql(`SELECT count(*) AS n, max(charged) AS last FROM (
    SELECT charged FROM namespace_claim_charges WHERE actor=? AND charged>?
    ORDER BY charged DESC LIMIT ?)`, actor, now - windowMs, limit)[0];
  check(n < limit && (last === null || last <= now), "rate-limit");
  sql("INSERT INTO namespace_claim_charges(actor,charged) VALUES(?,?)", actor, now);
}

// The signed +/- direction describes a fact. It is never accumulated into
// a score, a permission or an account quota. The catalog controls the
// operator identity, the current era and the source of verified evidence.
export function applyStanding(ctx) {
  const { sql, id, event, now, root, operator, trust } = ctx;
  const { actor, namespace, era, operation, at } = event;
  check(operation === "standing" && operator === true && validPersonID(actor) &&
    graphId(id) && graphId(namespace) && graphId(era) && namespace === root.namespace &&
    era === root.era && instant(at) && instant(now) && at <= now);
  const { account, fact, evidence, delta } = fields(event.data, ["account", "fact", "evidence", "delta"]);
  const lost = fact === "lost-dispute";
  check(validPersonID(account) && graphId(evidence) && (lost || positive.has(fact)) && delta === (lost ? -1 : 1));
  check(root.owner === account || (lost && ctx.priorOwner(account) === true));
  check(trust.standingEvidence?.(account, fact, evidence, namespace, era, at) === true);
  const last = sql("SELECT at,recorded FROM namespace_standing WHERE account=? ORDER BY seq DESC LIMIT 1", account)[0];
  check(!last || (last.at <= at && last.recorded <= now));
  check(sql(`INSERT INTO namespace_standing(command,operator,account,namespace,era,fact,evidence,delta,at,recorded)
    VALUES(?,?,?,?,?,?,?,?,?,?) ON CONFLICT(account,evidence) DO NOTHING RETURNING command`,
  id, actor, account, namespace, era, fact, evidence, delta, at, now).length === 1);
  return { account, fact, evidence, delta };
}
