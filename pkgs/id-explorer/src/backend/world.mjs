// #32516. Private operator custody, one serialized turn per admitted
// backend/shard. Neither admission, the authority adapter nor the executor
// comes from a player. Checkpoints are opaque to the scheduler.
import { digest } from "../../graph/pack.mjs";
import { acceptsCommand, commandProfile } from "./commands.mjs";
import { runScope } from "../../player/run-metering.mjs";
import { newRunSpan, stageSource } from "../../player/run-trace.mjs";

const key = value => typeof value === "string" && /^[a-f0-9]{64}$/.test(value);
const name = value => typeof value === "string" && /^[a-z][a-z0-9_-]{0,47}$/.test(value);
const natural = n => Number.isSafeInteger(n) && n >= 0;
const positive = n => natural(n) && n > 0;
const bytes = value => new TextEncoder().encode(value).byteLength;
function check(ok) {
  if (!ok) throw Error("backend-world-refused");
}
function checkpoint(value, bound) {
  check(typeof value === "string" && value.length <= bound && bytes(value) <= bound);
  return value;
}

export function hostedWorld({ storage, pool, instance, now = Date.now, authority, executor,
  retryLeaseMs = 30000, clientLeaseMs = 300000, metering }) {
  check(positive(clientLeaseMs) && clientLeaseMs >= 1000 && clientLeaseMs <= 3600000);
  check(positive(retryLeaseMs) && retryLeaseMs <= 300000);
  const { backend, shard, region } = metering ? pool.placement(instance) : pool.reservation(instance);
  const placement = region === undefined ? {} : { region };
  const sql = (q, ...args) => storage.sql.exec(q, ...args).toArray();
  sql(`CREATE TABLE IF NOT EXISTS backend_worlds(
    backend TEXT, shard TEXT, state TEXT NOT NULL, PRIMARY KEY(backend,shard))`);
  sql(`CREATE TABLE IF NOT EXISTS backend_revoked(
    backend TEXT, version TEXT, PRIMARY KEY(backend,version))`);
  sql(`CREATE TABLE IF NOT EXISTS backend_world_callers(
    backend TEXT, shard TEXT, actor TEXT, sequence INTEGER, payload TEXT, turn INTEGER,
    PRIMARY KEY(backend,shard,actor))`);
  const read = () => sql("SELECT state FROM backend_worlds WHERE backend=? AND shard=?", backend, shard)[0]?.state;
  const clock = () => {
    const value = now();
    check(natural(value) && value <= Number.MAX_SAFE_INTEGER - 86400000);
    return value;
  };
  function permit(action, version, actor = null) {
    // A lost placement must not strand the operator's stop controls.
    if (region !== undefined && !["pause", "cancel", "revoke"].includes(action))
      check(authority.region?.(instance) === region);
    check(authority.allowed({ action, backend, shard, instance, ...placement, version, actor }) === true);
  }
  const revoked = version => sql("SELECT 1 FROM backend_revoked WHERE backend=? AND version=?", backend, version).length;
  function resolve(version) {
    check(key(version) && !revoked(version));
    const m = structuredClone(authority.admitted(backend, version));
    check(m?.backend === backend && m.version === version && key(m.artifact) &&
      m.abi === "id.backend/v1" && name(m.codec) && key(m.publisher) &&
      Array.isArray(m.clients) && m.clients.length <= 128 && m.clients.every(key) &&
      Array.isArray(m.callers) && m.callers.length <= 128 && m.callers.every(key) &&
      Array.isArray(m.effects) && m.effects.length <= 32 && m.effects.every(name) &&
      ["pure", "freeze"].includes(m.idle) && positive(m.stepMs) && m.stepMs <= 86400000 &&
      positive(m.maxSteps) && m.maxSteps <= 256 && positive(m.maxStateBytes) && m.maxStateBytes <= 65536);
    if (m.protocol !== undefined) {
      check(m.service === "isolated" && m.codec === "roc_command_snapshot" && m.origin?.route === "service-roc" &&
        !m.callers.length && m.schedule === null);
      commandProfile(m.protocol, { route: "roc", effects: m.effects, idle: m.idle });
    }
    if (m.schedule !== null) check(positive(m.schedule?.intervalMs) && m.schedule.intervalMs >= 1000 &&
      m.schedule.intervalMs <= 86400000 && key(m.schedule.review) &&
      authority.interval(m) === true);
    return m;
  }
  function load() {
    const text = read();
    check(text);
    const state = JSON.parse(text), at = clock();
    check(state.instance === instance && state.region === region && at >= state.updated);
    // A lost connection may never send leave. A client is present only
    // until its last authenticated turn expires. Older checkpoints stored
    // plain identities with no deadline, so require a fresh join for them.
    let expiredInput = false;
    const count = state.clients.length;
    state.clients = state.clients.filter(entry => {
      const legacy = typeof entry === "string";
      if (!legacy && natural(entry?.at) && natural(entry.expires) &&
          entry.at <= at && at < deadline(entry)) return true;
      const owner = legacy ? digest(new TextEncoder().encode(entry)) : entry?.owner;
      if (state.waiting && owner === state.waiting.owner) {
        state.waiting = null;
        expiredInput = true;
      }
      return false;
    });
    // Reopening the actor with a shorter retry policy can restrict a
    // pending input. A longer policy must never extend its original lease.
    if (state.waiting)
      state.waiting.expires = Math.min(state.waiting.expires, state.waiting.target + retryLeaseMs);
    return { text, state, at, expired: count !== state.clients.length, expiredInput };
  }
  function deadline(entry) {
    // A later policy change may shorten an existing lease, never extend it.
    return Math.min(entry.expires, entry.at + clientLeaseMs);
  }
  function append(state, action, at, actor = null, link = null) {
    state.history.push({ action, at, version: state.version, generation: state.generation, actor,
      ...(link ? { link } : {}) });
    if (state.history.length > 64) state.history.shift();
  }
  function save(text, state, at) {
    check(read() === text);
    state.updated = at;
    sql("INSERT OR REPLACE INTO backend_worlds VALUES(?,?,?)", backend, shard, JSON.stringify(state));
  }
  const timer = state => state.due === null ? null :
    { version: state.version, generation: state.generation, due: state.due };

  // Rollback is an explicit deployment of an earlier, still admissible
  // exact version. Never replace custody state with a guest's fresh init.
  function install(version, expected) {
    return storage.transactionSync(() => {
      permit("install", version);
      const text = read(), at = clock(), m = resolve(version);
      let state;
      if (text) {
        state = JSON.parse(text);
        check(state.instance === instance && state.region === region &&
          state.generation === expected && state.version !== version &&
          state.codec === m.codec && state.publisher === m.publisher && at >= state.updated);
        checkpoint(state.checkpoint, m.maxStateBytes);
        check(executor.compatible(m, state.checkpoint) === true);
        state.generation++;
        state.clients = [];
      } else {
        check(expected === null);
        state = { instance, ...placement, publisher: m.publisher, codec: m.codec, generation: 1,
          checkpoint: checkpoint(executor.initial(m), m.maxStateBytes), clients: [], history: [],
          lastActive: null, lastWake: null, through: at, turns: 0 };
      }
      state.waiting = null;
      state.cancelled = false;
      state.version = version;
      state.status = "ready";
      state.due = m.schedule ? at + m.schedule.intervalMs : null;
      append(state, "install", at);
      save(text, state, at);
      return { generation: state.generation, timer: timer(state) };
    });
  }

  function control(action, expected) {
    return storage.transactionSync(() => {
      const { text, state, at } = load();
      check(state.generation === expected && ["pause", "revoke", "resume", "cancel"].includes(action));
      permit(action, state.version);
      if (action === "revoke") {
        sql("INSERT OR IGNORE INTO backend_revoked VALUES(?,?)", backend, state.version);
        state.status = "revoked";
      } else if (action === "pause") {
        check(state.status === "ready");
        state.status = "paused";
      } else if (action === "resume") {
        check(state.status === "paused");
        const m = resolve(state.version);
        state.status = "ready";
        if (!state.cancelled && m.schedule) state.due = at + m.schedule.intervalMs;
      } else {
        check(state.due !== null);
        state.cancelled = true;
      }
      if (action !== "resume") state.due = null;
      if (action === "pause" || action === "revoke") {
        state.waiting = null;
        state.clients = [];
      }
      state.generation++;
      append(state, action, at);
      save(text, state, at);
      return { generation: state.generation, timer: timer(state) };
    });
  }

  function principal(m, action, state, input) {
    const actor = structuredClone(authority.caller());
    check(key(actor?.id) && key(actor.artifact));
    const identity = { kind: actor.kind, id: actor.id, artifact: actor.artifact };
    if (actor.kind === "app") check(m.clients.includes(actor.artifact));
    else {
      check(actor.kind === "backend" && action === "call" && m.callers.includes(actor.artifact));
      // The trusted transport resolves the authenticated actor. The input
      // body cannot specify a caller, source world, destination or grant.
      const link = authority.link?.(actor.id);
      check(key(link?.id) && link.actor === actor.id && link.abi === "id.backend.call/v1" &&
        link.operation === "input" && positive(link.expires) && link.expires > clock() &&
        positive(link.maxBytes) && link.maxBytes <= 1024 && typeof input.payload === "string" &&
        input.payload.length <= link.maxBytes && bytes(input.payload) <= link.maxBytes);
      const { source, target } = link;
      check(target?.backend === backend && target.shard === shard && target.instance === instance &&
        target.region === region && target.version === state.version && target.generation === state.generation);
      check(name(source?.backend) && name(source.shard) && name(source.instance) &&
        source.instance !== instance && key(source.version) && positive(source.generation));
      const raw = sql("SELECT state FROM backend_worlds WHERE backend=? AND shard=?", source.backend, source.shard)[0];
      check(raw);
      const origin = JSON.parse(raw.state);
      check(origin.region === source.region &&
        (origin.region === undefined || authority.region?.(source.instance) === origin.region));
      check(origin.status === "ready" && origin.instance === source.instance && origin.version === source.version &&
        origin.generation === source.generation && !sql("SELECT 1 FROM backend_revoked WHERE backend=? AND version=?",
          source.backend, source.version).length);
      const manifest = authority.admitted(source.backend, source.version);
      check(manifest?.backend === source.backend && manifest.version === source.version &&
        manifest.artifact === actor.artifact && manifest.abi === m.abi);
      check(authority.allowed({ action: "invoke", backend: source.backend, shard: source.shard,
        instance: source.instance, ...(origin.region !== undefined && { region: origin.region }),
        version: source.version, actor: identity }) === true);
      identity.link = { grant: link.id, version: source.version, generation: source.generation };
    }
    permit(action, m.version, identity);
    return identity;
  }

  // Private roster lookup for the host's activeSites callback. Never
  // project a checkpoint, caller, route or world name to the collector.
  function activeSite(scope, release, through) {
    const { state, at } = load();
    permit("meter", state.version);
    check(key(scope) && scope === metering.scope && natural(through) && state.updated <= through && through <= at);
    check(JSON.stringify(runScope(release)) === JSON.stringify(runScope(metering.tags)));
    if (state.status !== "ready" || state.version !== metering.version || revoked(state.version)) return null;
    const m = resolve(state.version);
    const tags = pool.meter(instance, through);
    if (!tags) return null;
    check(instance === metering.slot && m.artifact === metering.artifact &&
      JSON.stringify(tags) === JSON.stringify(runScope(metering.tags)) &&
      key(metering.instance) && positive(state.generation));
    // A new installation or resume cannot inherit samples, even at the
    // same collector timestamp as the preceding generation.
    const identity = JSON.stringify(["world/v1", metering.instance, instance, state.version, state.generation]);
    const site = stageSource({ component: "server", deployment: metering.deployment,
      instance: digest(new TextEncoder().encode(identity)).slice(-64) });
    permit("meter", state.version);
    return site;
  }

  // Resolve the same player and deployment as a join, without allocating
  // a lease, running catch-up, or returning any operator or publisher data.
  function reviewJoin() {
    const { state } = load();
    check(state.status === "ready");
    const m = resolve(state.version);
    principal(m, "join", state, {});
    return { backend, version: m.version, effects: m.effects, intervalMs: m.schedule?.intervalMs ?? null };
  }

  // A turn can run asynchronously. Every result is conditional on the
  // same exact actor, version, authority and unchanged durable predecessor.
  async function turn(action, input = {}) {
    input = structuredClone(input);
    const { text, state, at, expired, expiredInput } = load();
    check(["join", "leave", "call", "view", "wake"].includes(action));
    if (action === "wake" && (state.due === null || state.due > at || state.due !== input.due ||
        state.generation !== input.generation || state.version !== input.version)) return { status: "stale" };
    check(state.status === "ready");
    const m = resolve(state.version);
    const actor = action === "wake" ? null : principal(m, action, state, input);
    if (actor === null) permit(action, m.version);
    const who = actor && actor.kind + ":" + actor.id + ":" + actor.artifact;
    const owner = who && digest(new TextEncoder().encode(who));
    const online = state.clients.find(entry => entry.owner === owner);
    if (expired) append(state, "clients-expired", at);
    if (expiredInput || (state.waiting && state.waiting.expires <= at)) {
      state.waiting = null;
      append(state, "input-expired", at);
    }
    // Even a replacement without privileges cannot inherit an explicit
    // acknowledgment of the previous version.
    if (action === "join" && (m.effects.length || Object.hasOwn(input, "ack")) && input.ack !== m.version)
      return { status: "disclose", version: m.version, effects: m.effects };
    if (action === "leave") {
      check(online);
      state.clients = state.clients.filter(entry => entry !== online);
      if (state.waiting?.owner === owner) state.waiting = null;
      state.lastActive = at;
      append(state, "leave", at, actor.artifact);
      storage.transactionSync(() => save(text, state, at));
      return { status: "left" };
    }
    if (action === "view")
      check(m.protocol && online && actor.kind === "app" && input && typeof input === "object" &&
        !Array.isArray(input) && Object.keys(input).length === 0);
    let payload, view;
    if (action === "call") {
      check((actor.kind === "backend" || online) && positive(input.sequence) &&
        typeof input.payload === "string" && input.payload.length <= 1024 && bytes(input.payload) <= 1024);
      if (m.protocol) check(acceptsCommand(m.protocol, input.payload));
      const client = sql("SELECT * FROM backend_world_callers WHERE backend=? AND shard=? AND actor=?",
        backend, shard, who)[0];
      payload = digest(new TextEncoder().encode(input.payload));
      if (client?.sequence === input.sequence) {
        check(client.payload === payload);
        return { status: "duplicate", turn: client.turn };
      }
      check(input.sequence === (client?.sequence ?? 0) + 1);
    }
    if (action === "join" && !online) check(state.clients.length < 128);
    // An input can span several pure catch-up chunks. Reserve its place
    // and original simulation time, without storing the untrusted bytes.
    // A competing caller or alarm must not overtake the pending input.
    if (state.waiting) {
      if (action !== "call" || state.waiting.owner !== owner) return { status: "backpressure" };
      check(state.waiting.sequence === input.sequence && state.waiting.payload === payload);
    }
    const target = state.waiting?.target ?? at;
    const frozen = !!m.protocol || (m.idle === "freeze" && !state.clients.length && !state.waiting);
    const backlog = frozen ? 0 : Math.floor((target - state.through) / m.stepMs);
    const steps = Math.min(backlog, m.maxSteps);
    const through = frozen ? target : state.through + steps * m.stepMs;
    const catching = backlog > steps;
    // Keep the original deadline even on the last chunk, which clears
    // state.waiting before the transaction writes the caller sequence.
    const retryUntil = state.waiting?.expires ?? (action === "call" && catching ? at + retryLeaseMs : null);
    const event = catching || action === "join" ? null : action === "wake" ?
      { op: "interval", due: state.due } : action === "view" ? { op: "view" } : { op: "input", payload: input.payload };
    let scope, site, trace, observation;
    if (steps || event) {
      const fence = pool.reservation(instance);
      if (fence.pending) return { status: "backpressure" };
      const sequence = fence.sequence + 1;
      const reserved = pool.reserve(instance, sequence, m.budget);
      if (!reserved.ok) return { status: "capacity", reason: reserved.reason, metric: reserved.metric };
      if (metering) {
        try {
          scope = metering.scope;
          site = activeSite(scope, metering.tags, clock());
          if (site) trace = newRunSpan(metering.parent);
        } catch { /* unavailable or unauthorized */ }
      }
      let settled = false;
      try {
        const result = await executor.run(m, { checkpoint: state.checkpoint, steps, through, event },
          { instance, generation: state.generation, sequence });
        check(result.receipt?.outcome === "complete" && result.receipt.partial === false);
        if (action === "view") {
          check(result.checkpoint === state.checkpoint && typeof result.view === "string" &&
            result.view.length <= 32768 && bytes(result.view) <= 32768 && result.receipt.bandwidthBytes >= bytes(result.view));
          view = result.view;
        }
        state.checkpoint = checkpoint(result.checkpoint, m.maxStateBytes);
        pool.settle(instance, sequence, result.receipt);
        settled = true;
        if (trace) {
          try {
            observation = { stage: "turn", outcome: "complete", trace, elapsedMs: result.receipt.elapsedMs, requests: 1 };
            if (natural(result.wireBytes)) observation.transferredBytes = result.wireBytes;
          } catch { observation = undefined; }
        }
      } finally {
        // A lost operator reply is not evidence that work has stopped.
        if (!settled && !executor.held?.(instance, sequence)) pool.settle(instance, sequence);
      }
      state.turns++;
    }
    state.through = through;
    if (action === "call") {
      if (catching) state.waiting ??= { owner, sequence: input.sequence, payload, target, expires: retryUntil };
      else state.waiting = null;
    }
    if (action === "wake") {
      // Every committed wake consumes this interval, including a pure
      // catch-up chunk. Never let duplicate delivery accelerate a schedule.
      state.lastWake = at;
      state.due = at + m.schedule.intervalMs;
    } else if (!catching && actor.kind === "app") {
      const lease = { owner, at, expires: at + clientLeaseMs };
      if (online) state.clients[state.clients.indexOf(online)] = lease;
      else state.clients.push(lease);
      state.lastActive = at;
    }
    const operation = catching ? "catch-up" : action;
    const result = storage.transactionSync(() => {
      check(JSON.stringify(m) === JSON.stringify(resolve(state.version)));
      if (actor === null) permit(action, state.version);
      else check(JSON.stringify(principal(m, action, state, input)) === JSON.stringify(actor));
      // Charge completed work, but commit neither the checkpoint nor the
      // input if the reply outlived the ordering lease or the client.
      const finished = clock();
      check(finished >= at && (retryUntil === null || finished < retryUntil));
      if (actor?.kind === "app")
        check(finished < (action === "join" ? at + clientLeaseMs : deadline(online)));
      if (!catching && action === "call") sql(`INSERT OR REPLACE INTO backend_world_callers
        VALUES(?,?,?,?,?,?)`, backend, shard, who, input.sequence, payload, state.turns);
      append(state, operation, at, actor?.artifact ?? m.schedule.review, actor?.link);
      save(text, state, at);
      return { status: operation, turn: state.turns, remaining: backlog - steps, timer: timer(state),
        ...(action === "view" && { view }) };
    });
    if (actor?.kind === "app" && !catching) {
      // A failed telemetry write must not cause a committed input to replay.
      try { pool.pulse(instance, actor.id); } catch { /* no activity credit */ }
    }
    // Publish only after the durable checkpoint commits. Losing telemetry
    // must never reject a completed input or cause execution to retry.
    if (observation) {
      try {
        const current = activeSite(scope, metering.tags, clock());
        if (current?.deployment === site.deployment && current.instance === site.instance)
          Promise.resolve(metering.send(site, observation)).catch(() => {});
      } catch { /* withdrawal or failed delivery */ }
    }
    return result;
  }

  function inspect() {
    const { state, at } = load();
    permit("inspect", state.version);
    const { clients, waiting, ...snapshot } = state;
    return { ...snapshot, online: clients.length, timer: timer(state), waiting: !!waiting && waiting.expires > at };
  }
  return Object.freeze({ install, control, turn, reviewJoin, inspect, ...(metering && { activeSite }) });
}
