// Internal account-catalog authority. Neither policy evidence, activity
// sources nor read ceilings are accepted from a claimant.
import { chargeClaim, initializeStanding } from "./namespace-standing.mjs";
import { activeAccount, initializeControl, initializeNames, catalogRoot } from "./namespace-state.mjs";
import { primaryActivity } from "./namespace-primary-activity.mjs";
import { validPersonID } from "./linked-ids.mjs";
import { canReadNamespace, claimDecision } from "./namespace-policy.mjs";
import { digest } from "../graph/pack.mjs";
import { graphRecord, namedGenesis, stableId, verifyNamedClaim } from "./namespace-registry.mjs";

const decoder = new TextDecoder("utf-8", { fatal: true });
const pending = new WeakMap();
const graphId = id => typeof id === "string" && stableId.test(id);
function check(ok, code = "evidence") {
  if (!ok) throw Object.assign(new Error("Namespace claim refused: " + code), { code });
}

export class NamedClaims {
  constructor(authority, { normalize, evidence, bulkPolicy }) {
    check(typeof normalize === "function" && typeof evidence === "function");
    this.authority = authority;
    this.bulkPolicy = bulkPolicy;
    this.normalize = normalize;
    this.primaryActivity = primaryActivity(authority, normalize);
    this.evidence = evidence;
    const { sql } = authority;
    initializeNames(authority);
    initializeControl(sql);
    initializeStanding(sql);
    if (!pending.has(authority)) pending.set(authority, new Map());
  }

  // Only committed server events count. Replaying an event cannot help a
  // namespace pass the activity threshold twice.
  recordActivity(id, source) {
    check(graphId(id) && graphId(source));
    if (this.primaryActivity.record(id, source)) return true;
    return this.authority.sql(`INSERT OR IGNORE INTO named_namespace_activity
      SELECT id,? FROM named_namespace_claims WHERE id=? RETURNING namespace`, source, id).length === 1;
  }

  #name(raw) {
    try {
      const name = this.normalize(raw);
      check(typeof raw === "string" && name?.raw === raw && typeof name.normalized === "string", "name");
      return Object.freeze(name);
    } catch { check(false, "name"); }
  }

  #home() {
    const home = this.authority.sql("SELECT home FROM namespace_signer WHERE slot=1")[0]?.home;
    check(typeof home === "string" && /^[a-f0-9]{64}$/.test(home));
    return home;
  }

  async #verified(row, ceiling) {
    check(row && canReadNamespace(row.classification, ceiling), "not-found");
    const home = this.#home();
    const bytes = new Uint8Array(row.genesis);
    const genesis = namedGenesis(home, row.actor, JSON.parse(decoder.decode(bytes)).nonce);
    const claim = JSON.parse(row.claim), proof = graphRecord(claim);
    const { event } = claim;
    const name = this.#name(event.raw);
    check(row.id === genesis.id && digest(bytes) === genesis.file.hash && row.claim_id === proof.id &&
      row.claim === JSON.stringify(claim) && event.namespace === row.id && event.actor === row.actor &&
      event.timestamp === row.created && event.classification === row.classification &&
      event.normalized === row.normalized && event.skeleton === row.skeleton &&
      name.normalized === event.normalized && name.skeleton === event.skeleton &&
      await verifyNamedClaim(claim, home));
    // The home and enrolled account come from this catalog, never a receipt.
    check(this.#home() === home && this.authority.sql("SELECT id FROM primary_namespaces WHERE actor=?",
      row.actor)[0]?.id === event.authority);
    const current = catalogRoot(this.authority.sql, row.id);
    check(current && current.freeze !== "full", "not-found");
    return { genesis, proof, claim, current };
  }

  async resolve(key, ceiling) {
    const byId = graphId(key);
    const value = byId ? key : this.#name(key).normalized;
    const { sql } = this.authority;
    const find = () => byId ? value : sql("SELECT id FROM namespace_spelling WHERE normalized=?", value)[0]?.id ??
      sql("SELECT namespace FROM namespace_alias WHERE normalized=? AND until_ms>?", value, Date.now())[0]?.namespace;
    const id = find();
    check(id, "not-found");
    const saved = await this.#verified(sql("SELECT * FROM named_namespace_claims WHERE id=?", id)[0], ceiling);
    check(find() === id, "not-found");
    return saved;
  }

  // Called synchronously inside each transaction, both before signing
  // and at commit. Only other spellings count toward a collision.
  #review(actor, name, home) {
    const { sql } = this.authority;
    check(this.#home() === home && activeAccount(sql, actor), "forbidden");
    const stamp = this.evidence(actor, name.normalized, name.skeleton);
    const now = Date.now();
    const established = (age, activity) =>
      this.primaryActivity.established(name.skeleton, now - age, activity) ||
      sql(`SELECT 1 FROM named_namespace_claims n
      JOIN namespace_spelling s ON s.id=n.id WHERE s.skeleton=? AND s.normalized<>? AND n.created<=? AND
      (SELECT count(*) FROM named_namespace_activity a WHERE a.namespace=n.id)>=? LIMIT 1`,
    name.skeleton, name.normalized, now - age, activity).length === 1;
    const decision = claimDecision(name, actor, stamp, established, now);
    check(!sql("SELECT 1 FROM namespace_alias WHERE normalized=? AND until_ms>?", name.normalized, now).length, "taken");
    const existing = sql("SELECT n.* FROM named_namespace_claims n JOIN namespace_spelling s ON s.id=n.id WHERE s.normalized=?", name.normalized)[0];
    if (existing) {
      const live = catalogRoot(sql, existing.id);
      check(live.freeze === "none" && live.owner === actor && live.era === existing.claim_id &&
        live.normalized === existing.normalized, "taken");
      check(canReadNamespace(existing.classification, stamp.ceiling), "forbidden");
      check(existing.actor === actor, "taken");
    }
    return { existing, decision, now, ceiling: stamp.ceiling };
  }

  async #enroll(actor, name, currentSession) {
    const { sql, atomic } = this.authority;
    // Do not let a string claim implicitly create a new account.
    check(sql("SELECT 1 FROM primary_namespaces WHERE actor=?", actor).length, "forbidden");
    check(currentSession(), "session");
    const primary = await this.authority.primary(actor);
    const home = primary.claim.event.home;
    for (let attempt = 0; attempt < 3; attempt++) {
      const before = atomic(() => {
        check(currentSession(), "session");
        return this.#review(actor, name, home);
      });
      if (before.existing) return this.#verified(before.existing, before.ceiling);
      const proposal = await this.authority.namedReceipt(actor, name, before.decision, before.now);
      const { genesis, proof, claim } = proposal;
      const result = atomic(() => {
        check(currentSession(), "session");
        const current = this.#review(actor, name, home);
        if (current.existing) return current;
        if (current.now < before.now || JSON.stringify(before.decision) !== JSON.stringify(current.decision))
          return null;
        check(claim.event.home === home && claim.event.authority === primary.genesis.id);
        chargeClaim(sql, actor, current.now, this.bulkPolicy);
        check(sql(`INSERT INTO named_namespace_claims
          (id,actor,normalized,skeleton,created,classification,genesis,claim_id,claim)
          VALUES(?,?,?,?,?,?,?,?,?) RETURNING id`,
        genesis.id, actor, name.normalized, name.skeleton, before.now, current.decision.classification,
        genesis.bytes.buffer, proof.id, JSON.stringify(claim))[0]?.id === genesis.id);
        sql("INSERT INTO namespace_spelling VALUES(?,?,?,?)", genesis.id, name.raw, name.normalized, name.skeleton);
        return current;
      });
      if (result) return result.existing ? this.#verified(result.existing, result.ceiling) :
        { ...proposal, current: catalogRoot(sql, genesis.id) };
    }
    check(false, "retry");
  }

  // Trusted non-session users (e.g. signed catalog operations) still
  // supply their independently verified actor. Browser clients use the
  // issuer's actual session and cannot nominate a claimant or policy.
  async claim(actor, raw) {
    return this.#queued(actor, raw, () => true);
  }

  async claimForSession(accounts, request, raw) {
    check(accounts?.namespaces === this.authority && request.method === "POST" &&
      request.headers.get("origin") === new URL(request.url).origin, "session");
    const session = await accounts.sessionInfo(request);
    check(session, "session");
    const { id, root, sessionHash, expires } = session;
    const current = () => {
      if (Date.now() >= expires) return false;
      const active = accounts.links.identity(sessionHash);
      return active?.id === id && active.root === root;
    };
    return this.#queued(id, raw, current);
  }

  async #queued(actor, raw, currentSession) {
    check(validPersonID(actor), "forbidden");
    const name = this.#name(raw), queue = pending.get(this.authority);
    // Preserve arrival order across signing awaits on the same catalog.
    // Other normalized keys do not wait. SQLite is the durable arbiter.
    const job = Promise.resolve(queue.get(name.normalized)).catch(() => {}).then(() => this.#enroll(actor, name, currentSession));
    queue.set(name.normalized, job);
    try {
      const result = await job;
      // An idempotent retry verifies an existing receipt asynchronously.
      // Do not disclose it to a session withdrawn during that verification.
      check(currentSession(), "session");
      return result;
    } finally { if (queue.get(name.normalized) === job) queue.delete(name.normalized); }
  }
}
