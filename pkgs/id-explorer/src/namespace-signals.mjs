// #32498. Read-only views of local catalog evidence. The host supplies
// all trust decisions. Neither projection accepts a score or a write.
import { digest } from "../graph/pack.mjs";
import { attenuates, MAX_DELEGATION_DEPTH, permits } from "./meadowcap.mjs";
import { versionRank } from "./graph-names.mjs";
import { decode, verifyActor } from "./namespace-delegates.mjs";
import { verifyControl } from "./namespace-control-signatures.mjs";
import { disputeFreeze } from "./namespace-disputes.mjs";
import { dormantList } from "./namespace-dormancy.mjs";
import { canReadNamespace, RESERVED_NAMESPACES } from "./namespace-policy.mjs";
import { graphRecord, namedGenesis, primaryGenesis, stableId, verifyActionReceipt,
  verifyNamedClaim, verifyPrimaryClaim } from "./namespace-registry.mjs";
import { activeAccount } from "./namespace-state.mjs";

const graphId = value => typeof value === "string" && stableId.test(value);
const instant = value => Number.isSafeInteger(value) && value >= 0;
const byTime = (a, b) => a - b;

function check(ok) {
  if (!ok) throw Object.assign(Error("Invalid namespace evidence"), { code: "broken" });
}

function immutable(value) {
  if (value && typeof value === "object") {
    for (const child of Object.values(value)) immutable(child);
    Object.freeze(value);
  }
  return value;
}

// Some projections are installed lazily. A read never creates a table,
// enrolls a primary, or asks the authority to sign a replacement receipt.
function snapshot(sql, trust, namespace, reader, audit) {
  const tables = new Set(sql("SELECT name FROM sqlite_master WHERE type='table'").map(row => row.name));
  const rows = (table, query) => tables.has(table) ? sql(query, namespace) : [];
  const ceiling = trust.ceiling(reader);
  const operator = canReadNamespace("internal", ceiling) && trust.operator?.(reader) === true &&
    tables.has("namespace_eras") && activeAccount(sql, reader);
  if (audit ? !operator : trust.eligible?.(namespace, reader) !== true) return null;
  const primary = sql("SELECT * FROM primary_namespaces WHERE id=?", namespace)[0];
  const named = rows("namespace_spelling", `SELECT n.*,s.raw,s.normalized AS current,s.skeleton AS visual
    FROM named_namespace_claims n LEFT JOIN namespace_spelling s ON s.id=n.id WHERE n.id=?`)[0];
  const canonical = rows("namespace_canonical", "SELECT * FROM namespace_canonical WHERE id=?")[0];
  const origin = primary ?? named ?? canonical;
  const classification = named?.classification ?? "public";
  if (!origin || !canReadNamespace(classification, ceiling)) return null;
  const freeze = rows("namespace_freeze", "SELECT level FROM namespace_freeze WHERE namespace=?")[0]?.level ?? "none";
  if (!audit && freeze === "full") return null;
  check([primary, named, canonical].filter(Boolean).length === 1 &&
    freeze === (tables.has("namespace_disputes") ? disputeFreeze(sql, namespace) : "none"));
  const home = sql("SELECT home FROM namespace_signer WHERE slot=1")[0]?.home;
  const bytes = new Uint8Array(origin.genesis);
  const claim = canonical ? null : JSON.parse(origin.claim);
  const owner = canonical ? canonical.operator : origin.actor;
  const normalized = primary ? owner : canonical ? canonical.normalized : named.current;
  const name = normalized === null ? null : trust.normalize(named?.raw ?? normalized);
  check(normalized === null || (name?.normalized === normalized && typeof name.skeleton === "string" &&
    name.skeleton.length && (!named || name.skeleton === named.visual)));
  const genesis = primary ? primaryGenesis(home, owner) : canonical ?
    graphRecord({ schema: "id.namespace.genesis/v1", home, creator: owner, reserved: normalized }) :
    namedGenesis(home, owner, JSON.parse(new TextDecoder().decode(bytes)).nonce);
  check(genesis.id === namespace && digest(bytes) === genesis.file.hash);
  if (canonical) check(canonical.home === home && RESERVED_NAMESPACES.includes(normalized));
  else check(graphRecord(claim).id === origin.claim_id && claim.event.actor === owner &&
    claim.event.namespace === namespace && (primary ? claim.event.claimClass === "primary" :
      claim.event.classification === classification));
  // A primary merge also moves each named root. Its single command and
  // appeal live under the primary and have an immutable membership index.
  const controls = tables.has("namespace_controls") ? sql(`SELECT * FROM namespace_controls WHERE namespace=?
    OR id IN (SELECT merge_id FROM namespace_merge_members WHERE namespace=?)
    OR id IN (SELECT a.reversal FROM namespace_merge_appeals a JOIN namespace_merge_members m
      ON a.merge_id=m.merge_id WHERE m.namespace=?) ORDER BY seq`, namespace, namespace, namespace) : [];
  const actions = rows("namespace_actions", "SELECT * FROM namespace_actions WHERE namespace=? ORDER BY seq");
  const moves = rows("namespace_eras", "SELECT * FROM namespace_eras WHERE namespace=? ORDER BY seq");
  const activity = primary ? "primary_namespace_activity" : "named_namespace_activity";
  const sources = rows(activity, `SELECT source FROM ${activity} WHERE namespace=? ORDER BY source`);
  return { namespace, home, owner, normalized, skeleton: name?.skeleton ?? null, claim, classification,
    canonical: !!canonical, primary: !!primary, ceiling, operator, freeze, controls, actions, moves, sources };
}

function evidence(state, operation, id, actor, era, timestamp, authority, effect = operation) {
  return { namespace: state.namespace, id, operation, effect, actor, era, timestamp, authority,
    home: state.home, status: "verified" };
}

async function control(state, row) {
  const signed = JSON.parse(row.signed), receipt = JSON.parse(row.receipt);
  const { event } = signed, stamp = receipt.event;
  const cross = event.namespace !== state.namespace;
  check(graphRecord({ schema: "id.namespace.control-record/v1", signed, receipt }).id === row.id &&
    event.actor === row.actor && event.namespace === row.namespace && event.nonce === row.nonce &&
    (cross ? ["merge", "merge-appeal"].includes(event.operation) && stamp.classification === "public" :
      stamp.classification === state.classification) &&
    graphRecord({ schema: "id.namespace.signed-control/v1", signed }).id === stamp.action &&
    stamp.member === null && stamp.chain === event.era && stamp.timestamp >= event.at &&
    await verifyActionReceipt(receipt, state.home));
  const key = await crypto.subtle.importKey("raw",
    Uint8Array.from(stamp.key.match(/../g), pair => parseInt(pair, 16)), "Ed25519", false, ["verify"]);
  check(await verifyControl(key, signed));
  return { event, cross, timestamp: stamp.timestamp, id: row.id };
}

const reasons = new Map([["accept", "transfer"], ["merge", "merge"], ["merge-appeal", "merge-appeal"],
  ["activate", "succession"], ["approve-claim", "reclaim"]]);

function boundaries(state, commands, journal) {
  const { claim, namespace, owner, moves } = state;
  const initial = claim ? graphRecord(claim).id : namespace;
  const eras = [{ era: initial, owner, started: claim?.event.timestamp ?? null,
    reason: claim ? "claim" : "server-canonical", ended: null }];
  const annotations = [], freezes = new Map();
  if (claim) journal.push(evidence(state, "claim", initial, owner, initial, claim.event.timestamp, claim.event.authority));
  for (const { event, cross, timestamp, id } of commands) {
    const { operation, data, actor } = event;
    const current = eras.at(-1);
    check(cross || event.era === current.era);
    let reason = reasons.get(operation), effect = operation;
    if (operation === "screen" && data.accepted) {
      freezes.set(data.caseId, "control");
      effect = "freeze";
    } else if (operation === "emergency") {
      freezes.set(data.caseId, data.full ? "full" : "control");
      effect = "freeze";
    } else if (operation === "decide") {
      freezes.delete(data.caseId);
      effect = "decision";
      for (const remedy of data.remedies) {
        if (remedy.kind === "transfer") reason = "forced";
        if (remedy.kind === "annotate") annotations.push(remedy.text);
      }
    }
    const item = evidence(state, operation, id, actor, current.era, timestamp, event.era, effect);
    const previous = data.offer ?? data.designation ?? data.merge ?? data.request ?? data.caseId ?? data.detection;
    if (graphId(previous)) item.previous = previous;
    if (reason) {
      const next = moves[eras.length - 1];
      check(next && next.reason === reason && next.prior === current.owner && next.owner !== current.owner &&
        next.era === graphRecord({ schema: "id.namespace.era/v1", namespace, command: id, prior: current.era }).id &&
        instant(next.started) && next.started >= timestamp && next.started >= current.started);
      current.ended = next.started;
      item.nextEra = next.era;
      item.transition = reason;
      eras.push({ era: next.era, owner: next.owner, started: next.started, reason, ended: null });
    }
    journal.push(item);
  }
  const freeze = [...freezes.values()].includes("full") ? "full" : freezes.size ? "control" : "none";
  check(freeze === state.freeze && eras.length === moves.length + 1);
  return { eras, annotations };
}

async function action(state, row, eras) {
  const record = decode(row), { event, signed, receipt, chain } = record;
  const era = eras.get(event.era), stamp = receipt.event;
  check(era && event.owner === era.owner && stamp.classification === state.classification &&
    (era.started === null || stamp.timestamp >= era.started) && (era.ended === null || stamp.timestamp <= era.ended) &&
    event.grant === (chain.at(-1) ?? null) && (event.grant !== null ||
      (era.owner.startsWith("group:") ? graphId(stamp.member) : stamp.member === null && event.actor === era.owner)) &&
    (!state.canonical || (event.operation === "publish" && event.grant === null && event.actor === state.owner)) &&
    stamp.timestamp >= event.at && await verifyActionReceipt(receipt, state.home));
  await verifyActor(stamp.key, signed);
  return record;
}

// Keep cryptographic work in bounded batches, preserving catalog order.
async function verified(rows, verify) {
  const result = [];
  for (let i = 0; i < rows.length; i += 16) result.push(...await Promise.all(rows.slice(i, i + 16).map(verify)));
  return result;
}

async function verify(state) {
  const journal = [];
  if (state.claim) check(await (state.primary ? verifyPrimaryClaim : verifyNamedClaim)(state.claim, state.home));
  const commands = await verified(state.controls, row => control(state, row));
  const { eras, annotations } = boundaries(state, commands, journal);
  const byEra = new Map(eras.map(item => [item.era, item]));
  const actions = await verified(state.actions, row => action(state, row, byEra));
  const grants = new Map();
  for (const { event, id, chain } of actions) {
    if (event.grant !== null) {
      const parent = grants.get(event.grant);
      check(parent && parent.event.era === event.era && parent.event.area.recipient === event.actor &&
        chain.length === parent.chain.length + 1 && parent.chain.every((key, i) => chain[i] === key));
    }
    if (event.operation === "grant") grants.set(id, { event, chain });
    if (event.operation === "revoke") check(grants.delete(event.target));
  }
  return { journal, annotations, eras, actions };
}

function similarity(sql, trust, state, reader, tables) {
  const { skeleton, normalized, namespace, ceiling } = state;
  const result = { sameSpelling: 0, lookalikes: 0 };
  if (!skeleton) return result;
  const seen = new Set([namespace]);
  function count(id, key, classification) {
    if (seen.has(id) || !canReadNamespace(classification, ceiling) ||
      (tables.has("namespace_freeze") && sql("SELECT level FROM namespace_freeze WHERE namespace=?", id)[0]?.level === "full") ||
      trust.eligible?.(id, reader) !== true || trust.normalize(key).skeleton !== skeleton) return;
    seen.add(id);
    if (key === normalized) result.sameSpelling++;
    else result.lookalikes++;
  }
  if (tables.has("namespace_spelling")) {
    for (const row of sql(`SELECT s.id,s.normalized,n.classification FROM namespace_spelling s
      JOIN named_namespace_claims n ON n.id=s.id WHERE s.skeleton=?`, skeleton))
      count(row.id, row.normalized, row.classification);
  }
  if (tables.has("active_primary_namespaces")) {
    for (const row of sql(`SELECT p.id,p.actor FROM primary_namespaces p JOIN active_primary_namespaces a
      ON p.id=a.namespace WHERE a.skeleton=?`, skeleton)) count(row.id, row.actor, "public");
  }
  if (tables.has("namespace_canonical")) {
    for (const row of sql("SELECT id,normalized FROM namespace_canonical")) count(row.id, row.normalized, "public");
  }
  return result;
}

function dormant(sql, trust, state, tables, now) {
  if (!state.operator) return null;
  if (!tables.has("namespace_dormancy")) return false;
  const row = sql("SELECT seq FROM namespace_dormancy WHERE namespace=? ORDER BY seq DESC LIMIT 1", state.namespace)[0];
  return !!row && dormantList(sql, state.ceiling, true, trust, now, { after: row.seq - 1, limit: 1 })
    .some(item => item.namespace === state.namespace);
}

function inspect(sql, trust, state, verified, reader, audit, asOf) {
  const { eras, actions, journal, annotations } = verified;
  const { namespace, home, classification, canonical, normalized, skeleton, freeze } = state;
  const byEra = new Map(eras.map(({ owner, ...item }) => [item.era, { ...item, editTimes: [], activity: [] }]));
  const seen = new Set(), paths = new Set();
  const revisions = new Map();
  let firstPublished = null, reverts = 0;
  for (const { event, id, receipt } of actions) {
    const { actor, operation, grant, era, target, path } = event;
    const { timestamp, member } = receipt.event;
    const item = evidence(state, operation, id, actor, era, timestamp, grant ?? member ?? era);
    if (receipt.event.underDispute) item.underDispute = true;
    if (operation === "revoke") item.previous = target;
    if (operation === "publish") {
      if (canonical) item.effect = paths.has(path) ? "canonical-repoint" : "canonical-binding";
      paths.add(path);
      seen.add(id);
      const visible = trust.exists(target, classification) === true;
      if (!audit && era === eras.at(-1).era) {
        // Catalog order breaks timestamp ties. Only a return to an earlier
        // target of the same path and resolver version counts as a revert.
        const key = JSON.stringify([path, versionRank(event.version)]);
        if (!visible) revisions.delete(key);
        else {
          const revision = revisions.get(key) ?? { targets: new Set() };
          if (revision.last !== target && revision.targets.has(target)) reverts++;
          revision.targets.add(target);
          revision.last = target;
          revisions.set(key, revision);
        }
      }
      if (visible) {
        const current = byEra.get(era);
        current.editTimes.push(timestamp);
        current.activity.push(timestamp);
        if (firstPublished === null || timestamp < firstPublished) firstPublished = timestamp;
        item.target = target;
      } else item.status = "withheld";
    }
    journal.push(item);
  }
  check(journal.every(item => instant(item.timestamp) && item.timestamp <= asOf));
  if (audit) return journal.sort((a, b) => a.timestamp - b.timestamp);
  // A bare legacy source ID carries no timestamp or era. Count it only
  // with an independent scoped attestation from the trusted activity host.
  for (const { source } of state.sources) {
    if (seen.has(source) || !graphId(source)) continue;
    const stamp = trust.activity?.(source, namespace);
    const scope = byEra.get(stamp?.era);
    if (!scope || stamp.source !== source || stamp.namespace !== namespace ||
        stamp.classification !== classification || !instant(stamp.timestamp) ||
        stamp.timestamp < scope.started || stamp.timestamp > (scope.ended ?? asOf)) continue;
    scope.activity.push(stamp.timestamp);
  }
  const history = [...byEra.values()];
  for (const item of history) {
    item.editTimes.sort(byTime);
    item.activity.sort(byTime);
    item.edits = item.editTimes.length;
  }
  const current = history.at(-1);
  const claimClass = canonical ? "reserved" : state.primary ? "primary" :
    history.length === 1 ? state.claim.event.claimClass : "standard";
  const tables = new Set(sql("SELECT name FROM sqlite_master WHERE type='table'").map(row => row.name));
  // Match MirrorSignals: count Unicode scalars in the normalized spelling.
  return { namespace, home, normalized: state.primary ? null : normalized,
    nameLength: normalized === null ? 0 : [...normalized].length,
    classification, claimClass, verified: claimClass === "verified",
    canonical, era: current.era, eras: history, firstPublished, ageMs: firstPublished === null ? null : asOf - firstPublished,
    edits: current.edits, reverts, editTimes: current.editTimes, latestEdit: current.editTimes.at(-1) ?? null,
    activity: current.activity, freeze, annotations, dormant: dormant(sql, trust, state, tables, asOf),
    lapsed: false, revoked: normalized === null, skeleton: state.primary ? null : skeleton,
    similarity: similarity(sql, trust, state, reader, tables), asOf };
}

// Keep verified current ownership off the serializable signal projection.
// A copied object or proof prepared for another reader cannot stand in.
const owners = new WeakMap();
export function matchesSignalOwner(authority, facts, reader, owner) {
  const proof = owners.get(facts);
  return proof !== undefined && proof.authority === authority && proof.reader === reader && proof.owner === owner;
}

// Only a verified publication and its own verified ancestry may contribute
// delegation weight. These reader-scoped observations cannot authorize a
// write. Revocation affects the live credit, never the historical binding.
export function matchesSignalDelegate(authority, facts, reader, scope, actor, trust) {
  const proof = owners.get(facts);
  if (!proof || proof.authority !== authority || proof.reader !== reader ||
      scope.namespace !== facts.namespace || scope.home !== facts.home ||
      scope.era !== facts.era || scope.bindingEra !== facts.era || actor === proof.owner) return false;
  const { sql } = authority, now = Date.now();
  let child = proof.delegations.get(scope.binding);
  if (!child || child.event.operation !== "publish" || child.event.actor !== actor ||
      child.event.path !== scope.path || child.event.target !== scope.target) return false;
  const current = row => activeAccount(sql, row.event.actor) &&
    trust.key?.(row.event.actor) === row.key && canReadNamespace(facts.classification, trust.ceiling(row.event.actor));
  if (!current(child)) return false;
  // Verification already established an ordered, acyclic grant chain.
  let depth = 0;
  while (child.event.grant !== null) {
    if (++depth > MAX_DELEGATION_DEPTH + 1) return false;
    const id = child.event.grant, parent = proof.delegations.get(id);
    if (!parent || parent.event.operation !== "grant" || !current(parent) ||
        !sql(`SELECT 1 FROM namespace_actions WHERE id=? AND namespace=? AND
          NOT EXISTS(SELECT 1 FROM namespace_actions WHERE revoked=?)`, id, scope.namespace, id)[0]) return false;
    const { area } = parent.event;
    if (parent.timestamp > child.event.at || area.start > child.event.at) return false;
    const action = { namespace: scope.namespace, at: now, recipient: child.event.actor };
    if (child.event.operation === "publish") {
      // The index may use an alias. It cannot extend the signed prefix.
      if (![scope.path, scope.name].every(path => permits(area, { ...action, path, operation: "publish" }))) return false;
    } else if (!attenuates(area, child.event.area) ||
        !permits(area, { ...action, path: child.event.area.prefix, operation: "manage-delegates" })) return false;
    child = parent;
  }
  return child.event.actor === proof.owner;
}

export class NamespaceSignals {
  #authority;
  #trust;

  constructor(authority, trust) {
    check(typeof trust.normalize === "function" && typeof trust.ceiling === "function" && typeof trust.exists === "function");
    this.#authority = authority;
    this.#trust = trust;
  }

  async #view(namespace, reader, audit) {
    if (!graphId(namespace)) return null;
    const { sql, atomic } = this.#authority, trust = this.#trust;
    const capture = () => snapshot(sql, trust, namespace, reader, audit);
    const before = atomic(capture);
    if (!before) return null;
    const proof = await verify(before);
    return atomic(() => {
      // An in-flight transfer, new edit, changed ceiling or freeze must
      // not pair a verified old proof with the new authority's state.
      if (JSON.stringify(capture()) !== JSON.stringify(before)) return null;
      const facts = immutable(inspect(sql, trust, before, proof, reader, audit, Date.now()));
      if (!audit && !before.canonical) {
        const delegations = new Map();
        for (const { id, event, receipt } of proof.actions) {
          if (event.era === facts.era && (event.operation === "grant" ||
              (event.operation === "publish" && event.grant !== null)))
            delegations.set(id, { event, key: receipt.event.key, timestamp: receipt.event.timestamp });
        }
        owners.set(facts, { authority: this.#authority, reader, owner: proof.eras.at(-1).owner, delegations });
      }
      return facts;
    });
  }

  read(namespace, reader) {
    return this.#view(namespace, reader, false);
  }

  async provenance(namespace, reader, { after = 0, limit = 50 } = {}) {
    check(instant(after) && Number.isSafeInteger(limit) && limit > 0 && limit <= 100);
    const journal = await this.#view(namespace, reader, true);
    if (!journal) return null;
    const items = journal.slice(after, after + limit);
    return immutable({ items, next: after + items.length < journal.length ? after + items.length : null });
  }
}
