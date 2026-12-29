// #32514. The private operator owns one actor for the entire capacity
// pool. A slot is a pre-authorized (backend, host, shard, instance) binding.
// A caller cannot raise a ceiling, mint a slot or supply the clock.
import { runObservation, runScope } from "../../player/run-metering.mjs";

const metrics = ["fuel", "timeMs", "memoryBytes", "bandwidthBytes"];
const tag = value => typeof value === "string" && /^[a-z][a-z0-9_-]{0,47}$/.test(value);
const opaque = value => typeof value === "string" && /^[a-f0-9]{64}$/.test(value);
const natural = n => Number.isSafeInteger(n) && n >= 0;
const vector = f => Object.fromEntries(metrics.map(key => [key, f(key)]));
const zero = () => vector(() => 0);
function check(ok) {
  if (!ok) throw Error("backend-capacity-refused");
}
function exact(row, keys) {
  check(row && !Array.isArray(row) && Object.keys(row).length === keys.length &&
    keys.every(key => Object.hasOwn(row, key)));
}
function resources(row, allowZero = false) {
  exact(row, metrics);
  check(metrics.every(key => natural(row[key]) && row[key] <= 2 ** 40 && (allowZero || row[key] > 0)));
  return vector(key => row[key]);
}
const add = (a, b) => vector(key => a[key] + b[key]);
const over = (a, b) => metrics.find(key => a[key] > b[key]);
const order = (a, b) => a < b ? -1 : a > b ? 1 : 0;

function configuration(policy) {
  const p = structuredClone(policy);
  exact(p, ["windowMs", "recentMs", "pulseMs", "maxPlayers", "capacity", "budgets", "slots"]);
  for (const n of [p.windowMs, p.recentMs, p.pulseMs]) check(natural(n) && n > 0 && n <= 86400000);
  check(p.recentMs >= p.pulseMs && p.recentMs <= 256 * p.pulseMs);
  check(natural(p.maxPlayers) && p.maxPlayers > 0 && p.maxPlayers <= 512);
  check(Array.isArray(p.budgets) && p.budgets.length > 0 && p.budgets.length <= 64);
  check(Array.isArray(p.slots) && p.slots.length > 0 && p.slots.length <= 256);
  const names = new Set(), slots = new Set();
  p.capacity = resources(p.capacity);
  for (const budget of p.budgets) {
    exact(budget, ["backend", "base", "increment", "hard"]);
    check(tag(budget.backend) && !names.has(budget.backend));
    names.add(budget.backend);
    budget.base = resources(budget.base);
    budget.increment = resources(budget.increment, true);
    budget.hard = resources(budget.hard);
    check(!over(budget.base, budget.hard) && !over(budget.hard, p.capacity));
  }
  for (const slot of p.slots) {
    const fields = ["instance", "backend", "shard", "host", "ceiling", "tags"];
    if (Object.hasOwn(slot, "region")) {
      check(tag(slot.region));
      fields.push("region");
    }
    exact(slot, fields);
    check([slot.instance, slot.backend, slot.shard, slot.host].every(tag) &&
      !slots.has(slot.instance) && names.has(slot.backend));
    slots.add(slot.instance);
    slot.ceiling = resources(slot.ceiling);
    check(!over(slot.ceiling, p.budgets.find(b => b.backend === slot.backend).hard));
    slot.tags = runScope(slot.tags);
  }
  return p;
}

// Fixed service windows. Already consumed resources are never refunded by
// pausing a backend. Only *future demand* can be shed. Measure pressure in
// multiples of each resource's own capacity, never a sum of unlike units.
function choose(rows, capacity) {
  const paused = new Map();
  let projected = rows.reduce((sum, row) => add(sum, add(row.used, row.demand)), zero());
  for (;;) {
    const metric = metrics.filter(key => projected[key] > capacity[key])
      .sort((a, b) => projected[b] / capacity[b] - projected[a] / capacity[a])[0];
    if (!metric) return paused;
    const score = row => row.used[metric] + row.demand[metric] - row.soft[metric];
    const [first] = rows.filter(row => !paused.has(row.backend) && row.demand[metric] > 0)
      .sort((a, b) => Math.max(0, score(b)) - Math.max(0, score(a)) ||
        b.demand[metric] - a.demand[metric] || order(a.backend, b.backend));
    check(first);
    paused.set(first.backend, { metric, excess: Math.max(0, score(first)) });
    projected = vector(key => projected[key] - first.demand[key]);
  }
}

export function backendCapacity({ storage, policy, allowed, now = Date.now }) {
  const p = configuration(policy);
  const policyText = JSON.stringify(p);
  const sql = (query, ...args) => storage.sql.exec(query, ...args).toArray();
  const permit = (role, slot) => check(allowed(role, slot?.instance ?? null, slot?.backend ?? null) === true);
  const lookup = instance => {
    const slot = p.slots.find(row => row.instance === instance);
    check(slot);
    return slot;
  };
  storage.transactionSync(() => {
    sql("CREATE TABLE IF NOT EXISTS backend_pool(id INTEGER PRIMARY KEY, policy TEXT, state TEXT)");
    const existing = sql("SELECT policy FROM backend_pool WHERE id=1")[0];
    if (existing) return check(existing.policy === policyText);
    permit("initialize");
    const state = { at: 0, window: 0, generation: 0, history: [],
      slots: p.slots.map(() => ({ demand: zero(), sequence: 0, pending: null })),
      apps: p.budgets.map(() => ({ used: zero(), pause: null })) };
    sql("INSERT INTO backend_pool VALUES(1,?,?)", policyText, JSON.stringify(state));
    sql(`CREATE TABLE backend_activity(backend TEXT, player TEXT, last INTEGER, pulses TEXT,
      PRIMARY KEY(backend,player))`);
    sql("CREATE INDEX backend_expiry ON backend_activity(last)");
  });

  function activity(backend, at) {
    const rows = sql("SELECT last,pulses FROM backend_activity WHERE backend=?", backend);
    let playerMs = 0, concurrent = 0;
    for (const row of rows) {
      if (row.last + p.pulseMs > at) concurrent++;
      for (const start of JSON.parse(row.pulses))
        playerMs += Math.max(0, Math.min(at, start + p.pulseMs) - Math.max(start, at - p.recentMs));
    }
    return { distinct: rows.filter(row => row.last > at - p.recentMs).length, concurrent, playerMs };
  }

  function summarize(state) {
    return p.budgets.map(({ backend, base, increment, hard }, index) => {
      const recent = activity(backend, state.at);
      const points = recent.distinct + recent.concurrent + Math.floor(recent.playerMs / p.recentMs);
      const soft = vector(key => Math.min(hard[key], base[key] + increment[key] * points));
      const requested = p.slots.reduce((sum, slot, i) =>
        slot.backend === backend ? add(sum, state.slots[i].demand) : sum, zero());
      const demand = vector(key => Math.min(requested[key], hard[key] - state.apps[index].used[key]));
      return { backend, ...state.apps[index], demand, soft, recent };
    });
  }

  function audit(state, event) {
    state.history.push({ ...event, at: state.at });
    if (state.history.length > 128) state.history.shift();
  }

  function balance(state) {
    const paused = choose(summarize(state), p.capacity);
    for (const [backend, reason] of paused) {
      const app = state.apps[p.budgets.findIndex(row => row.backend === backend)];
      if (app.pause?.metric === reason.metric) continue;
      const generation = ++state.generation;
      check(natural(generation));
      app.pause = { ...reason, generation };
      audit(state, { backend, action: "pause", ...app.pause });
    }
    return paused;
  }

  function commit(role, instance, fn) {
    const slot = instance === null ? null : lookup(instance);
    permit(role, slot);
    return storage.transactionSync(() => {
      const [{ policy: pinned, state: text }] = sql("SELECT * FROM backend_pool WHERE id=1");
      const state = JSON.parse(text), at = now();
      check(pinned === policyText && natural(at) && at >= state.at && at <= Number.MAX_SAFE_INTEGER - 86400000);
      state.at = at;
      sql("DELETE FROM backend_activity WHERE last<=?", at - p.recentMs - p.pulseMs);
      const window = Math.floor(at / p.windowMs);
      if (state.window !== window) {
        state.window = window;
        for (const app of state.apps) app.used = zero();
        for (const row of state.slots) row.demand = zero();
        // Keep any unfinished reservation charged while the host drains.
        for (const [i, row] of state.slots.entries()) if (row.pending) {
          const app = state.apps[p.budgets.findIndex(b => b.backend === p.slots[i].backend)];
          app.used = add(app.used, row.pending);
        }
      }
      const index = p.budgets.findIndex(b => b.backend === slot?.backend);
      const result = fn(state, slot, state.slots[p.slots.indexOf(slot)], state.apps[index], p.budgets[index]);
      permit(role, slot);
      sql("UPDATE backend_pool SET state=? WHERE id=1", JSON.stringify(state));
      return result;
    });
  }

  // A host maps authenticated players to stable, private opaque IDs.
  // One pulse per backend per player, even across many hosts and shards.
  function pulse(instance, player) {
    check(opaque(player));
    return commit("activity", instance, ({ at }, { backend }) => {
      const prior = sql("SELECT * FROM backend_activity WHERE backend=? AND player=?", backend, player)[0];
      if (prior && prior.last + p.pulseMs > at) return false;
      if (!prior && sql("SELECT count(*) AS n FROM backend_activity WHERE backend=?", backend)[0].n >= p.maxPlayers)
        return false;
      const pulses = prior ? JSON.parse(prior.pulses).filter(t => t + p.pulseMs > at - p.recentMs) : [];
      pulses.push(at);
      sql("INSERT OR REPLACE INTO backend_activity VALUES(?,?,?,?)", backend, player, at, JSON.stringify(pulses));
      return true;
    });
  }

  // One authoritative demand vector per slot, never an additive client vote.
  function demand(instance, input) {
    const vector = resources(input, true);
    return commit("demand", instance, (state, slot, row) => {
      check(!over(vector, slot.ceiling));
      row.demand = vector;
      balance(state);
      return true;
    });
  }

  function reserve(instance, sequence, input) {
    const cost = resources(input);
    return commit("run", instance, (state, slot, row, app, budget) => {
      if (row.pending || sequence !== row.sequence + 1 || !natural(sequence))
        return { ok: false, reason: "sequence" };
      const metric = over(cost, slot.ceiling) || over(add(app.used, cost), budget.hard);
      if (metric) return { ok: false, reason: "hard", metric };
      row.demand = cost;
      balance(state);
      if (app.pause) return { ok: false, reason: "pressure", ...app.pause };
      row.sequence = sequence;
      row.pending = cost;
      row.demand = zero();
      app.used = add(app.used, cost);
      return { ok: true, sequence };
    });
  }

  // Retain the full charge if the worker fails or reports partial counters.
  // A host may close a lost reservation only after it has stopped the worker.
  function settle(instance, sequence, receipt = null) {
    return commit("settle", instance, (state, slot, row, app) => {
      check(row.pending && row.sequence === sequence);
      const sample = receipt && runObservation(slot.tags, receipt);
      let charged = row.pending;
      if (sample && sample.outcome === "complete" && !sample.partial) {
        const actual = { timeMs: Math.ceil(sample.elapsedMs), fuel: sample.fuel,
          memoryBytes: sample.memoryBytes, bandwidthBytes: sample.bandwidthBytes };
        check(metrics.every(key => natural(actual[key])) && !over(actual, row.pending));
        charged = actual;
        app.used = vector(key => app.used[key] - row.pending[key] + actual[key]);
      }
      row.pending = null;
      return { charged };
    });
  }

  function recover(instance, generation) {
    return commit("resume", instance, (state, { backend }, row, app) => {
      const paused = balance(state);
      if (!app.pause || app.pause.generation !== generation || paused.has(backend) ||
          p.slots.some((slot, i) => slot.backend === backend && state.slots[i].pending)) return false;
      // Re-admission is explicit and fenced. World checkpoint restoration
      // belongs to the host before it issues another turn.
      app.pause = null;
      audit(state, { backend, action: "resume", generation });
      return true;
    });
  }

  // Reopening a metered world for a remote snapshot must not advance
  // the pool's clock beyond the collector's cutoff or change a budget.
  function placement(instance) {
    const slot = lookup(instance);
    permit("reconcile", slot);
    const [{ policy: pinned, state: text }] = sql("SELECT * FROM backend_pool WHERE id=1");
    const at = now();
    check(pinned === policyText && natural(at) && at >= JSON.parse(text).at && at <= Number.MAX_SAFE_INTEGER - 86400000);
    permit("reconcile", slot);
    return { backend: slot.backend, shard: slot.shard, region: slot.region };
  }

  // Recovery is a separate host privilege. Expose only the selected
  // binding, its current generation and the in-flight sequence fence.
  function reservation(instance) {
    return commit("reconcile", instance, (state, slot, row, app) => ({
      backend: slot.backend, shard: slot.shard, host: slot.host,
      ...(slot.region !== undefined && { region: slot.region }),
      sequence: row.sequence, pending: !!row.pending, pause: app.pause,
    }));
  }

  // A roster lookup must not roll over the budget window, grant activity
  // credit or require the authority to reconcile unsettled reservations.
  function meter(instance, through) {
    const slot = lookup(instance);
    permit("meter", slot);
    const [{ policy: pinned, state: text }] = sql("SELECT * FROM backend_pool WHERE id=1");
    const state = JSON.parse(text), at = now();
    check(pinned === policyText && natural(at) && natural(through) && state.at <= through && through <= at);
    const app = state.apps[p.budgets.findIndex(row => row.backend === slot.backend)];
    permit("meter", slot);
    return app.pause ? null : slot.tags;
  }

  function report() {
    return commit("aggregate", null, state => ({
      at: state.at, window: state.window, backends: summarize(state), history: state.history,
    }));
  }
  return Object.freeze({ pulse, demand, reserve, settle, recover, reservation, placement, meter, report });
}
