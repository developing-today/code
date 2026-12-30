// #32530, #32497. These are historical statements from another home.
// Nothing reads this journal when deciding, ranking or serving locally.
import { federationSnapshot } from "./namespace-global.mjs";
import { graphRecord, stableId, verifyActionReceipt } from "./namespace-registry.mjs";
import { transparency } from "./takedown-transparency.mjs";

const schema = "id.takedown.notice/v1";
const graph = value => typeof value === "string" && stableId.test(value);
const key = value => typeof value === "string" && /^[a-f0-9]{64}$/.test(value);
const channel = home => graphRecord({ schema: "id.takedown.peer/v1", home }).id;
const outcomes = ["confirmed", "restored", "temporary-lift", "temporary-lift-denied"];

function check(ok) {
  if (!ok) throw Error("takedown-intake-refused");
}

function home(sql) {
  const local = sql("SELECT home FROM namespace_signer WHERE slot=1")[0]?.home;
  check(key(local));
  return local;
}

export function initializePeerNotices(sql) {
  sql(`CREATE TABLE IF NOT EXISTS takedown_peer_notices(
    seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL, home TEXT NOT NULL, provenance TEXT NOT NULL,
    packet TEXT NOT NULL, UNIQUE(home,provenance))`);
  for (const op of ["UPDATE", "DELETE"]) sql(`CREATE TRIGGER IF NOT EXISTS preserve_peer_notices_${op}
    BEFORE ${op} ON takedown_peer_notices BEGIN SELECT RAISE(ABORT,'immutable peer notice'); END`);
}

function validate(row) {
  check(row && Object.keys(row).join() ===
    "schema,home,caseId,provenance,original,at,scope,hash,namespace,action,rationale,status");
  check(row.schema === schema && key(row.home) && graph(row.caseId) && graph(row.provenance) &&
    Number.isSafeInteger(row.at) && row.at >= 0 && row.at <= Date.now() && graph(row.hash));
  check(["object", "binding", "name", "namespace-resolution"].includes(row.scope) &&
    (row.scope === "object" ? row.namespace === null : graph(row.namespace)) &&
    (row.scope !== "namespace-resolution" || row.namespace === row.hash));
  check(outcomes.includes(row.action) ? graph(row.original) && row.original !== row.provenance :
    row.original === null && ["suspended", "grant", "clear", "annotated"].includes(row.action));
  check(["impersonation", "misattribution", "fraud-deception", "abusive-content",
    "not-substantiated", "other-with-note"].includes(row.rationale));
  check(row.action === "restored" ? ["reversed-on-counter", "reversed-on-appeal"].includes(row.status) :
    row.status === "stands");
  return row;
}

// Reuse the public projection. A hidden source must never fall through
// to the next public record, even when both belong to the same case.
function project(sql, trust, provenance) {
  const source = sql(`SELECT case_id AS caseId,
    (SELECT event FROM takedown_log WHERE case_id=l.case_id AND seq<l.seq ORDER BY seq DESC LIMIT 1) AS prior
    FROM takedown_log l WHERE event=?`, provenance)[0];
  check(source);
  const { caseId, prior } = source;
  const row = transparency(sql, trust, { caseId, after: prior, limit: 1 }).cases[0]?.entries[0];
  check(row?.provenance === provenance);
  const { at, scope, hash, namespace = null, action, rationale, status, original = null } = row;
  return validate({ schema, home: home(sql), caseId, provenance, original, at, scope, hash, namespace, action, rationale, status });
}

async function verify({ notice, attestation }) {
  validate(notice);
  const id = graphRecord(notice).id;
  const stamp = attestation?.event;
  check(stamp?.key === notice.home && stamp.action === id && stamp.chain === channel(notice.home) &&
    stamp.member === null && stamp.classification === "public" && stamp.underDispute === undefined &&
    stamp.timestamp >= notice.at && stamp.timestamp <= Date.now() && await verifyActionReceipt(attestation, notice.home));
  return id;
}

export async function issuePeerNotice(authority, trust, provenance, authorize) {
  check(graph(provenance));
  const read = () => authority.atomic(() => {
    authorize();
    return project(authority.sql, trust, provenance);
  });
  const notice = read();
  const attestation = await authority.attestAction(graphRecord(notice).id, channel(notice.home),
    null, "public", notice.home, Date.now());
  const packet = { notice, attestation };
  await verify(packet);
  check(JSON.stringify(read()) === JSON.stringify(notice));
  return packet;
}

export async function retainPeerNotice(authority, trust, input, current = () => true) {
  let packet;
  try { packet = federationSnapshot(input); } catch { check(false); }
  check(packet && Object.keys(packet).join() === "notice,attestation");
  const { sql, atomic } = authority;
  const { home: origin, provenance } = validate(packet.notice);
  const allowed = () => home(sql) !== origin && trust.takedownPeer?.(origin) === true && current() === true;
  check(allowed());
  const id = await verify(packet);
  return atomic(() => {
    check(allowed());
    const prior = sql("SELECT id FROM takedown_peer_notices WHERE home=? AND provenance=?", origin, provenance)[0];
    if (prior) check(prior.id === id);
    else sql("INSERT INTO takedown_peer_notices(id,home,provenance,packet) VALUES(?,?,?,?)",
      id, origin, provenance, JSON.stringify(packet));
    return { id };
  });
}

export function peerNotices(sql, trust, { after = 0, limit = 16 } = {}) {
  check(Number.isSafeInteger(after) && after >= 0 && Number.isInteger(limit) && limit > 0 && limit <= 32);
  const local = home(sql), result = [];
  while (result.length < limit) {
    const rows = sql("SELECT * FROM takedown_peer_notices WHERE seq>? ORDER BY seq LIMIT 32", after);
    if (!rows.length) break;
    for (const { seq, home, packet, id, provenance } of rows) {
      after = seq;
      if (home === local || trust.takedownPeer?.(home) !== true) continue;
      const notice = validate(JSON.parse(packet).notice);
      check(notice.home === home && notice.provenance === provenance && graphRecord(notice).id === id);
      result.push({ seq, id, ...notice });
      if (result.length === limit) break;
    }
  }
  return result;
}
