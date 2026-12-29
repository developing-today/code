// #32516. An existing client/build admission proves the bytes and their
// provenance. Only this separate server policy can authorize a backend.
import { digest } from "../../graph/pack.mjs";
import { admit, runIsolated } from "../../player/isolation/sandbox.mjs";
import { acceptsCommand, commandProfile } from "./commands.mjs";

const utf8 = new TextEncoder();
const key = value => typeof value === "string" && /^[a-f0-9]{64}$/.test(value);
const ref = value => typeof value === "string" && /^content\/raw-blake3-256\.[a-f0-9]{64}$/.test(value);
const token = value => typeof value === "string" && /^[a-z][a-z0-9_-]{0,47}$/.test(value);
const text = value => typeof value === "string" && value.trim() && value.length <= 2048 &&
  !/[\p{Cc}\p{Cs}\p{Bidi_Control}]/u.test(value);
const code = obj => digest(utf8.encode(JSON.stringify(obj))).slice(-64);
const hash = async bytes => Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)),
  byte => byte.toString(16).padStart(2, "0")).join("");
function check(ok) {
  if (!ok) throw Error("backend-admission-refused");
}
function identifiers(values, validate = key, limit = 64) {
  check(Array.isArray(values) && values.length <= limit);
  const ids = [...values];
  check(new Set(ids).size === ids.length && ids.every(validate));
  return ids.sort();
}
function range(n, low, high) {
  check(Number.isSafeInteger(n) && n >= low && n <= high);
  return n;
}
function limits({ timeMs, fuel, memoryBytes, bandwidthBytes }) {
  check(memoryBytes % 65536 === 0);
  return { timeMs: range(timeMs, 1, 60000), fuel: range(fuel, 1, 1e10),
    memoryBytes: range(memoryBytes, 65536, 64 << 20), bandwidthBytes: range(bandwidthBytes, 1, 4 << 20) };
}

export function backendAdmissions({ storage, pool, host }) {
  const sql = (query, ...args) => storage.sql.exec(query, ...args).toArray();
  sql(`CREATE TABLE IF NOT EXISTS backend_evidence(
    publisher TEXT, id TEXT, bytes BLOB NOT NULL, PRIMARY KEY(publisher,id))`);
  sql(`CREATE TABLE IF NOT EXISTS backend_candidates(version TEXT PRIMARY KEY, publisher TEXT, manifest TEXT,
    submission TEXT, status TEXT, reviewer TEXT, reason TEXT, initial TEXT)`);
  sql(`CREATE TABLE IF NOT EXISTS backend_restore_trials(version TEXT, checkpoint TEXT,
    PRIMARY KEY(version,checkpoint))`);
  // The world host and admission host share this private revocation fence.
  sql(`CREATE TABLE IF NOT EXISTS backend_revoked(
    backend TEXT, version TEXT, PRIMARY KEY(backend,version))`);
  const principal = (action, backend) => {
    const actor = host.principal();
    check(key(actor) && host.allowed(actor, action, backend) === true);
    return actor;
  };
  const candidate = version => {
    check(key(version));
    const row = sql("SELECT * FROM backend_candidates WHERE version=?", version)[0];
    check(row);
    const manifest = JSON.parse(row.manifest);
    check(manifest.version === version && manifest.publisher === row.publisher);
    return { ...row, manifest, submission: JSON.parse(row.submission) };
  };
  function upload(input) {
    const actor = principal("upload", null);
    check(input instanceof Uint8Array && input.length > 0 && input.length <= 512 * 1024);
    const bytes = new Uint8Array(input), id = digest(bytes);
    storage.transactionSync(() => {
      if (sql("SELECT 1 FROM backend_evidence WHERE publisher=? AND id=?", actor, id).length) return;
      const [usage] = sql("SELECT count(*) AS n,coalesce(sum(length(bytes)),0) AS nbytes FROM backend_evidence WHERE publisher=?", actor);
      check(usage.n < 64 && usage.nbytes + bytes.length <= 8 * 1024 * 1024);
      sql("INSERT INTO backend_evidence VALUES(?,?,?)", actor, id, bytes);
    });
    return id;
  }

  async function signed(backend, publisher, artifact) {
    // Reacquire signed bytes on each invocation. The isolated build service
    // can refresh expiring attestations without changing the server pin.
    const source = await host.artifact(backend, publisher, artifact);
    check(source?.bytes instanceof Uint8Array && source.bytes.length <= 8 << 20 &&
      source.signature instanceof Uint8Array && source.signature.length === 64);
    const envelope = { bytes: new Uint8Array(source.bytes), record: source.record,
      signature: new Uint8Array(source.signature) };
    const sandbox = host.sandbox(backend);
    const user = await admit(envelope, sandbox, new AbortController().signal);
    const claim = JSON.parse(envelope.record);
    check(user.buildSha256 === artifact && await hash(envelope.bytes) === artifact &&
      host.owns(publisher, backend, claim.publisher, claim.app) === true);
    check(claim.priv.noAdditional === true && !claim.priv.canAskFor.length &&
      claim.priv.askedFor.every(row => row.op === "time.tick") && claim.priv.askedFor.length <= 1 &&
      user.allowed.length === claim.priv.askedFor.length);
    const effects = user.allowed.length ? ["clock"] : [];
    const libraries = claim.libraries.map(({ id, sha256 }) => ({ id, sha256 }));
    const origin = { route: claim.route, publisher: user.publisher, app: user.app,
      ...(claim.route === "service-roc" ? { build: claim.build, source: claim.source, compiler: claim.compiler } :
        { approval: claim.approval }), effects, libraries };
    return { origin, envelope, sandbox };
  }

  function accessScope(form) {
    const { backend, artifact, route, abi, idle } = form;
    check(token(backend) && key(artifact) && ["roc", "wasm"].includes(route) &&
      abi === "id.backend/v1" && ["freeze", "pure"].includes(idle));
    const clients = identifiers(form.clients), callers = identifiers(form.callers);
    check(clients.length > 0);
    return { backend, artifact, route, abi, clients, callers, idle, stepMs: range(form.stepMs, 1, 86400000),
      maxSteps: range(form.maxSteps, 1, 128),
      interval: form.intervalMs === null ? null : range(form.intervalMs, 1000, 86400000) };
  }
  function disclosure(publisher, origin, scope, protocol) {
    const { callers, interval, route, idle } = scope;
    const effects = [...origin.effects];
    if (origin.libraries.length) effects.push("dependency");
    if (callers.length) effects.push("backend-call");
    if (interval !== null) effects.push("interval");
    const profile = commandProfile(protocol, { route, effects, idle });
    const id = code({ schema: "id.backend.disclosure/v1", publisher, origin, scope, protocol: profile });
    return { id, effects, pins: origin.libraries, callers, interval, ...(profile && { protocol: profile }) };
  }
  async function describe(input) {
    const form = structuredClone(input), scope = accessScope(form);
    const { backend, artifact, route } = scope;
    const publisher = principal("publish", backend);
    const { origin } = await signed(backend, publisher, artifact);
    check((route === "roc") === (origin.route === "service-roc") && publisher === principal("publish", backend));
    return disclosure(publisher, origin, scope, form.protocol);
  }

  // The client signature cannot authorize a raw command or reading a view.
  // Recheck both source custody and the operator's exact scope at every use.
  function commands(m, source) {
    if (m.protocol) check(host.commands?.(structuredClone({ backend: m.backend, publisher: m.publisher,
      source, artifact: m.artifact, origin: m.origin, clients: m.clients, protocol: m.protocol })) === true);
  }

  async function submit(input) {
    const form = structuredClone(input), scope = accessScope(form);
    const { backend, route, abi, artifact, clients, callers, idle, stepMs, maxSteps, interval } = scope;
    const { source, sourceLicense, license, ownership, whyWasm, whyLicense, whySafe, affirmation, justification } = form;
    check(ref(source) && text(sourceLicense) && text(license) &&
      ["owned", "licensed", "doubtful"].includes(ownership) && (route !== "wasm" || text(whyWasm)));
    const publisher = principal("publish", backend);
    const proof = identifiers(form.proof, ref, 16);
    const additional = () => ownership === "doubtful" || host.license(sourceLicense) !== true || host.license(license) !== true;
    const { origin } = await signed(backend, publisher, artifact);
    check((route === "roc") === (origin.route === "service-roc"));
    const extra = additional();
    if (extra) check(text(whyLicense) && text(whySafe) && affirmation === true);
    const { effects, id: acknowledged, protocol } = disclosure(publisher, origin, scope, form.protocol);
    const privileged = effects.length > 0;
    check(!privileged || (text(justification) && form.acknowledged === acknowledged));
    const submission = { source, sourceLicense, license, ownership, proof,
      ...(route === "wasm" ? { whyWasm } : {}), ...(extra ? { whyLicense, whySafe, affirmation } : {}),
      ...(privileged ? { justification, acknowledged } : {}) };
    const plan = { backend, publisher, artifact, abi,
      ...(protocol ? { protocol, codec: "roc_command_snapshot" } : { codec: "roc_snapshot" }),
      service: "isolated", origin, effects, clients, callers, idle, stepMs, maxSteps,
      maxStateBytes: 32768, budget: limits(host.budget(backend)) };
    const version = code({ schema: "id.server.request/v1", plan, interval, submission });
    const manifest = { ...plan, version, schedule: interval === null ? null : { intervalMs: interval, review: version } };
    const status = route === "wasm" || privileged || extra ? "pending" : "accepted";
    return storage.transactionSync(() => {
      check(publisher === principal("publish", backend) && additional() === extra &&
        host.source(publisher, source, artifact, origin) === true);
      commands(manifest, source);
      for (const id of proof)
        check(sql("SELECT 1 FROM backend_evidence WHERE publisher=? AND id=?", publisher, id).length);
      sql(`INSERT OR IGNORE INTO backend_candidates(version,publisher,manifest,submission,status)
        VALUES(?,?,?,?,?)`, version, publisher, JSON.stringify(manifest), JSON.stringify(submission), status);
      return { version, reference: "content/raw-blake3-256." + version,
        status: candidate(version).status, effects: manifest.effects };
    });
  }

  function review(version, decision, reason) {
    const row = candidate(version), reviewer = principal("review", row.manifest.backend);
    check(reviewer !== row.publisher);
    if (decision === undefined) return { version, status: row.status, manifest: row.manifest, form: row.submission };
    check(["accepted", "rejected"].includes(decision) && text(reason));
    return storage.transactionSync(() => {
      check(reviewer === principal("review", row.manifest.backend));
      check(sql(`UPDATE backend_candidates SET reviewer=?,reason=?,status=?
        WHERE version=? AND status='pending' RETURNING version`, reviewer, reason, decision, version).length === 1);
      return { version, status: decision };
    });
  }

  function evidence(version, id) {
    const row = candidate(version);
    check(principal("review", row.manifest.backend) !== row.publisher && row.submission.proof.includes(id));
    const [entry] = sql("SELECT bytes FROM backend_evidence WHERE publisher=? AND id=?", row.publisher, id);
    const bytes = new Uint8Array(entry.bytes);
    check(digest(bytes) === id);
    return bytes;
  }

  // The historical reviewer decision is not a current grant. Revalidate
  // the same immutable request for release, preparation and every execution,
  // including a returned worker result or a retained operator manifest.
  function active(m, row = candidate(m.version)) {
    const { version, schedule, ...plan } = m;
    const { backend, artifact, publisher, origin } = plan;
    const { submission } = row, interval = schedule?.intervalMs ?? null;
    check(row.status === "accepted" && JSON.stringify(row.manifest) === JSON.stringify(m) &&
      (schedule === null || schedule.review === version) &&
      code({ schema: "id.server.request/v1", plan, interval, submission }) === version &&
      host.current(publisher, backend, version) === true &&
      host.owns(publisher, backend, origin.publisher, origin.app) === true &&
      host.source(publisher, submission.source, artifact, origin) === true);
    if (origin.libraries.length) {
      const { pins } = host.sandbox(backend);
      check(origin.libraries.every(pin => pins?.get(pin.id) === pin.sha256));
    }
    commands(m, submission.source);
    check(!sql("SELECT 1 FROM backend_revoked WHERE backend=? AND version=?", backend, version).length);
    return row;
  }
  function admitted(backend, version) {
    const row = candidate(version);
    check(row.manifest.backend === backend && active(row.manifest, row).initial !== null);
    return row.manifest;
  }

  // Private publisher-side lookup. This never prepares or installs a world.
  function permitsRelease(reference, publisher, client) {
    check(ref(reference) && key(publisher) && key(client));
    const row = candidate(reference.slice(-64));
    check(row.manifest.publisher === publisher && row.manifest.clients.includes(client) &&
      active(row.manifest, row).initial !== null);
    return true;
  }

  // id.backend/v1 is a narrow server protocol over the isolated Wasm ABI.
  // Pure simulation steps are data. They never replay live host effects.
  async function execute(m, checkpoint, events) {
    active(m);
    const { origin, envelope, sandbox } = await signed(m.backend, m.publisher, m.artifact);
    check(JSON.stringify(origin) === JSON.stringify(m.origin));
    active(m);
    const actions = checkpoint === null ? [] : [{ op: "restore", text: checkpoint }];
    const view = m.protocol && events[0]?.op === "view";
    if (m.protocol) {
      check(events.length <= 1);
      if (view) actions.push({ op: "view" });
      else if (events.length) {
        const [{ op, payload }] = events;
        check(op === "input" && acceptsCommand(m.protocol, payload));
        actions.push({ op: "input", participant: 1, text: payload });
      }
    } else {
      for (const message of events) actions.push({ op: "input", participant: 1, text: JSON.stringify(message) });
    }
    actions.push({ op: "snapshot" });
    const { memoryBytes, ...budget } = m.budget;
    const wire = actions.reduce((sum, row) => sum + (row.text ? utf8.encode(row.text).length : 0), 0);
    check(wire <= budget.bandwidthBytes);
    const outcome = await runIsolated({ ...envelope, actions }, {
      authority: sandbox.authority, status: sandbox.status, pins: sandbox.pins, grants: sandbox.grants,
      createWorker: sandbox.createWorker, releaseSignal: sandbox.releaseSignal,
      budget: { ...budget, source: "backend", pages: memoryBytes / 65536, effects: 0 },
    });
    check(outcome.ok && outcome.results.length === (view ? 2 : 1));
    const result = outcome.results.at(-1);
    const display = view ? outcome.results[0] : "";
    check(typeof display === "string" && utf8.encode(display).length <= 32768 && (!view || result === checkpoint));
    check(typeof result === "string" && utf8.encode(result).length <= m.maxStateBytes);
    const bandwidthBytes = wire + utf8.encode(result).length + utf8.encode(display).length;
    check(bandwidthBytes <= budget.bandwidthBytes);
    active(m);
    return { checkpoint: result, ...(view && { view: display }), receipt: { ...outcome.metering, bandwidthBytes } };
  }

  // Only a metered round-trip through the actual isolated worker makes
  // an approved candidate installable. Failure leaves any prior world live.
  async function prepare(version, instance, previous = null) {
    const m = candidate(version).manifest;
    const actor = principal("prepare", m.backend);
    check(previous === null || typeof previous === "string" && utf8.encode(previous).length <= m.maxStateBytes);
    async function run(checkpoint) {
      check(actor === principal("prepare", m.backend));
      active(m);
      const fence = pool.reservation(instance);
      check(fence.backend === m.backend && !fence.pending);
      const seq = fence.sequence + 1;
      check(pool.reserve(instance, seq, m.budget).ok);
      let settled = false;
      try {
        const result = await execute(m, checkpoint, []);
        pool.settle(instance, seq, result.receipt);
        settled = true;
        return result.checkpoint;
      } finally {
        if (!settled) pool.settle(instance, seq);
      }
    }
    const initial = await run(null), restore = previous ?? initial;
    check(await run(restore) === restore);
    return storage.transactionSync(() => {
      check(actor === principal("prepare", m.backend));
      const row = active(m);
      check(row.initial === null || row.initial === initial);
      sql("UPDATE backend_candidates SET initial=? WHERE version=?", initial, version);
      sql("INSERT OR IGNORE INTO backend_restore_trials VALUES(?,?)", version, code(restore));
      return { version, ready: true };
    });
  }

  const executor = Object.freeze({
    initial(m) { const row = active(m); check(row.initial !== null); return row.initial; },
    compatible(m, checkpoint) {
      active(m);
      return !!sql("SELECT 1 FROM backend_restore_trials WHERE version=? AND checkpoint=?", m.version, code(checkpoint)).length;
    },
    run(m, { checkpoint, steps, through, event }) {
      check(Number.isSafeInteger(steps) && steps >= 0 && steps <= m.maxSteps && (!m.protocol || steps === 0));
      const events = Array.from({ length: steps }, (_, i) =>
        ({ op: "step", through: through - (steps - i - 1) * m.stepMs }));
      if (event) events.push(event);
      return execute(m, checkpoint, events);
    },
  });
  return Object.freeze({ upload, describe, submit, review, evidence, admitted, permitsRelease, prepare, executor });
}
