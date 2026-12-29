// #32553, #32435. The authenticated top-level host owns the same SQLite
// storage as Catalog and PublisherAccounts. No Worker route is registered.
import { identifier, publicKey } from "./payments/stage.mjs";
import { initializeResponseAccess, responseAccess } from "./account-response-access.mjs";
import { adminStages } from "./run-admin-stages.mjs";
import { loginDecision } from "./account-login-policy.mjs";
import { AccountRunControls } from "./account-run-controls.mjs";
import { OverridePolicies } from "./namespace-override-policy.mjs";
import { snapshotControl, verifyControl } from "./namespace-control-signatures.mjs";
import { canReadNamespace } from "./namespace-policy.mjs";
import { activeAccount, catalogRoot, initializeControl } from "./namespace-state.mjs";
import { graphRecord, stableId } from "./namespace-registry.mjs";
import { validPersonID } from "./linked-ids.mjs";

function check(ok) {
  if (!ok) throw Error("administration-refused");
}

// A linked action adds exactly one field inside the signed payload.
// Its case, target and referral are verified by the private intake.
const accessFields = data => Object.keys(data).filter(key => key !== "disposition").join();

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
  #runs;

  // The private review host must use this exact account service, including
  // its linked identities, namespace authority and session revocations.
  static serves(service, accounts) {
    return service instanceof AccountAdministration && service.#accounts === accounts;
  }

  // Only expose the binding to a connected release, never the admin writer.
  get executionPolicy() {
    check(this.#runs);
    return Object.freeze({ bind: (id, budget) => this.#runs.bind(id, budget) });
  }

  constructor(accounts, catalog, trust) {
    this.#accounts = accounts;
    this.#catalog = catalog;
    this.#authority = accounts.namespaces;
    this.#trust = trust;
    if (trust.runBudget) this.#runs = new AccountRunControls(this.#authority, trust);
    const { sql } = this.#authority;
    initializeControl(sql);
    initializeResponseAccess(sql);
    sql(`CREATE TABLE IF NOT EXISTS account_curations(
      seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL, release TEXT NOT NULL,
      actor TEXT NOT NULL, nonce TEXT NOT NULL, signed TEXT NOT NULL,
      UNIQUE(actor,nonce))`);
    sql("CREATE INDEX IF NOT EXISTS release_curations ON account_curations(release,seq)");
    for (const op of ["UPDATE", "DELETE"]) sql(`CREATE TRIGGER IF NOT EXISTS preserve_curations_${op}
      BEFORE ${op} ON account_curations BEGIN SELECT RAISE(ABORT,'immutable curation'); END`);
    sql(`CREATE TABLE IF NOT EXISTS account_login_decisions(
      seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL, kind TEXT NOT NULL, subject TEXT NOT NULL,
      blocked INTEGER NOT NULL, expires INTEGER, actor TEXT NOT NULL, nonce TEXT NOT NULL,
      signed TEXT NOT NULL, UNIQUE(actor,nonce))`);
    sql("CREATE INDEX IF NOT EXISTS login_subject ON account_login_decisions(kind,subject,seq)");
    for (const op of ["UPDATE", "DELETE"]) sql(`CREATE TRIGGER IF NOT EXISTS preserve_login_decisions_${op}
      BEFORE ${op} ON account_login_decisions BEGIN SELECT RAISE(ABORT,'immutable login decision'); END`);
    sql(`CREATE TABLE IF NOT EXISTS account_profile_visibility(
      seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL, subject TEXT NOT NULL,
      hidden INTEGER NOT NULL, actor TEXT NOT NULL, nonce TEXT NOT NULL,
      signed TEXT NOT NULL, UNIQUE(actor,nonce))`);
    sql("CREATE INDEX IF NOT EXISTS profile_visibility_subject ON account_profile_visibility(subject,seq)");
    for (const op of ["UPDATE", "DELETE"]) sql(`CREATE TRIGGER IF NOT EXISTS preserve_profile_visibility_${op}
      BEFORE ${op} ON account_profile_visibility BEGIN SELECT RAISE(ABORT,'immutable profile decision'); END`);
    sql(`CREATE TABLE IF NOT EXISTS account_recording_reviews(
      id TEXT PRIMARY KEY, request TEXT UNIQUE NOT NULL, unit TEXT NOT NULL, tx_id TEXT NOT NULL,
      decision TEXT NOT NULL, actor TEXT NOT NULL, nonce TEXT NOT NULL, signed TEXT NOT NULL,
      UNIQUE(unit,tx_id), UNIQUE(actor,nonce))`);
    for (const op of ["UPDATE", "DELETE"]) sql(`CREATE TRIGGER IF NOT EXISTS preserve_recording_reviews_${op}
      BEFORE ${op} ON account_recording_reviews BEGIN SELECT RAISE(ABORT,'immutable recording review'); END`);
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
  #releases(session, release = null, area = "catalog") {
    if (!this.#access(session, area)) return [];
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

  #current(kind, id) {
    return loginDecision(this.#authority.sql, kind, id);
  }

  // The host maps the verified connection to an opaque, stable identifier.
  // Never take a source ID from the submitted body, query or proxy headers.
  // Account identity becomes available only after successful verification.
  loginAllowed(source, actor = null) {
    if (typeof source !== "string" || !stableId.test(source) || this.#current("ip", source).blocked) return false;
    return actor === null || (validPersonID(actor) && !this.#current("user", actor).blocked);
  }

  #profile(id) {
    const last = this.#authority.sql(`SELECT id,hidden FROM account_profile_visibility
      WHERE subject=? ORDER BY seq DESC LIMIT 1`, id)[0];
    return { prior: last?.id ?? null, hidden: !!last?.hidden };
  }

  profileVisible(id) {
    return validPersonID(id) && !this.#profile(id).hidden;
  }

  #applyResponseAccess(session, signed, receipt) {
    const { actor, nonce, data } = signed.event;
    const { id, kind, prior, blocked } = data;
    check(accessFields(data) === "blocked,id,kind,prior,reason" && kind === "user" && typeof blocked === "boolean");
    const row = this.#subjects(session).find(item => item.kind === kind && item.id === id);
    check(row && row.responses.prior === prior && blocked !== row.responses.blocked);
    this.#authority.sql(`INSERT INTO account_response_access
      (id,subject,blocked,actor,nonce,signed) VALUES(?,?,?,?,?,?)`, receipt, id, Number(blocked), actor, nonce, JSON.stringify(signed));
    return { id: receipt };
  }

  #applyProfile(session, signed, receipt) {
    const { actor, nonce, data } = signed.event;
    const { id, kind, prior, hidden } = data;
    check(accessFields(data) === "hidden,id,kind,prior,reason" && kind === "user" && typeof hidden === "boolean");
    const row = this.#subjects(session).find(item => item.kind === kind && item.id === id);
    check(row && row.profile.prior === prior && hidden !== row.profile.hidden);
    this.#authority.sql(`INSERT INTO account_profile_visibility
      (id,subject,hidden,actor,nonce,signed) VALUES(?,?,?,?,?,?)`, receipt, id, Number(hidden), actor, nonce, JSON.stringify(signed));
    return { id: receipt };
  }

  #subjects(session) {
    if (!canReadNamespace("private", this.#trust.ceiling(session.id))) return [];
    const network = this.#access(session, "network");
    const accounts = this.#access(session, "accounts");
    if (!network && !accounts) return [];
    const result = [];
    for (const { kind, id, label } of this.#trust.loginSubjects?.(session.id) ?? []) {
      if (typeof label !== "string" || typeof id !== "string") continue;
      if (kind === "ip" && network && stableId.test(id) ||
          kind === "user" && accounts && validPersonID(id) && id !== session.id &&
          activeAccount(this.#authority.sql, id)) {
        result.push({ kind, id, label, ...this.#current(kind, id),
          ...(kind === "user" ? { profile: this.#profile(id), responses: responseAccess(this.#authority.sql, id) } : {}) });
      }
    }
    return result;
  }

  #applyAccess(session, signed, receipt) {
    const { actor, nonce, data } = signed.event;
    const { id, kind, prior, blocked, until } = data;
    check(accessFields(data) === "blocked,id,kind,prior,reason,until");
    const current = this.#subjects(session).find(row => row.id === id && row.kind === kind);
    check(current && current.prior === prior && typeof blocked === "boolean" &&
      blocked !== current.blocked && (until === null ||
      (blocked && kind === "ip" && Number.isSafeInteger(until) && until <= 8640000000000000 && until > Date.now())));
    this.#authority.sql(`INSERT INTO account_login_decisions
      (id,kind,subject,blocked,expires,actor,nonce,signed) VALUES(?,?,?,?,?,?,?,?)`,
      receipt, kind, id, Number(blocked), until, actor, nonce, JSON.stringify(signed));
    return { id: receipt };
  }

  // A private review record is distinct from the unit operator's ledger
  // signature. Only the trusted host can enumerate eligible transfers.
  #recordings(session) {
    if (!this.#trust.recordingRequests || !this.#access(session, "recordings") ||
        !canReadNamespace("private", this.#trust.ceiling(session.id))) return [];
    const rows = [], seen = new Set();
    for (const request of this.#trust.recordingRequests(session.id)) {
      check(request && Object.keys(request).sort().join() === "digest,kind,operator,tx_id,unit,visibility");
      const { kind, unit, operator, tx_id, digest, visibility } = request;
      check(kind === "transfer" && visibility === "withheld" && identifier(unit) && publicKey(operator) &&
        typeof tx_id === "string" && stableId.test(tx_id) && typeof digest === "string" && stableId.test(digest));
      const key = unit + "/" + tx_id;
      check(!seen.has(key));
      seen.add(key);
      const scope = { unit, operator, tx_id, digest, visibility };
      const id = graphRecord({ schema: "id.recording.request/v1", ...scope }).id;
      const prior = this.#authority.sql(`SELECT request,decision FROM account_recording_reviews
        WHERE unit=? AND tx_id=?`, unit, tx_id)[0];
      // A second digest or operator for the same transaction cannot
      // inherit an earlier decision, or be submitted for a second one.
      check(!prior || prior.request === id);
      rows.push({ id, ...scope, decision: prior?.decision ?? null });
    }
    return rows;
  }

  // Private binding for the unit operator. This is deliberately outside
  // handle(). Never release signer data, the reason or the signed admin
  // command to an app, to ordinary readers or to the published record.
  async recordingApproval(input) {
    const request = structuredClone(input);
    const { kind, unit, operator, tx_id, digest, visibility } = request;
    check(kind === "transfer" && visibility === "withheld" && identifier(unit) && publicKey(operator) &&
      typeof tx_id === "string" && stableId.test(tx_id) && typeof digest === "string" && stableId.test(digest) &&
      Object.keys(request).length === 6);
    const scope = { unit, operator, tx_id, digest, visibility };
    const id = graphRecord({ schema: "id.recording.request/v1", ...scope }).id;
    const { sql } = this.#authority;
    const row = sql("SELECT * FROM account_recording_reviews WHERE unit=? AND tx_id=?", unit, tx_id)[0];
    check(row?.request === id && row.decision === "approve");
    const signed = snapshotControl(JSON.parse(row.signed));
    const { event } = signed, { actor, data } = event;
    check(event.operation === "review-recording" && actor === row.actor && event.nonce === row.nonce &&
      data.decision === row.decision && data.id === id && Object.keys(scope).every(k => data[k] === scope[k]) &&
      graphRecord({ schema: "id.recording.review/v1", signed }).id === row.id);
    const pin = this.#trust.key(actor);
    check(await verifyControl(await key(pin), signed));
    const primary = sql("SELECT id FROM primary_namespaces WHERE actor=?", actor)[0];
    check(primary?.id === event.namespace && catalogRoot(sql, primary.id).era === event.era &&
      pin === this.#trust.key(actor) && activeAccount(sql, actor) && event.at <= Date.now() &&
      this.#trust.authorize(actor, "recordings") === true && canReadNamespace("private", this.#trust.ceiling(actor)));
    const active = this.#trust.recordingRequests(actor).filter(item => item.unit === unit && item.tx_id === tx_id);
    check(active.length === 1 && Object.keys(active[0]).length === 6 &&
      Object.keys(request).every(k => active[0][k] === request[k]));
    return row.id;
  }

  #applyRecording(session, signed, receipt) {
    const { actor, nonce, data } = signed.event;
    check(Object.keys(data).join() === "decision,digest,id,operator,reason,tx_id,unit,visibility");
    check(["approve", "reject"].includes(data.decision));
    const row = this.#recordings(session).find(item => item.id === data.id);
    check(row && row.decision === null && ["unit", "operator", "tx_id", "digest", "visibility"]
      .every(field => data[field] === row[field]));
    const { sql } = this.#authority;
    check(!sql("SELECT 1 FROM account_recording_reviews WHERE actor=? AND nonce=?", actor, nonce).length);
    sql(`INSERT INTO account_recording_reviews(id,request,unit,tx_id,decision,actor,nonce,signed)
      VALUES(?,?,?,?,?,?,?,?)`, receipt, row.id, row.unit, row.tx_id, data.decision, actor, nonce, JSON.stringify(signed));
    return { id: receipt };
  }

  // Bind an operator to one fixed aggregate. Neither the browser nor
  // the account owns the contributors, their measurements or the filter.
  async #stages(session) {
    const authorized = () => this.#access(session, "metrics") &&
      canReadNamespace("private", this.#trust.ceiling(session.id));
    check(authorized() && typeof this.#trust.stagePlan === "function");
    try {
      const plan = this.#trust.stagePlan(session.id);
      const filter = structuredClone(plan.filter === undefined ? {} : plan.filter);
      const report = await adminStages({ ...plan, filter })();
      check(authorized() && !plan.signal.aborted);
      // adminStages validated the filter. Only its category and closed
      // vocabulary of stage labels can leave the service.
      const site = filter.instance ? "instance" : filter.deployment ? "deployment" : "app";
      const selection = { site };
      for (const key of ["component", "stage", "query"])
        if (filter[key] !== undefined) selection[key] = filter[key];
      return { ...report, selection };
    } catch {
      throw Error("administration-refused");
    }
  }

  async #overview(session) {
    const contexts = this.#contexts(session);
    const prepared = await Promise.all(contexts.map(({ context }) => this.#prepare(context)));
    return this.#authority.atomic(() => {
      check(same(contexts, this.#contexts(session)));
      const policies = contexts.map(({ context, pin }, i) => ({ context, admin: pin, ...prepared[i]() }));
      const releases = this.#releases(session);
      const subjects = this.#subjects(session);
      const runs = this.#runs ? this.#releases(session, null, "runtime").map(row => this.#runs.view(row)) : [];
      const recordings = this.#recordings(session);
      check(policies.length || subjects.length || runs.length || recordings.length || this.#access(session, "catalog"));
      return { releases, policies, ...(subjects.length ? { subjects } : {}), ...(runs.length ? { runs } : {}),
        ...(recordings.length ? { recordings } : {}) };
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

  async #change(session, signed, op) {
    const { event } = signed, { data, actor, nonce } = event;
    const admission = op === "admission", runtime = op === "runtime", profile = op === "profile";
    const { id, field, value, reason, expected, kind } = data;
    const { area, operation, schema } = {
      recording: { area: "recordings", operation: "review-recording", schema: "id.recording.review/v1" },
      responses: { area: "accounts", operation: "set-response-access", schema: "id.response-access/v1" },
      profile: { area: "accounts", operation: "set-profile-visibility", schema: "id.profile.visibility/v1" },
      runtime: { area: "runtime", operation: "set-run-controls", schema: "id.run.control/v1" },
      admission: { area: kind === "ip" ? "network" : "accounts", operation: "set-login-access", schema: "id.login-access/v1" },
      curate: { area: "catalog", operation: "curate-release", schema: "id.curation/v1" },
    }[op];
    check(event.operation === operation && actor === session.id);
    check(typeof id === "string" && id.length <= 256 &&
      typeof reason === "string" && reason.trim() && reason.length <= 512 &&
      !/[\p{Cc}\p{Cs}\p{Bidi_Control}]/u.test(reason));
    check(this.#access(session, area));
    const pin = this.#trust.key(actor);
    check(await verifyControl(await key(pin), signed));
    let log;
    if (Object.hasOwn(data, "disposition")) {
      check(admission || profile || op === "responses");
      try { log = await this.#trust.prepareAccountDisposition?.(this.#authority, session, signed); }
      catch { check(false); }
      check(typeof log === "function");
    }
    const { sql, atomic } = this.#authority;
    return atomic(() => {
      check(this.#access(session, area) && pin === this.#trust.key(actor) && event.at <= Date.now());
      const primary = sql("SELECT id FROM primary_namespaces WHERE actor=?", actor)[0];
      check(primary?.id === event.namespace && catalogRoot(sql, primary.id).era === event.era);
      const receipt = graphRecord({ schema, signed }).id;
      if (op === "recording") return this.#applyRecording(session, signed, receipt);
      if (admission || profile || op === "responses") {
        const result = admission ? this.#applyAccess(session, signed, receipt) :
          profile ? this.#applyProfile(session, signed, receipt) : this.#applyResponseAccess(session, signed, receipt);
        if (log) {
          try { check(log(receipt) === true); }
          catch { check(false); }
        }
        return result;
      }
      if (runtime) {
        const [row] = this.#releases(session, id, area);
        check(row && this.#runs);
        return this.#runs.apply(row, signed, receipt);
      }
      check(Object.keys(data).join() === "expected,field,id,kind,reason,value" &&
        ["featured", "hidden"].includes(field) && typeof value === "boolean");
      const [row] = this.#releases(session, id);
      check(row && row.expected === expected && row.kind === kind && row[field] !== value);
      sql("INSERT INTO account_curations(id,release,actor,nonce,signed) VALUES(?,?,?,?,?)",
        receipt, id, actor, nonce, JSON.stringify(signed));
      const action = field === "featured" ? "feature" : "hide";
      this.#catalog.write({ id: actor, admin: true }, { op: action, id, [field]: value });
      return { id: receipt };
    });
  }

  // The host has already parsed a bounded JSON request. Neither the
  // presentation app nor any request field selects a privilege or key.
  async handle(request, input) {
    check(request.method === "POST" && request.headers.get("origin") === new URL(request.url).origin);
    const command = structuredClone(input);
    const read = command?.op === "overview" || command?.op === "stages";
    check(command && typeof command.owner === "string" &&
      Object.keys(command).sort().join() === (read ? "op,owner" : "op,owner,signed"));
    const session = await this.#accounts.sessionInfo(request);
    check(session && command.owner === session.id);
    if (command.op === "overview") return this.#overview(session);
    if (command.op === "stages") return this.#stages(session);
    if (command.op === "policy") return this.#setPolicy(session, command.signed);
    check(["curate", "admission", "runtime", "profile", "recording", "responses"].includes(command.op));
    return this.#change(session, snapshotControl(command.signed), command.op);
  }
}
