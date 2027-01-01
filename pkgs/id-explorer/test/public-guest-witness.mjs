// Read-only acceptance of a bounded set of published, reviewed deterministic
// guest playthroughs. No player accounts, scores, uploads or browser claims.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { pathToFileURL } from "node:url";
import { WebWasmApp, parseTickIntervals } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { routes } from "../../id/examples/roc-web-wasm/test/playthroughs.mjs";

const origin = "https://id-launchpad.developing-today.workers.dev";
// These static tapes have a demonstrated cold-save continuation against
// the actual public guest. Expand only when the new witness is reviewed.
const reviewed = new Set([
  "pairs-parlor", "pyramid-sun", "orchard-eights", "crest-tricks", "shutter-nine",
  "binairo", "tents-and-trees", "shikaku", "mirror-market", "window-tax", "lantern-logic",
  "centipede-trail", "river-crossing", "bridge-builder",
]);
const hex = /^[a-f0-9]{64}$/;

export function parseWitnessArgs(args) {
  const opts = { expectedSha: "", apps: [] };
  for (let i = 0; i < args.length; i += 2) {
    const [flag, value] = [args[i], args[i + 1]];
    if (flag === "--expected-sha" && !opts.expectedSha && /^[a-f0-9]{40}$/.test(value ?? "")) {
      opts.expectedSha = value;
    } else if (flag === "--app" && reviewed.has(value) && !opts.apps.includes(value)) {
      opts.apps.push(value);
    } else {
      throw new Error("Use --expected-sha <full SHA> and one --app per reviewed game");
    }
  }
  assert.ok(opts.expectedSha && opts.apps.length, "Exact SHA and at least one reviewed app required");
  return opts;
}

// Resolve only the reviewed tape's synthetic clock, never wall time.
// The resumed guest must independently request the same interval.
export function advanceGuest(guest, key, now, resumed) {
  if (key !== ".") {
    const input = key === "~" ? "tick" : key;
    guest.update(1, input);
    if (resumed) resumed.update(1, input);
    return now;
  }
  const [interval] = parseTickIntervals(guest.wants());
  assert.ok(interval, "reviewed tape must have an active clock");
  if (resumed) assert.deepEqual(parseTickIntervals(resumed.wants()), parseTickIntervals(guest.wants()), "restored clock subscriptions");
  const event = { cap: "time.tick", interval, now: now + interval };
  guest.sendHostEvent(event);
  if (resumed) resumed.sendHostEvent(event);
  return event.now;
}

export async function runWitness(opts, transport = fetch) {
  // Validate again for non-CLI callers before touching the public origin.
  opts = parseWitnessArgs(["--expected-sha", opts.expectedSha, ...opts.apps.flatMap(id => ["--app", id])]);
  const get = async path => {
    const response = await transport(origin + path, {
      method: "GET", cache: "no-store", credentials: "omit", redirect: "error",
      signal: AbortSignal.timeout(20_000),
    });
    assert.equal(response.status, 200, path);
    return response;
  };
  const checkVersion = async () => {
    assert.equal((await (await get("/version")).json()).version, opts.expectedSha, "publication revision changed");
  };
  await checkVersion();
  const catalog = await (await get("/try/player/catalog.json")).json();
  const receipts = [];
  for (const id of opts.apps) {
    const matches = catalog.filter(entry => entry.id === id);
    assert.equal(matches.length, 1, id + " must appear exactly once");
    const entry = matches[0];
    assert.equal(entry.sourceCommit, opts.expectedSha, id + " source revision");
    assert.match(entry.wasmSha256, hex, id + " catalog SHA");
    const bytes = Buffer.from(await (await get("/try/player/apps/" + id + "-web.wasm")).arrayBuffer());
    const sha = createHash("sha256").update(bytes).digest("hex");
    assert.equal(sha, entry.wasmSha256, id + " guest digest");
    const [, tape, outcome, fields] = routes.find(route => route[0] === id);
    assert.match(tape, /^[a-z.~]+$/, id + " reviewed static tape");
    const module = await WebAssembly.compile(bytes);
    const live = await WebWasmApp.fromModule(module, 0n);
    assert.equal(live.records().app_result.app_id, id);
    assert.equal(live.records().app_result.outcome, "in_progress");
    let resumed, now = 0;
    const cut = Math.floor(tape.length / 2);
    for (const [i, key] of [...tape].entries()) {
      now = advanceGuest(live, key, now, resumed);
      if (i === cut) {
        const save = live.snapshot();
        assert.ok(save, id + " non-empty checkpoint");
        resumed = await WebWasmApp.fromModule(module, 71n);
        resumed.restore(save);
        assert.equal(resumed.snapshot(), save);
        assert.deepEqual(resumed.records(), live.records());
      } else if (i > cut) {
        assert.equal(resumed.snapshot(), live.snapshot(), id + " continued snapshot");
      }
    }
    const final = live.records();
    assert.equal(final.app_result.outcome, outcome, id);
    for (const [key, value] of Object.entries(fields)) assert.equal(final[key], value, id + " " + key);
    assert.deepEqual(resumed.records(), final, id + " final records");
    await checkVersion();
    receipts.push({ id, version: opts.expectedSha, bytes: bytes.length, sha, outcome, steps: tape.length, coldRestore: true });
  }
  return receipts;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  let opts;
  try { opts = parseWitnessArgs(process.argv.slice(2)); }
  catch (error) { console.error(error.message); process.exit(2); }
  const receipts = await runWitness(opts);
  for (const receipt of receipts) console.log(JSON.stringify(receipt));
  console.log("PUBLIC_GUEST_WITNESS_OK", receipts.length);
}
