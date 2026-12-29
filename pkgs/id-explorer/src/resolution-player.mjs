// #32435. An opt-in private host for a pinned, import-free release with
// one named data read. No guest, upload or HTTP caller supplies authority,
// a target, a consent decision, a run ID or a competition registration.
import { canonicalRunJson as text, RunSession, sha256HexSync, verifyRunTranscript } from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { parseTickIntervals, WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { digest } from "../graph/pack.mjs";
import { MAX_ANSWER, validGraphRequest } from "../player/graph-read.mjs";
import { splitName } from "./graph-names.mjs";
import { alteredResolution, NamespaceOverrides } from "./namespace-overrides.mjs";
import { stableId } from "./namespace-registry.mjs";
import { scoreBoards } from "./score-boards.mjs";

const same = (a, b) => text(a) === text(b);
const summary = ({ id, target, binding, altered, rule, reason }) =>
  ({ ledger: id, target, binding, altered, rule, reason });

function check(ok) {
  if (!ok) throw Error("Private resolution unavailable");
}

export function resolutionPlayer({ authority, trust, takedowns, owner, app, device, profile, module,
  allowed, records, held, consent, current, strengthen, clock = Date.now }) {
  profile = structuredClone(profile);
  const { release, graph, input } = profile, { sql } = authority;
  const [{ role, args, ref }] = graph;
  const name = splitName(args.name);
  check(graph.length === 1 && name && !Object.hasOwn(args, "version") &&
    typeof owner === "string" && module instanceof WebAssembly.Module && !WebAssembly.Module.imports(module).length);
  const active = () => allowed() === true;
  const nameId = digest(new TextEncoder().encode(name.path));
  const inspect = ({ target, namespace, binding }) => takedowns.inspect({ target, namespace, binding, nameId });
  const local = (target, id, purpose, event) => {
    check(active() && event.target === target && event.scope.name === name.path &&
      event.scope.context === "play" && stableId.test(event.scope.namespace) && stableId.test(event.binding));
    const status = takedowns.local(target, trust.local(target, id, purpose));
    // Replay uses the exact signed coordinates. Never resolve the name
    // again to determine whether its recorded binding can earn rank.
    return inspect({ target, namespace: event.scope.namespace, binding: event.binding }).eligible === true ?
      status : { ...status, retracted: true, publishable: false };
  };
  const archive = new NamespaceOverrides(authority, { historical: trust.historical, local });
  // The private transcript remains in the host's archive. Keep only the
  // immutable association and its evidence commitment in the authority.
  sql(`CREATE TABLE IF NOT EXISTS namespace_run_resolutions(
    owner TEXT NOT NULL, run TEXT NOT NULL, ledger TEXT UNIQUE NOT NULL,
    scope TEXT NOT NULL, evidence TEXT NOT NULL, PRIMARY KEY(owner,run))`);
  for (const op of ["UPDATE", "DELETE"]) sql(`CREATE TRIGGER IF NOT EXISTS immutable_namespace_run_${op}
    BEFORE ${op} ON namespace_run_resolutions BEGIN SELECT RAISE(ABORT,'immutable run resolution'); END`);
  const scope = text({ app, device, release, input, role, args, ref });
  function link(runId) {
    check(active());
    const row = sql(`SELECT r.ledger,r.evidence,l.record FROM namespace_run_resolutions r
      JOIN namespace_resolution_ledgers l ON l.id=r.ledger
      WHERE r.owner=? AND r.run=? AND r.scope=?`, owner, runId, scope)[0];
    check(row);
    const { event } = JSON.parse(row.record);
    check(trust.historical(event.key, event.issued, row.ledger) === true);
    return { ...row, event, ...JSON.parse(row.evidence) };
  }

  function material({ target, binding }) {
    const { bytes, version } = held(target, binding);
    check(bytes instanceof Uint8Array && bytes.length <= MAX_ANSWER && digest(bytes) === target &&
      (version === null || typeof version === "string" && validGraphRequest({ name: args.name, version })));
    return { bytes: new Uint8Array(bytes), binding, version, encoding: "utf8", via: "kept" };
  }

  function fresh(result) {
    const status = local(result.target, result.id, "replay", result.receipt.event);
    check(status?.eligible === true && status.held === true && status.safe === true && status.retracted === false);
    return material(result);
  }

  async function start(confirm) {
    check(active());
    // Only fresh resolution consults the authenticated catalog's permanent
    // primary claim. Never provision an account from a guest-supplied name.
    const namespace = stableId.test(name.namespace) ? name.namespace :
      sql("SELECT id FROM primary_namespaces WHERE actor=?", name.namespace)[0]?.id;
    check(stableId.test(namespace));
    const query = { namespace, name: name.path };
    const permission = structuredClone(consent());
    check(permission?.privateArchive === true && typeof permission.publicGraph === "boolean" && !permission.replicate);
    const authorized = () => active() && same(permission, consent());
    const seed = crypto.getRandomValues(new BigUint64Array(1))[0];
    const guest = await WebWasmApp.fromModule(module, seed, release);
    check(authorized());
    const runId = crypto.randomUUID();
    const run = new RunSession({ ...release, runId, clock, guest, seed, settings: profile.defaults,
      consent: { privateArchive: true, publicGraph: permission.publicGraph } });
    run.start();
    const calls = run.issueEffects(request => request.cap === "graph.get" && same(request.args, args));
    check(calls.length === 1 && run.frames.length === 2);
    const snapshot = structuredClone(records());
    const candidates = new Map();
    const live = new NamespaceOverrides(authority, {
      ...trust, local, takedown: inspect,
      eligible(row, request) {
        // rankNamespaces projects the binding without repeating the path.
        // The host verifies its exact path against the scoped request.
        if (!authorized() || !same(snapshot, records()) || row.namespace !== namespace ||
          (row.name !== undefined && row.name !== query.name) ||
          trust.eligible(row, request) !== true) return false;
        candidates.set(row.binding, { target: row.target, version: row.version || null });
        return true;
      },
      confirm: async change => authorized() && await confirm({ ...change, name: args.name }) === true && authorized(),
    });
    const result = await live.resolve({ app, device, user: owner, query, context: "play", records: snapshot });
    const { target, binding, receipt: { event } } = result;
    check(authorized() && same(snapshot, records()) && trust.historical(event.key, event.issued, result.id) === true);
    const { bytes, version, encoding, via } = fresh(result);
    check(same(candidates.get(binding), { target, version }));
    const data = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
    // Resolver confirmation and the final host-side policy check both
    // precede the first and only delivery of the answer to this guest.
    calls[0].resolve({ ref: target, data, size: bytes.length, encoding, name: args.name, version, via });
    const effect = { role, issue: 2, completion: 3, object: target, ref: target, binding, version, via };
    const guard = () => { check(authorized() && fresh(result).version === version); };
    return Object.freeze({
      view() { guard(); return guest.view(); },
      input(value) { guard(); run.input(value); },
      tick(...values) { guard(); run.tick(...values); },
      finish() {
        guard();
        run.end();
        const { header, frames } = run.exportBundle();
        check(!run.truncated && frames.at(-1).kind === "end" && frames[2].payload.effect.op === "resolve");
        // Use the same minimal end frame as the score verifier. The guest's
        // own result is not evidence. The validator computes it independently.
        delete frames.at(-1).payload.app_result;
        const bundle = { header, frames };
        const evidence = text({ digest: sha256HexSync(text(bundle)), effect });
        sql("INSERT INTO namespace_run_resolutions(owner,run,ledger,scope,evidence) VALUES(?,?,?,?,?)",
          owner, runId, result.id, scope, evidence);
        return { runId, ...summary(result), bundle };
      },
    });
  }

  async function replay(stored) {
    const { header, frames } = structuredClone(stored);
    const row = link(header.runId);
    check(row.digest === sha256HexSync(text({ header, frames })));
    const result = await archive.replay(row.ledger);
    const view = { ...summary(result), originalRule: result.trace.originalRule, runId: header.runId,
      retracted: result.retracted, replayed: false, missing: result.trace.missing };
    function permitted() {
      const status = local(result.target, row.ledger, "replay", row.event);
      check(status?.eligible === true && status.retracted === result.retracted &&
        trust.historical(row.event.key, row.event.issued, row.ledger) === true);
      if (status.safe !== true || status.held !== true) return false;
      try { return material(result).version === row.effect.version; } catch { return false; }
    }
    if (!permitted() || !result.runnable) return view;
    const replayed = await verifyRunTranscript({ header, frames, format: header.format }, {
      expectedBuildSha256: release.buildSha256, parseTickIntervals, requireEffects: true, maxSteps: 4096, yieldAsync: false,
      createGuest: async seed => {
        const guest = await WebWasmApp.fromModule(module, seed, release);
        check(permitted());
        return guest;
      },
    });
    check(permitted() && replayed.ok && replayed.verified && replayed.ended && replayed.status === "verified");
    return { ...view, replayed: true, finalStateHash: replayed.finalStateHash };
  }

  const defaultOverride = event => profile.publishedDefault && event.target === ref && alteredResolution(event);

  // The board asks again before and after signing and for each standings
  // read. No cached "verified" result outlives a local withdrawal.
  function eligible(facts) {
    check(active() && facts.owner === owner && facts.input === input && same(facts.release, release) &&
      current(structuredClone(facts)) === true);
    const permission = consent();
    check(permission?.privateArchive === true && permission.publicGraph === true && !permission.replicate);
    const row = link(facts.runId), { target, binding } = row.event;
    const status = local(target, row.ledger, "check", row.event);
    check(status?.eligible === true && status.held === true && status.safe === true && status.retracted === false &&
      status.authoritative === true && status.publishable === true &&
      material(row.event).version === row.effect.version && row.effect.ref === target && row.effect.binding === binding &&
      // A same-bytes override must not leak onto a published default board.
      !defaultOverride(row.event) &&
      (facts.result === undefined || facts.result === row.digest) &&
      (facts.role === undefined || facts.role === role && same(facts.args, args)) &&
      (facts.issue === undefined || facts.issue === row.effect.issue && facts.completion === row.effect.completion) &&
      (facts.effect === undefined || same(facts.effect, row.effect)));
  }
  const competition = scoreBoards({
    profiles: [profile], strengthen,
    current(facts) {
      try { eligible(facts); return true; } catch { return false; }
    },
    async read(facts) {
      const row = link(facts.runId);
      const exact = await archive.replay(row.ledger, "check");
      check(active() && exact.publishable && exact.target === row.effect.ref && exact.binding === row.effect.binding);
      return material(exact);
    },
  });
  // Adapt a trusted input loop and private archive to mountResolutionPlay.
  // Only summaries cross the host UI boundary. No evidence, keys or
  // eligibility inputs are exposed to the guest or chosen by the browser.
  function controls({ drive, save, load, verify }) {
    async function play(confirm) {
      let session;
      try { session = await start(confirm); }
      catch (error) {
        if (error.code === "declined") return null;
        throw error;
      }
      await drive({ view: session.view, input: session.input, tick: session.tick });
      const { bundle, ...view } = session.finish();
      await save(owner, view.runId, bundle);
      check(active());
      return view;
    }
    async function recorded(runId) {
      const row = link(runId);
      const bundle = await load(owner, runId);
      check(active() && bundle?.header.runId === runId && row.digest === sha256HexSync(text(bundle)));
      return bundle;
    }
    async function score(runId) {
      const result = await verify(owner, runId, await recorded(runId));
      const row = link(runId), { event, ledger } = row;
      const status = local(event.target, ledger, "check", event);
      check(status?.eligible === true && typeof status.retracted === "boolean");
      const receipt = result.receipt;
      const verified = result.verified === true && !defaultOverride(event) &&
        !status.retracted && status.safe === true && status.held === true &&
        status.authoritative === true && status.publishable === true && receipt?.runId === runId &&
        receipt.playerId === owner && receipt.evidenceSha256 === row.digest &&
        Number.isSafeInteger(receipt.score) && receipt.score >= 0;
      return { verified, retracted: status.retracted, ...(verified ? { points: receipt.score } : {}) };
    }
    return Object.freeze({ play, replay: async runId => replay(await recorded(runId)), ...(verify ? { score } : {}) });
  }
  return Object.freeze({ start, replay, competition, controls });
}
