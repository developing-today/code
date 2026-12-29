// Owner-only, short-lived catalog sessions. Archive registration, current
// authorization and held observations come from the operator. An upload
// cannot supply modules, service clients, credentials or trusted bindings.
import { exportRunJson } from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { digest } from "../graph/pack.mjs";
import { MAX_ANSWER, validGraphRequest } from "../player/graph-read.mjs";
import { pageArgs } from "../player/graph-pages.mjs";
import { historicalPlayer } from "./historical-play.mjs";

const hosts = new WeakMap();
const limit = 2 << 20;
const headers = { "cache-control": "private, no-store", "x-content-type-options": "nosniff" };
const reply = (fields, status = 200) => Response.json({ ...fields, publishable: false }, { status, headers });
const fail = (reason, code) => reply({ status: "incomplete", reason }, code);
const inspection = reason => reply({ status: "inspection-only", reason, retracted: reason === "retracted" });
const requireThat = (ok, reason) => {
  if (!ok) throw Object.assign(Error(reason), { reason });
};

export function privateHistoryHost({ issuer, accounts, authorize, recorded, allow, retainedPages,
  adapter, current, descriptors = [] }) {
  if (new URL(issuer).origin !== issuer || typeof accounts?.sessionInfo !== "function" ||
      (retainedPages !== undefined && typeof retainedPages !== "function") ||
      ![authorize, recorded, allow].every(fn => typeof fn === "function")) throw Error("Invalid private history host");
  const token = Object.freeze({});
  hosts.set(token, { issuer, accounts, authorize, recorded, allow, retainedPages,
    adapter, current, descriptors, seats: new Map() });
  return token;
}

function command(body) {
  if (!body || typeof body !== "object" || Array.isArray(body)) return false;
  const fields = (...keys) => Object.keys(body).length === keys.length + 1 &&
    keys.every(k => Object.hasOwn(body, k));
  if (["start", "exact"].includes(body.action))
    return fields() || (fields("generation") && typeof body.generation === "string" &&
      /^[a-f0-9-]{36}$/.test(body.generation));
  if (typeof body.playId !== "string" || !Number.isSafeInteger(body.step) || body.step < 1) return false;
  if (["cancel", "end"].includes(body.action)) return fields("playId", "step");
  if (body.action === "input") return fields("playId", "step", "text") && typeof body.text === "string";
  return body.action === "tick" && fields("playId", "step", "interval") &&
    Number.isSafeInteger(body.interval) && body.interval >= 1 && body.interval <= 3600000;
}

function select(index, source) {
  requireThat(Array.isArray(index) && Object.isFrozen(index) && index.length <= 32, "missing-release");
  const matched = index.filter(({ evidence: e }) => e.appId === source.appId &&
    e.appVersion === source.appVersion && e.buildSha256 === source.buildSha256);
  requireThat(matched.length === 1, "missing-release");
  const [entry] = matched;
  requireThat(Object.isFrozen(entry) && Object.isFrozen(entry.evidence) &&
    entry.evidence.schema === "id.score.history/v1", "invalid-release");
  return entry;
}

// Only advertise an installed, eligible entry to its signed-in owner.
// Re-authorize on every actual use, including after any list refresh.
export function historyAvailable(env, owner, source) {
  const host = hosts.get(env.PRIVATE_HISTORY);
  if (!host || host.issuer !== env.RUN_ISSUER || !source.historyGeneration ||
      source.owner !== owner || source.totalBytes > limit || source.frameCount > 4096) return false;
  try {
    const entry = select(env.RUN_VALIDATOR_HISTORY, source);
    const status = verdict(host, { owner, sourceId: source.runId, release: entry.evidence, read: null });
    return status === "active" || status === "retracted" || status === "quarantined";
  } catch { return false; }
}

// Look up a locally held observation by its original position. Do not
// send the claimed answer, its digest or a mutable name to any service.
function matchesHeld(host, owner, context) {
  const { source, release, read } = context;
  const { request, issue, completion, answer, miss } = read;
  const held = host.recorded({ owner, source, release, request, issue, completion });
  if (!held) return false;
  if (miss) return held.miss === miss && !held.bytes;
  const { bytes, encoding, binding, version, via } = held;
  if (!(bytes instanceof Uint8Array) || bytes.length > MAX_ANSWER || bytes.length !== answer.size ||
      digest(bytes) !== answer.ref || encoding !== answer.encoding) return false;
  if (request.args.ref) return binding === request.args.ref;
  return typeof binding === "string" && validGraphRequest({ ref: binding }) &&
    version === answer.version && via === answer.via;
}

function verdict(host, scope) {
  const result = host.authorize(scope);
  if (result === "quarantined" || result === "retracted") return result;
  return result === "active" ? result : "withheld";
}

// A run ID can be reused after deletion. Require an independent local
// binding to the exact retained generation, export and admitted release.
function ownerPages(host, seat, { source, release }) {
  const { owner, generation, sourceId: runId } = seat;
  requireThat(source.runId === runId, "source-changed");
  const pin = Object.freeze({ owner, generation, runId, sha256: source.sha256, releaseSha256: release.releaseSha256 });
  const held = host.retainedPages({ pin, release });
  if (held === null) return null;
  const { replayRef, policy, admission, budget, stillAuthorized, resolve } = held;
  const { expires, publisher } = admission;
  const snapshots = new Set();
  requireThat(typeof stillAuthorized === "function" && Number.isSafeInteger(expires) &&
    Number.isSafeInteger(budget.effects) && Number.isSafeInteger(budget.outputBytes), "withheld");
  // stillAuthorized() checks the retained journal, policy and all memberships as
  // one local grant, including after the final asynchronous session check.
  seat.pagesCurrent = () => Object.keys(pin).every(key => held.pin?.[key] === pin[key]) &&
    held.replayRef === replayRef && held.policy === policy && admission.expires === expires &&
    held.admission === admission && admission.publisher === publisher && admission.app === release.appId &&
    admission.buildSha256 === release.buildSha256 && Date.now() < expires && stillAuthorized() === true &&
    [...snapshots].every(ref => admission.allowed.includes(ref) && held.active(ref) === true);
  requireThat(seat.pagesCurrent(), "withheld");
  return {
    ...held,
    budget: { ...budget, bandwidthBytes: 0, effects: Math.min(128, budget.effects),
      outputBytes: Math.min(limit, budget.outputBytes) },
    async resolve(binding, signal) {
      snapshots.add(binding.snapshot);
      const snapshot = await resolve(binding, signal);
      await seat.check();
      requireThat(seat.pagesCurrent(), "withheld");
      return snapshot;
    },
  };
}

function playerFor(host, seat, exact) {
  const { owner, sourceId, entry } = seat;
  const retainedPages = exact && host.retainedPages ? context => ownerPages(host, seat, context) : undefined;
  const reader = provided => provided && {
    id: provided.id,
    async read(args, release) {
      const value = await provided.read({ owner, sourceId, args, release });
      await seat.check();
      return value;
    },
  };
  return historicalPlayer({
    archive: [entry], retainedPages, descriptors: host.descriptors, maxBytes: limit, beforeRead: () => seat.check(),
    local(context) {
      const status = verdict(host, { owner, sourceId, ...context });
      if (status !== "active") return status;
      if (!context.read && seat.pagesCurrent && !seat.pagesCurrent()) return "withheld";
      // New-run answers are either the already checked original or a
      // fresh server reader's result. Never ask it to refill an old gap.
      if (context.source.runId === sourceId && context.read?.issue !== undefined) {
        // exact() checks the entire ordered page journal together. Keep
        // per-read authorization here and reserve recorded() for scalars.
        if (pageArgs(context.read.request.args) ? !retainedPages : !matchesHeld(host, owner, context))
          return "withheld";
        seat.observed.set(context.read.issue, context);
      }
      return "active";
    },
    allow: context => host.allow({ owner, sourceId, ...context }) === true,
    adapter: reader(host.adapter), current: reader(host.current),
  });
}

async function step(host, seat, body, fetchSource) {
  const { action } = body;
  if (action === "start" || action === "exact") {
    const { header, frames, row } = await fetchSource("read_bundle", seat.generation);
    await seat.check();
    requireThat(row.generation === seat.generation && row.private_archive && row.status === "ended" &&
      header.runId === seat.sourceId && header.buildSha256 === seat.entry.evidence.buildSha256, "source-changed");
    const text = exportRunJson({ header, frames });
    const player = playerFor(host, seat, action === "exact");
    if (action === "exact") return player.exact(text);
    const seed = crypto.getRandomValues(new BigUint64Array(1))[0];
    seat.run = await player.play(text, seed);
    return seat.run.initial;
  }
  if (action === "input") return seat.run.input(body.text);
  if (action === "tick") return seat.run.tick(body.interval);
  return seat.run.end();
}

export async function ownerHistory(request, env, owner, sourceId, body, fetchSource) {
  const host = hosts.get(env.PRIVATE_HISTORY);
  if (!host || host.issuer !== env.RUN_ISSUER || new URL(request.url).origin !== host.issuer)
    return fail("unavailable", 404);
  if (!command(body)) return fail("invalid-command", 400);
  const { seats, accounts } = host;
  const now = Date.now();
  for (const [key, value] of seats)
    if (!value.busy && now >= value.expires) seats.delete(key);
  const opening = ["start", "exact"].includes(body.action);
  const session = await accounts.sessionInfo(request);
  if (session?.id !== owner) return fail("sign-in-required", 401);
  let seat = seats.get(owner);
  if (opening) {
    if (seat || seats.size >= 4) return fail("busy", 409);
    seat = { owner, sourceId, session: session.sessionHash, next: 1, expires: now + 300_000, observed: new Map() };
    seats.set(owner, seat);
  } else {
    if (!seat || seat.sourceId !== sourceId || seat.session !== session.sessionHash ||
        seat.run?.runId !== body.playId) return fail("missing-session", 404);
    if (seat.busy || seat.next !== body.step) return fail("out-of-order", 409);
    if (body.action === "cancel") {
      seats.delete(owner);
      return reply({ status: "cancelled" });
    }
  }
  seat.busy = true;
  let keep = false;
  try {
    // Bind to the original owner-store generation, not merely a reusable
    // run ID. Recheck the signed-in account after each asynchronous read.
    seat.check = async () => {
      const source = await fetchSource("history_binding");
      const live = await accounts.sessionInfo(request);
      requireThat(live?.id === owner && live.sessionHash === seat.session && Date.now() < seat.expires &&
        hosts.get(env.PRIVATE_HISTORY) === host && env.RUN_ISSUER === host.issuer, "session-changed");
      const entry = select(env.RUN_VALIDATOR_HISTORY, source);
      seat.entry ??= entry;
      seat.generation ??= body.generation ?? source.generation;
      requireThat(seat.entry === entry && seat.generation === source.generation &&
        source.totalBytes <= limit && source.frameCount <= 4096, "source-changed");
      const state = verdict(host, { owner, sourceId, release: entry.evidence, read: null });
      requireThat(state === "active", state);
    };
    await seat.check();
    const result = await step(host, seat, body, fetchSource);
    await seat.check();
    for (const context of seat.observed.values()) {
      const status = verdict(host, { owner, sourceId, ...context });
      requireThat(status === "active", status);
      if (!pageArgs(context.read.request.args)) requireThat(matchesHeld(host, owner, context), "withheld");
    }
    if (body.action === "exact" && result.status === "exact" && seat.pagesCurrent)
      requireThat(seat.pagesCurrent(), "withheld");
    seat.run?.recheck();
    if (body.action === "exact") return reply(result);
    const playId = seat.run.runId;
    if (body.action === "end") return reply({ status: "ended", playId, ...result });
    if (!opening) seat.next++;
    keep = true;
    return reply({ status: "playing", playId, next: seat.next, ...result });
  } catch (error) {
    if (["quarantined", "retracted"].includes(error?.reason)) return inspection(error.reason);
    if (error?.reason === "missing-source") return fail(error.reason, 404);
    const reason = ["session-changed", "source-changed", "missing-release", "invalid-release",
      "read-denied", "withheld", "missing-answer", "run-budget", "invalid-tick"].includes(error?.reason)
      ? error.reason : "unavailable";
    return fail(reason, 409);
  } finally {
    seat.check = null;
    seat.busy = false;
    if (!keep) seats.delete(owner);
  }
}
