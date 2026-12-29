// #32464. The private catalog records asserted relationships, never
// similarity or inferred ancestry. Each revision has its own exact bytes.
import { descriptor, digest, MAX_PACK } from "../graph/pack.mjs";
import { splitName, versionRank } from "./graph-names.mjs";
import { prepareControl, snapshotControl, verifyControl } from "./namespace-control-signatures.mjs";
import { canReadNamespace } from "./namespace-policy.mjs";
import { TakedownPolicy } from "./takedown-policy.mjs";
import { graphRecord, stableId, verifyActionReceipt } from "./namespace-registry.mjs";
import { activeAccount, catalogRoot, initializeControl } from "./namespace-state.mjs";

const graphId = value => typeof value === "string" && stableId.test(value);
const hex = value => typeof value === "string" && /^[0-9a-f]{64}$/.test(value);
const actionId = signed => graphRecord({ schema: "id.graph.signed-fork/v1", signed }).id;
const chainId = evidence => graphRecord({ schema: "id.graph.fork-evidence/v1", evidence }).id;
const recordId = (signed, receipt, evidence) =>
  graphRecord({ schema: "id.graph.fork-record/v1", signed, receipt, evidence }).id;
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const suspended = marks => marks?.some(mark => mark.state === "suspended");
const block = 512 * 1024;

function check(ok, code = "fork") {
  if (!ok) throw Object.assign(Error("Graph relationship refused"), { code });
}

function exact(data, ...keys) {
  check(data && typeof data === "object" && !Array.isArray(data) && Reflect.ownKeys(data).length === keys.length &&
    keys.every(key => Object.hasOwn(data, key)));
}

function inputs({ operation, data }) {
  const { target, parents, base, classification, nominated } = data;
  check(graphId(target) && canReadNamespace(classification, "sensitive"));
  if (operation === "related") {
    exact(data, "classification", "source", "target");
    check(graphId(data.source) && data.source !== target);
    return [data.source, target];
  }
  const merge = operation === "merge";
  exact(data, "base", "classification", "nominated", "parents", "target", ...(merge ? ["proof", "resolutions"] : []));
  check(typeof nominated === "boolean" && (!nominated || classification === "public") && graphId(base) &&
    Array.isArray(parents) && parents.every(graphId) && !parents.includes(target) && base !== target);
  if (merge) {
    check(parents.length === 2 && parents[0] !== parents[1] && !parents.includes(base) &&
      graphId(data.proof) && Array.isArray(data.resolutions));
    return [base, ...parents];
  }
  check(["fork", "update"].includes(operation) && parents.length === 1 && parents[0] === base);
  return [base];
}

function content(id, value) {
  check(value?.file?.kind === "file" && value.bytes instanceof Uint8Array && value.bytes.length <= MAX_PACK);
  const file = structuredClone(value.file), bytes = Uint8Array.from(value.bytes);
  check(descriptor(file) === id && file.size === bytes.length && digest(bytes) === file.hash, "bytes");
  return { id, file, bytes };
}

// Validate an Explorer publication before handing its exact command to
// the owner's signer. The ordinary commit still verifies it independently.
export function prepareForkPublication({ actor, namespace, era }, input) {
  exact(input, "operation", "data", "output");
  const { operation, data, output } = input;
  check(["fork", "update", "merge"].includes(operation));
  const ids = inputs(input);
  exact(output, "id", "file", "bytes");
  check(output.id === data.target);
  const event = prepareControl({ schema: "id.namespace.control/v1", actor, namespace, era,
    operation, data, at: Date.now(), nonce: crypto.randomUUID() });
  return { ids, event, output: content(data.target, output) };
}

async function actorProof(signed, key) {
  check(hex(key));
  const publicKey = await crypto.subtle.importKey("raw", Uint8Array.from(key.match(/../g), byte => parseInt(byte, 16)),
    "Ed25519", false, ["verify"]);
  check(await verifyControl(publicKey, signed));
}

function validate(record, home) {
  exact(record, "id", "signed", "receipt", "evidence");
  const { id, signed, receipt, evidence } = record, stamp = receipt.event;
  const { event } = snapshotControl(signed);
  const ids = inputs(event);
  exact(evidence, "authorization", "inputs", "document");
  check(graphId(evidence.authorization) && (evidence.document === null || graphId(evidence.document)) &&
    Array.isArray(evidence.inputs) && evidence.inputs.length === ids.length &&
    ids.every((input, i) => evidence.inputs[i].id === input && graphId(evidence.inputs[i].proof)));
  check(recordId(signed, receipt, evidence) === id && stamp.home === home &&
    stamp.action === actionId(signed) && stamp.chain === chainId(evidence) && stamp.member === null &&
    stamp.classification === event.data.classification && stamp.timestamp >= event.at);
  return event;
}

export async function verifyFork(record, home) {
  try {
    const copy = structuredClone(record);
    validate(copy, home);
    await actorProof(copy.signed, copy.receipt.event.key);
    return await verifyActionReceipt(copy.receipt, home) && same(copy, record);
  } catch { return false; }
}

function initialize(sql) {
  initializeControl(sql);
  sql(`CREATE TABLE IF NOT EXISTS graph_forks(
    seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL, actor TEXT NOT NULL, nonce TEXT NOT NULL,
    target TEXT NOT NULL, operation TEXT NOT NULL, record TEXT NOT NULL, file TEXT, UNIQUE(actor,nonce))`);
  sql("CREATE UNIQUE INDEX IF NOT EXISTS fork_revision ON graph_forks(target) WHERE operation!='related'");
  sql(`CREATE TABLE IF NOT EXISTS graph_fork_edges(
    source TEXT NOT NULL, id TEXT NOT NULL REFERENCES graph_forks(id), PRIMARY KEY(source,id))`);
  sql(`CREATE TABLE IF NOT EXISTS graph_fork_bytes(
    target TEXT NOT NULL, start INTEGER NOT NULL, bytes BLOB NOT NULL, PRIMARY KEY(target,start))`);
  for (const table of ["graph_forks", "graph_fork_edges", "graph_fork_bytes"])
    for (const op of ["UPDATE", "DELETE"]) sql(`CREATE TRIGGER IF NOT EXISTS keep_${table}_${op}
      BEFORE ${op} ON ${table} BEGIN SELECT RAISE(ABORT,'immutable graph fork'); END`);
}

export class GraphForks {
  #authority;
  #trust;
  #takedowns;

  constructor(authority, trust) {
    this.#authority = authority;
    this.#trust = trust;
    this.#takedowns = new TakedownPolicy(authority);
    initialize(authority.sql);
  }

  #home() {
    const home = this.#authority.sql("SELECT home FROM namespace_signer WHERE slot=1")[0]?.home;
    check(hex(home));
    return home;
  }

  #record(row, reader) {
    const record = JSON.parse(row.record), event = validate(record, this.#home());
    check(record.id === row.id && event.operation === row.operation && event.actor === row.actor &&
      event.nonce === row.nonce && event.data.target === row.target);
    const root = catalogRoot(this.#authority.sql, event.namespace);
    if (!root || root.freeze === "full" || !canReadNamespace(event.data.classification, this.#trust.ceiling(reader)) ||
        ![event.data.target, ...inputs(event)].every(id => this.#trust.canRead(id, reader) === true)) return null;
    return record;
  }

  #object(id, reader, proofs, budget) {
    const value = this.#load(id, reader, proofs, budget);
    if (!value) return null;
    const takedowns = this.#takedowns.provenance({ target: id, hash: value.file.hash });
    if (suspended(takedowns)) return null;
    return takedowns.length ? { ...value, takedowns } : value;
  }

  #load(id, reader, proofs, budget) {
    const { sql } = this.#authority, trust = this.#trust;
    if (!graphId(id) || trust.canRead(id, reader) !== true) return null;
    const row = sql("SELECT * FROM graph_forks WHERE target=? AND operation!='related'", id)[0];
    if (!row) {
      const external = trust.object(id, reader);
      if (!external || !canReadNamespace(external.classification, trust.ceiling(reader))) return null;
      if (budget) check((budget.bytes -= external.bytes.byteLength) >= 0, "budget");
      const { proof, classification, document = null } = external;
      check(graphId(proof) && (document === null || graphId(document)));
      return { ...content(id, external), classification, document, proof };
    }
    const record = this.#record(row, reader);
    if (!record) return null;
    proofs.set(record.id, record);
    const file = JSON.parse(row.file);
    check(Number.isSafeInteger(file.size) && file.size >= 0 && file.size <= MAX_PACK);
    if (budget) check((budget.bytes -= file.size) >= 0, "budget");
    const bytes = new Uint8Array(file.size);
    let offset = 0;
    for (const part of sql("SELECT * FROM graph_fork_bytes WHERE target=? ORDER BY start", id)) {
      const chunk = new Uint8Array(part.bytes);
      check(part.start === offset && chunk.length > 0 && offset + chunk.length <= bytes.length);
      bytes.set(chunk, offset);
      offset += chunk.length;
    }
    check(offset === bytes.length);
    return { ...content(id, { file, bytes }), classification: record.signed.event.data.classification,
      document: record.evidence.document, proof: record.id };
  }

  // Walk only signed parent links, never related posts or name matches.
  #descends(head, base, reader, proofs) {
    const pending = new Set([head]);
    for (const target of pending) {
      check(pending.size <= 4096);
      const row = this.#authority.sql("SELECT * FROM graph_forks WHERE target=? AND operation!='related'", target)[0];
      if (!row) continue;
      const record = this.#record(row, reader);
      if (!record) continue;
      proofs.set(record.id, record);
      for (const parent of record.signed.event.data.parents) {
        if (parent === base) return true;
        pending.add(parent);
      }
    }
    return false;
  }

  #merge([base, left, right], resolutions, actor, proofs) {
    check(new Set([base.id, left.id, right.id]).size === 3 && Array.isArray(resolutions) &&
      left.document === base.document && right.document === base.document &&
      this.#descends(left.id, base.id, actor, proofs) && this.#descends(right.id, base.id, actor, proofs));
    const engine = base.document ? this.#trust.documentMerge : this.#trust.merge;
    check(typeof engine === "function");
    const proposal = engine(structuredClone({ base, left, right, resolutions }), actor);
    check(Array.isArray(proposal?.conflicts));
    const details = base.document && proposal.changes ? { changes: structuredClone(proposal.changes) } : {};
    if (proposal.conflicts.length) return { ...details, conflicts: proposal.conflicts,
      proof: graphId(proposal.proof) ? proposal.proof : null, output: null };
    check(graphId(proposal.proof) && proposal.output);
    const output = content(descriptor(proposal.output.file), proposal.output);
    return { ...details, conflicts: [], output, proof: proposal.proof };
  }

  async #prepare(read) {
    const capture = () => this.#authority.atomic(() => {
      const proofs = new Map();
      return { home: this.#home(), value: read(proofs), proofs };
    });
    const before = capture();
    for (const record of before.proofs.values()) check(await verifyFork(record, before.home));
    const ids = [...before.proofs.keys()], home = before.home;
    return () => {
      const after = capture();
      check(home === after.home && same(ids, [...after.proofs.keys()]), "stale");
      return after.value;
    };
  }

  async #verified(read) {
    return (await this.#prepare(read))();
  }

  preview({ base, left, right, resolutions = [] }, actor) {
    const decisions = structuredClone(resolutions);
    return this.#verified(proofs => {
      check(activeAccount(this.#authority.sql, actor));
      const objects = [base, left, right].map(id => this.#object(id, actor, proofs));
      check(objects.every(Boolean));
      return this.#merge(objects, decisions, actor, proofs);
    });
  }

  #review(event, output, key) {
    const { actor, namespace, era, operation, nonce, data } = event;
    const { sql } = this.#authority, trust = this.#trust;
    const root = catalogRoot(sql, namespace);
    check(activeAccount(sql, actor) && root?.era === era && ["none", "control"].includes(root.freeze) &&
      trust.key(actor) === key && canReadNamespace(root.classification, data.classification) &&
      canReadNamespace(data.classification, trust.ceiling(actor)));
    check(!sql("SELECT 1 FROM graph_forks WHERE actor=? AND nonce=?", actor, nonce).length);
    const authorization = trust.authorize(event);
    check(graphId(authorization) && (root.owner === actor || trust.scope?.(event, root.owner, authorization) === true));
    const proofs = new Map(), ids = inputs(event);
    const objects = ids.map(id => this.#object(id, actor, proofs));
    check(objects.every(obj => obj && canReadNamespace(obj.classification, data.classification)));
    if (operation !== "related") {
      check(output?.id === data.target && !trust.object(data.target, actor) &&
        !sql("SELECT 1 FROM graph_forks WHERE target=? LIMIT 1", data.target).length &&
        !sql("SELECT 1 FROM graph_fork_edges WHERE source=? LIMIT 1", data.target).length);
      check(!suspended(this.#takedowns.provenance({ target: output.id, hash: output.file.hash })));
      if (objects[0].document)
        check(output.file.format === "record" && output.file.label === "id.collab.snapshot/v1", "document");
      if (operation === "merge") {
        const plan = this.#merge(objects, data.resolutions, actor, proofs);
        check(!plan.conflicts.length && plan.proof === data.proof && plan.output.id === data.target, "conflict");
      } else if (objects[0].document) {
        // A signed namespace command alone cannot manufacture a document head.
        // Recheck the exact native checkpoint relation before and after signing.
        check(trust.documentRevision?.(structuredClone({ base: objects[0], output, operation,
            classification: data.classification }), actor) === true, "document");
      }
    }
    const evidence = { authorization, inputs: objects.map(({ id, proof }) => ({ id, proof })),
      document: operation === "related" ? null : objects[0].document };
    const at = Date.now();
    check(event.at <= at && [...proofs.values()].every(record => record.receipt.event.timestamp <= event.at));
    return { evidence, proofs, at, home: this.#home(), disputed: root.freeze === "control" };
  }

  // Check the same authorization, parent proofs, visibility and merge plan
  // before asking for a signature. No receipt is issued by this read.
  reviewPublication(event, output) {
    const key = this.#trust.key(event.actor);
    return this.#verified(proofs => {
      const review = this.#review(event, output, key);
      for (const [id, record] of review.proofs) proofs.set(id, record);
    });
  }

  async commit(input, value, guard = null) {
    const signed = snapshotControl(input), { event } = signed, { operation, data } = event;
    inputs(event);
    const output = operation === "related" ? null : content(data.target, value);
    check(output || value === undefined);
    const key = this.#trust.key(event.actor);
    await actorProof(signed, key);
    const { sql, atomic } = this.#authority;
    const before = atomic(() => this.#review(event, output, key));
    for (const prior of before.proofs.values()) check(await verifyFork(prior, before.home));
    const { evidence, at, home, disputed } = before;
    const receipt = await this.#authority.attestAction(actionId(signed), chainId(evidence), null, data.classification, key, at, disputed);
    const id = recordId(signed, receipt, evidence), record = { id, signed, receipt, evidence };
    check(receipt.event.key === key && receipt.event.timestamp === at &&
      Boolean(receipt.event.underDispute) === disputed && await verifyFork(record, home));
    return atomic(() => {
      const final = this.#review(event, output, key);
      check(final.home === home && final.at >= at && final.disputed === disputed && same(final.evidence, evidence) &&
        same([...final.proofs.keys()], [...before.proofs.keys()]));
      guard?.();
      sql("INSERT INTO graph_forks(id,actor,nonce,target,operation,record,file) VALUES(?,?,?,?,?,?,?)",
        id, event.actor, event.nonce, data.target, operation, JSON.stringify(record), output ? JSON.stringify(output.file) : null);
      const edges = operation === "related" ? [data.source, data.target] : data.parents;
      for (const source of edges) sql("INSERT INTO graph_fork_edges VALUES(?,?)", source, id);
      if (output) for (let start = 0; start < output.bytes.length; start += block)
        sql("INSERT INTO graph_fork_bytes VALUES(?,?,?)", data.target, start, output.bytes.slice(start, start + block).buffer);
      return record;
    });
  }

  #bindings(target, reader) {
    const rows = this.#trust.bindings?.(target, reader) ?? [];
    check(Array.isArray(rows));
    return rows.map(row => {
      const { namespace, path, binding, version, current } = row;
      check(row.target === target && graphId(namespace) && graphId(binding) && typeof current === "boolean" &&
        typeof path === "string" && splitName(namespace + "/" + path)?.path === path && versionRank(version) !== null);
      const takedowns = this.#takedowns.provenance({ target, namespace, path, binding })
        .filter(mark => mark.scope !== "object");
      return { namespace, path, binding, version, current, target, ...(takedowns.length ? { takedowns } : {}) };
    });
  }

  // Synchronous for use inside a transaction after approval or signing.
  currentBinding({ target, namespace, binding, query, actor }) {
    return Boolean(this.#object(target, actor, new Map())) &&
      this.#bindings(target, actor).some(row => row.current && !suspended(row.takedowns) &&
        row.namespace === namespace && row.binding === binding && row.path === query.name);
  }

  async view(id, reader) {
    return (await this.prepareView(id, reader))();
  }

  // Recheck signed edges and read permissions synchronously at delivery
  // after a separate asynchronous name or custody verification.
  prepareView(id, reader, limits = null) {
    const { edges: limit, bytes } = limits ?? { edges: -1 };
    check(limits === null || (Number.isSafeInteger(limit) && limit > 0 && limit <= 4096 &&
      Number.isSafeInteger(bytes) && bytes > 0 && bytes <= MAX_PACK));
    return this.#prepare(proofs => {
      const budget = limits === null ? null : { bytes };
      const object = this.#object(id, reader, proofs, budget);
      if (!object) return null;
      const revision = proofs.get(object.proof) ?? null;
      const parents = revision?.signed.event.data.parents ?? [];
      const children = [], related = [];
      const edges = this.#authority.sql(`SELECT f.* FROM graph_fork_edges e
        JOIN graph_forks f ON e.id=f.id WHERE e.source=? ORDER BY f.seq LIMIT ?`, id, limit === -1 ? -1 : limit + 1);
      check(limit === -1 || edges.length <= limit);
      for (const row of edges) {
        const record = this.#record(row, reader);
        if (!record) continue;
        const { operation, data } = record.signed.event;
        if (operation === "related") {
          check(data.source === id || data.target === id);
          const other = data.source === id ? data.target : data.source;
          if (!this.#object(other, reader, proofs, budget)) continue;
          proofs.set(record.id, record);
          related.push(record);
        } else {
          check(data.parents.includes(id));
          const child = this.#object(data.target, reader, proofs, budget);
          if (!child) continue;
          check(child.proof === record.id);
          children.push(record);
        }
      }
      return { object, revision, parents, children, related, bindings: this.#bindings(id, reader) };
    });
  }

  // Only the original actor at a live, private owner namespace may
  // hand this catalog decision to the local note owner. Replaying the
  // transform is mandatory even after the catalog write has succeeded.
  documentDecision(target, expected, actor) {
    return this.#verified(proofs => {
      const trust = this.#trust;
      check(trust.active?.(actor) === true && activeAccount(this.#authority.sql, actor));
      const output = this.#object(target, actor, proofs);
      check(output?.document && output.proof === expected && output.classification === "private");
      const record = proofs.get(expected);
      check(record && record.signed.event.operation === "merge");
      const event = record.signed.event, { data } = event;
      const root = catalogRoot(this.#authority.sql, event.namespace);
      check(event.actor === actor && root?.owner === actor && root.era === event.era && root.freeze === "none" &&
        !record.receipt.event.underDispute && trust.key(actor) === record.receipt.event.key &&
        trust.authorize(structuredClone(event)) === record.evidence.authorization);
      const parents = inputs(event).map(id => this.#object(id, actor, proofs));
      check(parents.every((item, i) => item?.document === output.document &&
        item.proof === record.evidence.inputs[i].proof));
      const plan = this.#merge(parents, data.resolutions, actor, proofs);
      check(!plan.conflicts.length && plan.proof === data.proof && plan.output.id === target);
      return structuredClone(record);
    });
  }

  async resolve(parent, reader, options) {
    const pinned = Object.hasOwn(options, "pin");
    exact(options, pinned ? "pin" : "query");
    const pin = options.pin, query = pinned ? null : structuredClone(options.query);
    check(pinned ? graphId(pin) : query && query.namespace == null && typeof query.name === "string");
    const view = await this.view(parent, reader);
    if (!view) return null;
    if (pinned) {
      const revision = view.children.find(row => row.signed.event.data.target === pin);
      return revision ? { target: pin, revision, rule: "pin-exact",
        trace: { via: "pin-exact", target: pin, revision: revision.id } } : null;
    }
    const nominated = rows => rows.filter(row => {
      const { nominated, target } = row.signed.event.data;
      if (!nominated) return false;
      const matches = this.#bindings(target, reader).filter(b => b.current && b.path === query.name);
      return matches.some(b => !suspended(b.takedowns));
    });
    const eligible = nominated(view.children);
    if (!eligible.length) return null;
    const trust = this.#trust, policy = trust.policy(reader);
    check(graphId(policy));
    const answer = await trust.rank(query, reader, structuredClone(eligible));
    const { winner, trace } = structuredClone(answer);
    if (!winner) return null;
    const after = await this.view(parent, reader);
    if (!after) return null;
    const candidates = nominated(after.children);
    check(same(candidates.map(row => row.id), eligible.map(row => row.id)) &&
      policy === trust.policy(reader) && trace.policy === policy && graphId(trace.weights) &&
      (!trust.weights || trust.weights(reader, query.kind ?? null)?.version === trace.weights) &&
      trace.winner === winner.binding && trace.target === winner.target && !trace.explicit, "stale");
    const revision = candidates.find(row => row.signed.event.data.target === winner.target);
    check(revision && this.#bindings(winner.target, reader).some(row =>
      row.current && row.path === query.name && row.binding === winner.binding &&
      row.namespace === winner.namespace && !suspended(row.takedowns)), "candidate");
    return { target: winner.target, revision, rule: "float-ranked", trace };
  }
}
