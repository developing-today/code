// #32530. Private, server-local adapter for a catalog initialized by
// TakedownIntake. The host supplies authorized graph IDs, never a caller's
// claimed mappings. A policy can restrict the host's existing permissions,
// never grant them. Remote notices have no effect on these reads.
import { serveBatch } from "../graph/batch.mjs";
import { descriptor, digest, pack, unpack } from "../graph/pack.mjs";
import { canReadNamespace } from "./namespace-policy.mjs";
import { rankNamespaces } from "./namespace-ranking.mjs";
import { stableId } from "./namespace-registry.mjs";

function check(ok) {
  if (!ok) throw Error("Invalid takedown projection");
}
const graph = id => typeof id === "string" && stableId.test(id);
const suspended = mark => mark.state === "suspended";
const distinct = marks => [...new Map(marks.map(mark => [JSON.stringify(mark), mark])).values()];

const decisionJoin = `FROM takedown_items i
  LEFT JOIN takedown_decisions d ON d.seq=(SELECT max(seq) FROM takedown_decisions
    WHERE filing=i.filing AND item=i.item)
  LEFT JOIN takedown_notices n ON n.decision=d.id`;

export class TakedownPolicy {
  #sql;
  #installed = false;
  constructor(authority) {
    this.#sql = authority.sql;
  }

  #active() {
    // Local catalogs may install intake after an object is opened. Never
    // silently downgrade an initialized reader to an unmoderated one.
    return this.#installed ||= this.#sql(
      "SELECT 1 FROM sqlite_master WHERE type='table' AND name='takedown_items'").length > 0;
  }

  // Called only for authorized subjects. Derive the name ID from the
  // verified path. Bare object reads never inherit binding restrictions.
  provenance({ target, hash, namespace, binding, path }) {
    if (!this.#active()) return [];
    if (path !== undefined) check(typeof path === "string");
    const nameId = path === undefined ? undefined : digest(new TextEncoder().encode(path));
    const marks = this.inspect({ target, hash, namespace, binding, nameId }).takedowns;
    return Object.freeze(marks.map(Object.freeze));
  }

  // A proposed publication has no binding ID until its receipt is signed.
  // Its path is the signed path, which may differ from a search alias.
  // Check verified dependency IDs and byte hashes together without adding
  // per-object database round trips or identifying any of them in a trace.
  bindingMarks({ target, path, namespace, binding }, members = []) {
    if (!this.#active()) return [];
    check(graph(target) && graph(namespace) && typeof path === "string" && members.every(graph));
    const ids = [...new Set([target, ...members])];
    const name = digest(new TextEncoder().encode(path));
    return Object.freeze([
      ...this.#effects("object", "i.namespace='' AND i.subject IN (SELECT value FROM json_each(?))", JSON.stringify(ids)),
      ...(binding === undefined ? [] : this.#marks("binding", binding, namespace)),
      ...this.#marks("name", name, namespace),
      ...this.#marks("namespace-resolution", namespace, namespace),
    ].map(Object.freeze));
  }

  #marks(scope, id, namespace = "") {
    check(graph(id));
    return this.#effects(scope, "i.subject=? AND i.namespace=?", id, namespace);
  }

  #effects(scope, condition, ...values) {
    // One lift never cancels an independent suspension on the same target.
    // Return the bounded public vocabulary only. No case, operator, reporter,
    // reason text, receipt, counts or evidence escape into the resolver.
    const rows = this.#sql(`SELECT DISTINCT coalesce(n.effect,d.state,i.initial) AS state,
      coalesce(d.rationale,i.rationale) AS rationale ${decisionJoin}
      WHERE i.scope=? AND ${condition} ORDER BY state,rationale`, scope, ...values);
    return rows.filter(row => row.state !== "clear").map(({ state, rationale }) => ({
      scope, state, rationale, ...(state === "annotated" ? { label: "under takedown review" } : {}),
    }));
  }

  // Check the descriptor and content hash when both are available. A bare
  // object lookup intentionally does not inherit any name's restrictions.
  inspect({ target, hash, namespace, nameId, binding }) {
    const objects = this.#marks("object", target);
    if (hash !== undefined && hash !== target) objects.push(...this.#marks("object", hash));
    const marks = [...objects];
    if ([namespace, nameId, binding].some(value => value !== undefined)) {
      check([namespace, nameId, binding].every(graph));
      marks.push(...this.#marks("binding", binding, namespace), ...this.#marks("name", nameId, namespace),
        ...this.#marks("namespace-resolution", namespace, namespace));
    }
    const withheld = objects.some(suspended), blocked = marks.some(suspended);
    const resolution = withheld ? "withhold-object" :
      marks.some(m => suspended(m) && m.scope === "namespace-resolution") ? "unresolved-namespace" :
      marks.some(m => suspended(m) && m.scope === "name") ? "unresolved-name" :
      blocked ? "skip-binding" : "allow";
    return { resolution, withheld, eligible: !blocked, takedowns: distinct(marks) };
  }

  // Call inside the publishing transaction with the complete authorized
  // closure. A single withdrawn dependency disqualifies the release.
  canPublish(closure, admit) {
    check(Array.isArray(closure) && closure.length > 0 && typeof admit === "function");
    return closure.every(row => admit(row) === true && this.inspect(row).eligible);
  }

  watchPublication(closure) {
    return this.#watch(() => this.canPublish(closure, row => row.file?.kind === "file" &&
      graph(row.hash) && descriptor(row.file) === row.target));
  }

  // Private delivery hosts add the exact IDs they verify before each
  // handoff. Keep checking earlier files when new members are appended.
  watchDelivery({ namespace, name, binding, target }) {
    check([namespace, binding, target].every(graph) && typeof name === "string");
    const nameId = digest(new TextEncoder().encode(name));
    const refs = new Set();
    const current = this.#watch(() => {
      if (!this.inspect({ namespace, nameId, binding, target }).eligible) return false;
      // A complete installation may cover many packs. Avoid one query
      // per byte hash. The same independent decision and lift rules apply.
      const ids = [...refs];
      for (let i = 0; i < ids.length; i += 256) {
        const blocked = this.#sql(`SELECT 1 ${decisionJoin} WHERE i.scope='object' AND i.namespace=''
          AND i.subject IN (SELECT value FROM json_each(?))
          AND coalesce(n.effect,d.state,i.initial)='suspended' LIMIT 1`, JSON.stringify(ids.slice(i, i + 256)));
        if (blocked.length) return false;
      }
      return true;
    }, () => refs.size);
    return Object.freeze({ current, include(...ids) {
      check(ids.every(graph));
      for (const id of ids) refs.add(id);
    } });
  }

  // A signed decision or a counter review can change eligibility. Cache
  // only between identical append-only heads, so checking each fragment
  // does not rescan the entire closure. A blocked proof stays blocked.
  #watch(allowed, size = () => 0) {
    let live = true, decisions, reviews, count;
    return () => {
      if (!live) return false;
      try {
        if (!this.#active()) return true;
        const head = this.#sql(`SELECT
          (SELECT id FROM takedown_decisions ORDER BY seq DESC LIMIT 1) AS decisions,
          (SELECT id FROM takedown_review_events ORDER BY seq DESC LIMIT 1) AS reviews`)[0];
        if (decisions !== head.decisions || reviews !== head.reviews || count !== size()) {
          live = allowed();
          count = size();
          ({ decisions, reviews } = head);
        }
      } catch { live = false; }
      return live;
    };
  }

  // rankNamespaces retains authority for visibility, ranking and ordering.
  // Apply this gate before accessing any candidate's scoring signals.
  rank(input, candidates, options) {
    const marks = [];
    const result = rankNamespaces(input, candidates, {
      ...options,
      admit: (candidate, query) => {
        if (options.admit(candidate, query) !== true ||
          !canReadNamespace(candidate.signals?.classification, options.ceiling ?? "public") ||
          candidate.name !== query.name ||
          (query.namespace !== null && query.namespace !== candidate.namespace) ||
          (query.kind !== null && query.kind !== candidate.kind) ||
          (query.signature !== null && query.signature !== candidate.signature)) return false;
        const policy = this.inspect(candidate);
        marks.push(...policy.takedowns);
        return policy.eligible;
      },
    });
    return { ...result, trace: { ...result.trace, takedowns: distinct(marks) } };
  }

  // For NamespaceOverrides.local: preserve the recorded ID, offline
  // inventory and safety gate. A retracted replay cannot publish its score.
  local(target, status, hash) {
    check(typeof status?.retracted === "boolean");
    const { withheld } = this.inspect({ target, hash });
    return withheld ? { ...status, retracted: true, publishable: false } : status;
  }

  // Reuse graph/batch's preflight, per-payload and per-fragment checks.
  // The trusted host supplies immutable identifiers for a resolved name.
  batch(body, options) {
    return serveBatch(body, { ...options, authorize: async (row, signal) => {
      if (await options.authorize(structuredClone(row), signal) !== true) return false;
      if (row.status !== "ok") return true;
      const { binding, nameId, namespace } = row.args.ref ? {} : options.identify(structuredClone(row));
      if (!row.args.ref && ![binding, nameId, namespace].every(graph)) return false;
      return this.inspect({ target: row.object, hash: row.hash, binding, nameId, namespace }).eligible;
    } });
  }

  pack(state, full = false) {
    // Validate and detach the authorized collection before taking its
    // closure. Dropping a file must drop all dependent links/properties too.
    const { objects } = unpack(pack(state, false));
    for (const [target, obj] of objects) {
      if (this.inspect({ target, hash: obj.kind === "file" ? obj.hash : undefined }).withheld)
        objects.delete(target);
    }
    let removed;
    do {
      removed = false;
      for (const [id, obj] of objects) {
        if ((obj.kind === "link" && (!objects.has(obj.from) || !objects.has(obj.to))) ||
          (obj.kind === "property" && !objects.has(obj.subject))) {
          objects.delete(id);
          removed = true;
        }
      }
    } while (removed);
    return pack({ objects, blobs: state.blobs }, full);
  }
}
