// Private #32516 placement over an authenticated host Fetcher. Only a
// reserved transition crosses this boundary. The world, player authority,
// replay order and capacity ledger remain at the originating actor.
import { digest } from "../../graph/pack.mjs";
import { acceptsCommand } from "./commands.mjs";

const url = "https://backend.invalid/v1/transition";
const encoder = new TextEncoder();
const size = text => encoder.encode(text).length;
const hash = row => digest(encoder.encode(JSON.stringify(row))).slice(-64);
const key = value => typeof value === "string" && /^[a-f0-9]{64}$/.test(value);
const name = value => typeof value === "string" && /^[a-z][a-z0-9_-]{0,47}$/.test(value);
const natural = n => Number.isSafeInteger(n) && n >= 0;
const positive = n => natural(n) && n > 0;
const bounded = (text, limit) => typeof text === "string" && text.length <= limit && size(text) <= limit;
const headers = { "content-type": "application/json", "cache-control": "no-store" };
function check(ok) {
  if (!ok) throw Error("backend-placement-refused");
}
function exact(row, keys) {
  check(row && !Array.isArray(row) && Object.keys(row).length === keys.length &&
    keys.every(key => Object.hasOwn(row, key)));
}
async function read(message, max) {
  check(message.headers.get("content-type") === headers["content-type"] && message.body);
  const reader = message.body.getReader();
  const decoder = new TextDecoder("utf-8", { fatal: true });
  let bytes = 0, text = "";
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      bytes += value.length;
      check(bytes <= max);
      text += decoder.decode(value, { stream: true });
    }
    const body = JSON.parse(text + decoder.decode());
    return { body, bytes };
  } finally {
    await reader.cancel().catch(() => {});
  }
}
function validate(ticket) {
  const fields = ["grant", "backend", "instance", "shard", "version", "generation", "sequence", "plan", "input"];
  if (Object.hasOwn(ticket, "region")) {
    check(name(ticket.region));
    fields.push("region");
  }
  exact(ticket, fields);
  check([ticket.grant, ticket.version, ticket.plan, ticket.input].every(key) &&
    [ticket.backend, ticket.instance, ticket.shard].every(name) && positive(ticket.generation) && positive(ticket.sequence));
}
function transition(m, ticket, input) {
  check(m.backend === ticket.backend && m.version === ticket.version && hash(m) === ticket.plan && hash(input) === ticket.input);
  exact(input, ["checkpoint", "steps", "through", "event"]);
  const { checkpoint, steps, through, event } = input;
  check(bounded(checkpoint, m.maxStateBytes) && natural(through) &&
    natural(steps) && steps <= m.maxSteps && (!m.protocol || steps === 0));
  if (event === null) return check(steps > 0);
  if (event.op === "input") {
    exact(event, ["op", "payload"]);
    check(bounded(event.payload, 1024) && (!m.protocol || acceptsCommand(m.protocol, event.payload)));
  } else if (event.op === "view") {
    exact(event, ["op"]);
    check(m.protocol?.name === "id.roc.command/v1");
  } else {
    exact(event, ["op", "due"]);
    check(event.op === "interval" && m.schedule && positive(event.due));
  }
}
function result(m, input, row) {
  const { checkpoint, view, receipt } = row;
  const { source, outcome, partial, elapsedMs, fuel, memoryBytes, bandwidthBytes } = receipt;
  const budget = m.budget, reading = input.event?.op === "view";
  check(bounded(checkpoint, m.maxStateBytes) && (!reading || checkpoint === input.checkpoint && bounded(view, 32768)));
  check(source === "backend" && outcome === "complete" && partial === false &&
    Number.isFinite(elapsedMs) && elapsedMs >= 0 && elapsedMs <= budget.timeMs &&
    natural(fuel) && fuel <= budget.fuel && natural(memoryBytes) && memoryBytes <= budget.memoryBytes &&
    natural(bandwidthBytes) && bandwidthBytes <= budget.bandwidthBytes);
  return { checkpoint, ...(reading && { view }),
    receipt: { source, outcome, partial, elapsedMs, fuel, memoryBytes, bandwidthBytes } };
}

// The operator stores only one monotonic receipt per authorized slot. A
// drain may arrive *before* the lost request. Fence that sequence too.
export function backendOperator({ storage, authenticate, allowed, admitted, executor, stopped, region }) {
  check(region === undefined || name(region));
  const sql = (q, ...args) => storage.sql.exec(q, ...args).toArray();
  sql(`CREATE TABLE IF NOT EXISTS backend_receivers(
    grant_id TEXT, instance TEXT, sequence INTEGER, id TEXT, busy INTEGER, PRIMARY KEY(grant_id,instance))`);
  function claim(ticket, id, drain) {
    return storage.transactionSync(() => {
      const { grant, instance, sequence } = ticket;
      const [row] = sql("SELECT * FROM backend_receivers WHERE grant_id=? AND instance=?", grant, instance);
      if (row && row.sequence === sequence) {
        check(drain && row.id === id);
        if (!row.busy) return true;
        if (stopped?.(ticket) !== true) return false;
      } else check(!row || !row.busy && row.sequence < sequence);
      sql("INSERT OR REPLACE INTO backend_receivers VALUES(?,?,?,?,?)", grant, instance, sequence, id, drain ? 0 : 1);
      return true;
    });
  }
  return async request => {
    try {
      check(request.method === "POST" && request.url === url);
      // Identity comes from a trusted binding or authenticated gateway,
      // never an application-supplied header or request body.
      const sender = await authenticate(request);
      check(key(sender));
      const { body, bytes } = await read(request, 512 << 10);
      const { ticket, input, action } = body;
      validate(ticket);
      check(ticket.grant === sender && ticket.region === region &&
        ["turn", "drain"].includes(action) && allowed(action, ticket) === true);
      const id = hash(ticket);
      if (action === "drain") {
        exact(body, ["action", "ticket"]);
        return Response.json({ id, stopped: claim(ticket, id, true) }, { headers });
      }
      exact(body, ["action", "ticket", "input"]);
      const m = admitted(ticket.backend, ticket.version);
      transition(m, ticket, input);
      check(bytes < m.budget.bandwidthBytes);
      claim(ticket, id, false);
      try {
        const output = result(m, input, await executor.run(m, input));
        check(allowed("deliver", ticket) === true && hash(admitted(ticket.backend, ticket.version)) === ticket.plan);
        const reply = JSON.stringify({ id, output });
        check(bytes + size(reply) <= m.budget.bandwidthBytes);
        return new Response(reply, { headers });
      } finally {
        sql("UPDATE backend_receivers SET busy=0 WHERE grant_id=? AND instance=? AND sequence=? AND id=?",
          sender, ticket.instance, ticket.sequence, id);
      }
    } catch {
      return new Response(null, { status: 403 });
    }
  };
}

async function exchange(binding, payload, timeMs, limit) {
  const body = JSON.stringify(payload), sent = size(body);
  check(sent < limit);
  const controller = new AbortController();
  let timer;
  try {
    const deadline = new Promise((_, reject) => {
      timer = setTimeout(() => {
        controller.abort();
        reject(Error("backend-placement-refused"));
      }, timeMs);
    });
    const invoke = async () => {
      // workerd supports manual redirects without a compatibility flag.
      // Reject every redirect below. Never forward a private checkpoint.
      const response = await binding.fetch(new Request(url, {
        headers, method: "POST", body, signal: controller.signal, redirect: "manual",
      }));
      check(response.status === 200 && !response.redirected);
      const { body: reply, bytes } = await read(response, limit - sent);
      check(reply.id === hash(payload.ticket));
      return { reply, wire: sent + bytes };
    };
    return await Promise.race([invoke(), deadline]);
  } catch {
    throw Error("backend-placement-refused");
  } finally {
    clearTimeout(timer);
  }
}

export function placedExecutor({ storage, pool, local, route, edgeRegion }) {
  check(edgeRegion === undefined || name(edgeRegion));
  const sql = (q, ...args) => storage.sql.exec(q, ...args).toArray();
  sql("CREATE TABLE IF NOT EXISTS backend_outbound(instance TEXT PRIMARY KEY, sequence INTEGER, ticket TEXT)");
  const held = (instance, sequence) => sql("SELECT ticket FROM backend_outbound WHERE instance=? AND sequence=?",
    instance, sequence)[0]?.ticket;
  const clear = (instance, sequence) => sql("DELETE FROM backend_outbound WHERE instance=? AND sequence=?", instance, sequence);
  function permit(action, scope, expected) {
    const row = route(action, Object.freeze({ ...scope }));
    check(row?.region === scope.region);
    check(key(row?.grant) && (!expected || expected === row.grant) && typeof row.binding?.fetch === "function");
    return row;
  }
  async function run(m, input, { instance, generation, sequence }) {
    const slot = pool.reservation(instance);
    check(slot.pending && slot.sequence === sequence && slot.backend === m.backend);
    if (slot.host === "edge") {
      check(slot.region === edgeRegion);
      return local.run(m, input);
    }
    check(slot.host === "operator");
    const scope = { instance, generation, sequence, backend: slot.backend, shard: slot.shard, version: m.version,
      ...(slot.region !== undefined && { region: slot.region }) };
    const { grant, binding } = permit("turn", scope);
    const ticket = { ...scope, grant, plan: hash(m), input: hash(input) };
    validate(ticket);
    transition(m, ticket, input);
    const payload = { action: "turn", ticket, input };
    check(size(JSON.stringify(payload)) < m.budget.bandwidthBytes);
    sql("INSERT INTO backend_outbound VALUES(?,?,?)", instance, sequence, JSON.stringify(ticket));
    const { reply, wire } = await exchange(binding, payload, m.budget.timeMs, m.budget.bandwidthBytes);
    permit("deliver", scope, grant);
    const output = result(m, input, reply.output);
    output.receipt.bandwidthBytes = Math.max(output.receipt.bandwidthBytes, wire);
    check(held(instance, sequence));
    clear(instance, sequence);
    // Keep actual request and reply bytes separate from the budget charge.
    // The receiving service cannot set this field in its receipt.
    return { ...output, wireBytes: wire };
  }
  async function drain(instance) {
    const slot = pool.reservation(instance);
    check(slot.host === "operator" && slot.pending);
    const { sequence } = slot;
    const saved = held(instance, sequence);
    check(saved);
    const ticket = JSON.parse(saved);
    const { grant, input, plan, ...scope } = ticket;
    check(scope.instance === instance && scope.sequence === sequence && scope.backend === slot.backend &&
      scope.shard === slot.shard && scope.region === slot.region);
    const { binding } = permit("drain", scope, grant);
    const { reply } = await exchange(binding, { action: "drain", ticket }, 5000, 2048);
    if (reply.stopped !== true) return false;
    permit("drain", scope, grant);
    check(held(instance, sequence));
    // No checkpoint or client sequence is committed on an ambiguous turn.
    pool.settle(instance, sequence);
    clear(instance, sequence);
    return true;
  }
  return Object.freeze({ initial: m => local.initial(m), compatible: (m, checkpoint) => local.compatible(m, checkpoint),
    run, held: (instance, sequence) => !!held(instance, sequence), drain });
}
