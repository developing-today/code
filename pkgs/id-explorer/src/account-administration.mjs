// #32553, #32435. The authenticated top-level host owns the same SQLite
// storage as Catalog and PublisherAccounts. No Worker route is registered.
import { OverridePolicies } from "./namespace-override-policy.mjs";
import { snapshotControl, verifyControl } from "./namespace-control-signatures.mjs";
import { canReadNamespace } from "./namespace-policy.mjs";
import { activeAccount, catalogRoot } from "./namespace-state.mjs";
import { graphRecord } from "./namespace-registry.mjs";

function check(ok) {
  if (!ok) throw Error("administration-refused");
}

const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const key = pin => {
  check(typeof pin === "string" && /^[a-f0-9]{64}$/.test(pin));
  return crypto.subtle.importKey("raw", Uint8Array.from(pin.match(/../g), pair => parseInt(pair, 16)),
    "Ed25519", false, ["verify"]);
};

// Float controls must preserve ranking weights and the strategy composition.
// A first policy starts with the resolver's signed-record ladder.
function composition(settings) {
  const { strategies = ["ladder"], combine = "first", preferences } = settings;
  return { strategies, combine, preferences };
}

export class AccountAdministration {
  #accounts;
  #catalog;
  #authority;
  #trust;
  #policies = new Map();

  constructor(accounts, catalog, trust) {
    this.#accounts = accounts;
    this.#catalog = catalog;
    this.#authority = accounts.namespaces;
    this.#trust = trust;
    const { sql } = this.#authority;
    sql(`CREATE TABLE IF NOT EXISTS account_curations(
      seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL, release TEXT NOT NULL,
      actor TEXT NOT NULL, nonce TEXT NOT NULL, signed TEXT NOT NULL,
      UNIQUE(actor,nonce))`);
    sql("CREATE INDEX IF NOT EXISTS release_curations ON account_curations(release,seq)");
    for (const op of ["UPDATE", "DELETE"]) sql(`CREATE TRIGGER IF NOT EXISTS preserve_curations_${op}
      BEFORE ${op} ON account_curations BEGIN SELECT RAISE(ABORT,'immutable curation'); END`);
    for (const { context, pin } of trust.policies) {
      check(!this.#policies.has(context));
      this.#policies.set(context, new OverridePolicies(this.#authority, pin));
    }
  }

  #access(session, area) {
    check(session && session.expires > Date.now());
    const actor = session.id, active = this.#accounts.links.identity(session.sessionHash);
    // Linked identities cannot borrow an administrator's privileges.
    check(session.root === actor && active?.id === actor && active.root === actor &&
      activeAccount(this.#authority.sql, actor));
    return this.#trust.authorize(actor, area) === true &&
      canReadNamespace("internal", this.#trust.ceiling(actor));
  }

  #contexts(session) {
    if (!this.#access(session, "resolution")) return [];
    const pin = this.#trust.key(session.id);
    return this.#trust.policies.filter(rule => rule.pin === pin &&
      canReadNamespace(rule.classification, this.#trust.ceiling(session.id)));
  }

  // These are publisher releases. Bundled seeds and the independent
  // package suspension journal are outside the curator's write authority.
  #releases(session, release = null) {
    if (!this.#access(session, "catalog")) return [];
    const rows = this.#authority.sql(`SELECT r.id,r.name,r.namespace,r.sha256,
      coalesce(v.revision,0) AS revision, coalesce(c.featured,0) AS featured,
      h.id IS NOT NULL AS hidden, coalesce(d.suspended,0) AS suspended,
      (SELECT id FROM account_curations WHERE release=r.id ORDER BY seq DESC LIMIT 1) AS prior
      FROM releases r LEFT JOIN counters c ON c.id=r.id
      LEFT JOIN publication_revisions v ON v.id=r.id
      LEFT JOIN hidden_releases h ON h.id=r.id
      LEFT JOIN package_decisions d ON d.sha256=r.sha256
      WHERE (?1 IS NULL OR r.id=?1) ORDER BY r.name,r.id`, release);
    const result = [];
    for (const row of rows) {
      const meta = this.#trust.release(session.id, row.id);
      if (!["app", "cabinet"].includes(meta?.kind) ||
        !canReadNamespace(meta.classification, this.#trust.ceiling(session.id))) continue;
      const { id, name, namespace, featured, hidden, suspended } = row;
      const expected = graphRecord({ schema: "id.curation.snapshot/v1", row, kind: meta.kind }).id;
      result.push({ id, name, namespace, kind: meta.kind, expected,
        featured: !!featured, hidden: !!hidden, suspended: !!suspended });
    }
    return result;
  }

  async #prepare(context) {
    const { sql } = this.#authority;
    const exists = () => sql("SELECT 1 FROM namespace_override_policy WHERE context=? LIMIT 1", context).length;
    if (!exists()) return () => {
      check(!exists());
      return { previous: null, settings: null };
    };
    const read = await this.#policies.get(context).prepare(context);
    return () => {
      const { version, ...settings } = read(context);
      return { previous: version, settings };
    };
  }

  async #overview(session) {
    const contexts = this.#contexts(session);
    const prepared = await Promise.all(contexts.map(({ context }) => this.#prepare(context)));
    return this.#authority.atomic(() => {
      check(same(contexts, this.#contexts(session)));
      const policies = contexts.map(({ context, pin }, i) => ({ context, admin: pin, ...prepared[i]() }));
      const releases = this.#releases(session);
      check(policies.length || this.#access(session, "catalog"));
      return { releases, policies };
    });
  }

  async #setPolicy(session, signed) {
    const { context, admin, previous, settings } = signed.event;
    const authorized = () => check(this.#contexts(session).some(rule => rule.context === context && rule.pin === admin));
    authorized();
    const read = await this.#prepare(context);
    const current = read();
    check(previous === current.previous && same(composition(settings), composition(current.settings ?? {})));
    const { sql, atomic } = this.#authority;
    // OverridePolicies verifies the pinned signature asynchronously. Recheck
    // access and the original settings in its final synchronous transaction.
    const store = new OverridePolicies({ sql, atomic: commit => atomic(() => {
      authorized();
      read();
      return commit();
    }) }, admin);
    return { id: await store.commit(signed) };
  }

  async #curate(session, signed) {
    const { event } = signed, { data, actor, nonce } = event;
    check(event.operation === "curate-release" && actor === session.id &&
      Object.keys(data).join() === "expected,field,id,kind,reason,value");
    const { id, field, value, reason, expected, kind } = data;
    check(typeof id === "string" && id.length <= 256 && ["featured", "hidden"].includes(field) &&
      typeof value === "boolean" && typeof reason === "string" && reason.trim() && reason.length <= 512 &&
      !/[\p{Cc}\p{Cs}\p{Bidi_Control}]/u.test(reason));
    check(this.#access(session, "catalog"));
    const pin = this.#trust.key(actor);
    check(await verifyControl(await key(pin), signed));
    const { sql, atomic } = this.#authority;
    return atomic(() => {
      const [row] = this.#releases(session, id);
      check(row && row.expected === expected && row.kind === kind && row[field] !== value &&
        pin === this.#trust.key(actor) && event.at <= Date.now());
      const primary = sql("SELECT id FROM primary_namespaces WHERE actor=?", actor)[0];
      check(primary?.id === event.namespace && catalogRoot(sql, primary.id).era === event.era);
      const receipt = graphRecord({ schema: "id.curation/v1", signed }).id;
      sql("INSERT INTO account_curations(id,release,actor,nonce,signed) VALUES(?,?,?,?,?)",
        receipt, id, actor, nonce, JSON.stringify(signed));
      const op = field === "featured" ? "feature" : "hide";
      this.#catalog.write({ id: actor, admin: true }, { op, id, [field]: value });
      return { id: receipt };
    });
  }

  // The host has already parsed a bounded JSON request. Neither the
  // presentation app nor any request field selects a privilege or key.
  async handle(request, input) {
    check(request.method === "POST" && request.headers.get("origin") === new URL(request.url).origin);
    const command = structuredClone(input);
    check(command && typeof command.owner === "string" &&
      Object.keys(command).sort().join() === (command.op === "overview" ? "op,owner" : "op,owner,signed"));
    const session = await this.#accounts.sessionInfo(request);
    check(session && command.owner === session.id);
    if (command.op === "overview") return this.#overview(session);
    if (command.op === "policy") return this.#setPolicy(session, command.signed);
    check(command.op === "curate");
    return this.#curate(session, snapshotControl(command.signed));
  }
}
