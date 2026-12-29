// Synthetic trust and releases, real catalog, namespace resolver and sign-in.
import { digest } from "../graph/pack.mjs";
import { stageContributor } from "../src/run-admin-stages.mjs";
import { AccountAdministration } from "../src/account-administration.mjs";
import { Catalog } from "../src/catalog.mjs";
import { OverridePolicies } from "../src/namespace-override-policy.mjs";
import { NamespaceOverrides, signOverride } from "../src/namespace-overrides.mjs";

const proof = n => digest(Uint8Array.of(n));

// Fixed two-partition comparison. One contributor has no cache hits and
// neither the source identifiers nor the unselected query may be returned.
function comparison(host, actor) {
  // Meter tags use bare 64-digit bindings. The account fixture's proof()
  // returns a prefixed graph content ID and cannot identify a meter.
  const pin = n => n.toString(16).padStart(64, "0");
  const tags = { appId: "checklist", buildSha256: pin(211), variantHash: pin(212),
    cache: "cold", source: "fixture-base" };
  const filter = { deployment: pin(213), instance: pin(214), query: "pull" };
  const scopes = [pin(215), pin(216)];
  const end = 1800000000000;
  const span = (elapsedMs, patch = {}) => ({ ...filter, at: end, component: "peer", stage: "sync",
    elapsedMs, outcome: "complete", requests: 1, transferredBytes: elapsedMs * 10, cacheBytes: 1, ...patch });
  const sources = scopes.map((scope, i) => ({
    scope, contribute: stageContributor({ scope, tags,
      allowed: () => !i || host.stageInterrupt !== "metrics-withdraw",
      snapshot() {
        if (host.stageInterrupt === "metrics-revoke") host.role = "none";
        if (i && host.stageInterrupt === "metrics-expire")
          host.authority.sql("UPDATE web_sessions SET expires=? WHERE publisher=?", Date.now(), actor);
        if (i && host.stageInterrupt === "metrics-sign-out")
          host.authority.sql("DELETE FROM web_sessions WHERE publisher=?", actor);
        return { since: end - 2000, through: end, truncated: false, lifetimeLoss: { droppedSpans: i },
          spans: i ? [span(5, { outcome: "failed" }), span(99, { query: "push" })] :
            [span(3, { cacheHits: 2, cacheBytes: Number.MAX_SAFE_INTEGER }), span(9)] };
      },
    }),
  }));
  return { tags, sources, filter, windowMs: 1000, signal: new AbortController().signal, now: () => end,
    allowed: (role, plan, through, scope) => actor === host.operator && through === end &&
      plan.scopes.join() === scopes.join() && (role === "administrator" || scopes.includes(scope)) };
}

export class AdministrationFixture {
  constructor(storage, accounts, operator, cases) {
    this.operator = operator;
    this.authority = accounts.namespaces;
    const { sql } = this.authority;
    sql("CREATE TABLE IF NOT EXISTS fixture_releases(id TEXT PRIMARY KEY,kind TEXT,classification TEXT)");
    sql("CREATE TABLE IF NOT EXISTS fixture_people(id TEXT PRIMARY KEY)");
    sql("CREATE TABLE IF NOT EXISTS fixture_recordings(payload TEXT NOT NULL)");
    this.catalog = new Catalog(storage.sql, [], { localPackageDecision: () => this.decision });
    this.admin = new AccountAdministration(accounts, this.catalog, {
      prepareAccountDisposition: cases?.prepareAccountDisposition.bind(cases),
      policies: [{ context: "play", pin: operator.slice(2), classification: "internal" }],
      key: actor => {
        if (this.interrupt) {
          this.interrupt = false;
          queueMicrotask(() => { this.role = "none"; });
        }
        return actor.slice(2);
      },
      ceiling: () => this.ceiling ?? "private",
      authorize: (actor, area) => actor === operator && (!this.role || this.role === area),
      stagePlan: actor => comparison(this, actor),
      runBudget: () => ({ source: "fixture-base" }),
      recordingRequests: () => sql("SELECT payload FROM fixture_recordings ORDER BY rowid")
        .map(row => JSON.parse(row.payload)),
      loginSubjects: () => [
        { kind: "ip", id: proof(201), label: "Example connection" },
        ...sql("SELECT id FROM fixture_people").map(({ id }) => ({ kind: "user", id, label: "Example account" })),
      ],
      release: (actor, id) => sql("SELECT kind,classification FROM fixture_releases WHERE id=?", id)[0],
    });
  }

  async handle(request, session, op, value, interrupt) {
    const { sql, atomic } = this.authority;
    const actor = { id: session?.id };
    if (op === "administration") {
      this.stageInterrupt = interrupt;
      this.interrupt = interrupt === "admin-revoke";
      try { return await this.admin.handle(request, value); }
      catch (error) {
        if (["administration-refused", "Invalid namespace resolution policy"].includes(error.message) ||
          ["control", "policy"].includes(error.code)) return { refused: true };
        throw error;
      }
    }
    if (op === "admin:recording-proof") {
      if (actor.id !== this.operator) return { refused: true };
      try { return { id: await this.admin.recordingApproval(value) }; }
      catch (error) {
        if (error.message === "administration-refused") return { refused: true };
        throw error;
      }
    }
    if (op === "admin:recordings") return atomic(() => {
      sql("DELETE FROM fixture_recordings");
      for (const projection of value) sql("INSERT INTO fixture_recordings VALUES(?)", JSON.stringify(projection));
      return {};
    });
    if (op === "admin:person") {
      sql("INSERT OR IGNORE INTO fixture_people VALUES(?)", actor.id);
      return {};
    }
    if (op === "admin:access") {
      this.role = value.role;
      this.ceiling = value.ceiling;
      return {};
    }
    if (op === "admin:publish") return atomic(() => {
      const { kind, name, version = 1, classification = "internal" } = value;
      const sha256 = version.toString(16).padStart(64, "0");
      const { id } = this.catalog.write(actor, { op: "publish", listing: {
        namespace: actor.id, name, version: String(version), shards: 1,
      }, filename: "fixture.dat", sha256, bytes: Uint8Array.of(version).buffer });
      sql("INSERT OR REPLACE INTO fixture_releases VALUES(?,?,?)", id, kind, classification);
      return { id, sha256 };
    });
    if (op === "admin:suspend") return atomic(() => {
      this.decision = { id: proof(70), operator: this.operator, local: true, scope: "object", action: "suspend",
        rationale: "misattribution", previous: null, sha256: value.sha256 };
      return this.catalog.applyPackageDecision(this.decision.id);
    });
    if (op === "admin:run") {
      const run = this.admin.executionPolicy.bind(value.id, value.budget);
      return { enabled: run.current(), budget: run.budget };
    }
    if (op === "admin:read") return this.catalog.read(actor).listings;
    if (op === "admin:counts") return {
      curations: sql("SELECT count(*) AS n FROM account_curations")[0].n,
      policies: sql("SELECT count(*) AS n FROM namespace_override_policy")[0].n,
    };
    if (op === "admin:resolve") return this.resolve(actor.id);
    throw Error("Unexpected fixture operation");
  }

  async resolve(user) {
    const policies = new OverridePolicies(this.authority, this.operator.slice(2));
    const policy = await policies.prepare("play");
    this.keys ??= await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
    const raw = await crypto.subtle.exportKey("raw", this.keys.publicKey);
    const pin = Array.from(new Uint8Array(raw), byte => byte.toString(16).padStart(2, "0")).join("");
    const query = { name: "code/paint" }, now = Date.now();
    const ranked = ["2.0", "0.2.9", "0.3.1"].map((version, i) => ({
      version, namespace: proof(60 + i), binding: proof(30 + i), target: proof(50 + i), created: now - 50 + i,
    }));
    const winner = ranked[0];
    const store = new NamespaceOverrides(this.authority, {
      policy, key: () => pin, signer: () => this.keys.privateKey, historical: key => key === pin,
      ranking: () => ({ ranked, winner, trace: { mode: "snapshot", state: proof(81),
        precisionMs: 10, asOf: now, via: "ranked", target: winner.target, winner: winner.binding } }),
      eligible: () => true, privileged: () => null, requireConfirmation: () => false,
    });
    const app = proof(1);
    const rule = await signOverride(this.keys.privateKey, { issuer: "app", scope: { ...query, app },
      reason: "Follow chosen branch", mode: "float-within-major", version: "0.2.0", issued: now, expires: now + 60000 });
    const result = await store.resolve({ app, user, device: proof(2), context: "play", query, records: [rule] });
    return { binding: result.binding, version: policy("play").version };
  }
}
