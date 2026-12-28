// Internal verification for authored, input-only demos. The release owns
// the graph ID. No key, status, pin or effect authority comes from a demo.
import { descriptor, digest } from "../../graph/pack.mjs";
import { runIsolated } from "./sandbox.mjs";

const utf8 = new TextEncoder();
const encode = value => utf8.encode(JSON.stringify(value));
const label = "id.roc.demo/v1";
const limit = 256 << 10;

function requireDemo(value, reason = "demo-input") {
  if (!value) throw Error(reason);
}

function script(seed, actions, clock) {
  requireDemo(clock === undefined || clock === "recorded");
  let elapsed = 0;
  requireDemo(typeof seed === "string" && /^(0|[1-9][0-9]{0,19})$/.test(seed) &&
    BigInt(seed) <= 0xffffffffffffffffn);
  requireDemo(Array.isArray(actions) && actions.length > 0 && actions.length <= 1024);
  let remaining = limit;
  const steps = [];
  for (const action of actions) {
    const { op, text, participant } = action ?? {};
    if (clock === "recorded" && op === "tick") {
      const { interval, now } = action;
      requireDemo(Number.isSafeInteger(interval) && interval > 0 && interval <= 999999999 &&
        now === elapsed + interval && Object.keys(action).length === 3 &&
        ["op", "interval", "now"].every(key => Object.hasOwn(action, key)));
      elapsed = now;
      steps.push({ op, interval, now });
      continue;
    }
    requireDemo((op === "input" || op === "touch") && typeof text === "string" &&
      text.length <= remaining && Number.isSafeInteger(participant) &&
      participant > 0 && participant <= 0xffffffff && Object.keys(action).length === 3);
    remaining -= utf8.encode(text).length;
    requireDemo(remaining >= 0);
    steps.push({ op, text, participant });
  }
  const result = { seed, actions: steps };
  if (clock === "recorded") result.clock = clock;
  requireDemo(encode(result).length <= limit, "demo-size");
  return result;
}

function asset(bytes) {
  requireDemo(bytes.length <= limit, "demo-size");
  const file = { kind: "file", format: "record", label, hash: digest(bytes), size: bytes.length, sources: [] };
  return { id: descriptor(file), file, bytes };
}

function binding(record) {
  const { app, publisher, abi, route, buildSha256, build, source, compiler, approval, libraries, priv } = JSON.parse(record);
  // A fresh admission may have a new signature or expiry. The service build
  // binds its closure. Reviewed artifacts instead bind the exact approval.
  return { app, publisher, abi, route, buildSha256,
    evidence: route === "service-roc" ? { build, source, compiler } : approval, libraries, priv };
}

// Derive the meter's fixed tags from the trusted release manifest. The
// settings digest, if used, belongs to the host. Renewing an admission
// preserves the variant while moving a pin or changing a grant splits it.
export function demoMeterScope(record, settingsHash) {
  requireDemo(typeof record === "string" && record.length <= 65536, "demo-scope");
  const pin = binding(record);
  const hash = value => typeof value === "string" && /^[a-f0-9]{64}$/.test(value);
  requireDemo(typeof pin.app === "string" && /^[a-zA-Z0-9._-]{1,128}$/.test(pin.app) &&
    hash(pin.buildSha256) && (settingsHash === undefined || hash(settingsHash)), "demo-scope");
  return { appId: pin.app, buildSha256: pin.buildSha256,
    variantHash: digest(encode([pin, settingsHash ?? null])).slice(-64) };
}

async function exercise(release, host, demo, expected) {
  const { record, signature, bytes } = release;
  requireDemo(typeof record === "string" && record.length <= 65536 &&
    signature instanceof Uint8Array && signature.length === 64 &&
    bytes instanceof Uint8Array && bytes.length <= 24 << 20, "admission");
  const pin = binding(record);
  if (expected) requireDemo(JSON.stringify(pin) === JSON.stringify(expected.release), "demo-release");
  const fixed = { record, signature: new Uint8Array(signature), bytes: new Uint8Array(bytes),
    seed: BigInt(demo.seed), replay: [] };
  // A tape cannot grant itself a clock. Only a private, opted-in host
  // and a matching signed first-party launch can allow explicit elapsed
  // inputs. The worker still checks each subscription and budget. Keep
  // ordinary demos grant-free, even when the viewer has live grants.
  const recorded = demo.clock === "recorded";
  const clockAllowed = () => recorded && pin.route === "first-party" &&
    host.recordedDemoClock === true && host.grants?.has("time.tick") === true;
  if (recorded) requireDemo(clockAllowed() &&
    pin.priv?.askedFor?.some(scope => scope.op === "time.tick"), "capability");
  const grants = recorded ? {
    has: key => key === "time.tick" && clockAllowed(),
    maxUses: key => key === "time.tick" ? host.grants?.maxUses?.(key) : undefined,
  } : new Set();
  const policy = { ...host, grants, publicGraph: undefined, acceptRelease: undefined,
    openPermissions: undefined, escalation: undefined };
  let scope;
  async function pass(demoPass, actions) {
    // Let the same best-effort receipt hook record refusals too. Neither
    // the meter nor its configuration participates in the demo identity.
    const result = await runIsolated({ ...fixed, actions }, {
      ...policy,
      observe(receipt) {
        if (!policy.observe) return;
        scope ??= demoMeterScope(record, policy.settingsHash);
        return policy.observe(receipt, { ...scope, demoPass });
      },
    });
    requireDemo(result.ok, result.reason);
    if (recorded) requireDemo(clockAllowed(), "capability");
    requireDemo(!result.events.length && result.metering.bandwidthBytes === 0, "demo-effects");
    return result;
  }
  const steps = [{ op: "view" }, ...demo.actions, { op: "view" }, { op: "records" }, { op: "snapshot" }];
  const run = await pass("run", steps);
  const output = digest(encode(run.results));
  requireDemo(!expected || expected.output === output, "demo-mismatch");
  const save = run.results.at(-1);
  requireDemo(typeof save === "string" && save.length > 0, "demo-save");
  const reload = await pass("reload", [{ op: "restore", text: save }, { op: "snapshot" }]);
  requireDemo(reload.results[0] === save, "demo-reload");
  const replay = await pass("replay", steps);
  requireDemo(digest(encode(replay.results)) === output, "demo-mismatch");
  const object = asset(encode({ schema: label, release: pin, ...demo, output }));
  // Expose only the host's own measurements and labels to the listing.
  // No guest markup, saved state or untrusted status text goes there.
  const summary = { buildSha256: pin.buildSha256, demo: object.id,
    steps: demo.actions.length, touchCommands: demo.actions.filter(a => a.op === "touch").length,
    started: true, restored: true, replayed: true };
  return { object, summary, metering: [run.metering, reload.metering, replay.metering] };
}

export function captureDemo(release, host, { seed, actions, clock }) {
  return exercise(release, host, script(seed, actions, clock));
}

export async function verifyDemo(release, host, pinnedId, raw) {
  requireDemo(raw instanceof Uint8Array && raw.length <= limit, "demo-size");
  const bytes = new Uint8Array(raw);
  requireDemo(asset(bytes).id === pinnedId, "demo-identity");
  const decoded = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
  requireDemo(decoded?.schema === label && decoded.release && typeof decoded.output === "string");
  const verified = await exercise(release, host, script(decoded.seed, decoded.actions, decoded.clock), decoded);
  requireDemo(verified.object.id === pinnedId, "demo-identity");
  return verified;
}
