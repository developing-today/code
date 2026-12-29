// #32446. Never choose an executable from the remote catalog. The trusted
// fixture is selected locally before reading any bytes. Older replays
// still exercise the exact build in docs/browser-census-6100d311.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { captureDemo, verifyDemo } from "../player/isolation/release-demo.mjs";
import { runIsolated } from "../player/isolation/sandbox.mjs";
import { createWorker, encode } from "./owned-checklist-fixture.mjs";

const historical = "600b7d9f9840543d0fddea5b19135ce78ed33fa95635257ccfceeddc70ae8442";
const isolated = "70040c3eb6339248501986413d9ed0bab31d0a3e8458c4d758b9b5d9b2f6fbab";
const buildSha256 = process.env.ID_EXCHANGE_REPLAY_SHA256 ?? historical;
const size = new Map([[historical, 184139], [isolated, 185295]]).get(buildSha256);
assert.ok(size, "unknown local Reversi replay fixture");
const moves = [{ op: "touch", participant: 1, text: "23" }, { op: "input", participant: 2, text: "22" }];
const script = { seed: "0", actions: moves };
const origin = "https://id-launchpad.developing-today.workers.dev";

function checked(bytes) {
  assert.ok(bytes instanceof Uint8Array);
  assert.equal(bytes.byteLength, size);
  assert.equal(createHash("sha256").update(bytes).digest("hex"), buildSha256, "unreviewed Reversi build");
  return bytes;
}

async function get(path, limit) {
  const response = await fetch(origin + path, { credentials: "omit", redirect: "error",
    signal: AbortSignal.timeout(20000), cache: "no-store" });
  assert.equal(response.status, 200, path);
  const chunks = [];
  let count = 0;
  for await (const bytes of response.body) {
    count += bytes.length;
    assert.ok(count <= limit, "response exceeds test budget");
    chunks.push(bytes);
  }
  return new Uint8Array(Buffer.concat(chunks, count));
}

async function cloud() {
  const read = async (path, limit) => JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(await get(path, limit)));
  const version = async () => (await read("/version", 4096)).version;
  const revision = await version();
  assert.match(revision, /^[0-9a-f]{40}$/);
  const rows = (await read("/try/player/catalog.json", 4 << 20)).filter(entry => entry.id === "reversi");
  assert.equal(rows.length, 1);
  assert.equal(rows[0].wasmSha256, buildSha256);
  assert.equal(rows[0].version, "0.1.0");
  assert.equal(rows[0].service, false);
  const bytes = checked(await get("/try/player/apps/reversi-web.wasm", size));
  assert.equal(await version(), revision, "deployment changed during read");
  return { revision, bytes };
}

export async function adapterReplay(binary, mode) {
  const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const record = JSON.stringify({ schema: "id.roc.admission/v1", app: "reversi", publisher: "id-ci",
    route: "first-party", buildSha256, approval: buildSha256, expires: Date.now() + 180000,
    abi: "id.roc-web-wasm/v1", libraries: [], priv: { askedFor: [], canAskFor: [], noAdditional: true } });
  const signature = new Uint8Array(await crypto.subtle.sign("Ed25519", keys.privateKey, encode(record)));
  const release = { record, signature, bytes: checked(binary) };
  let starts = 0;
  const host = { authority: keys.publicKey, status: () => "active",
    createWorker() { starts++; return createWorker(); },
    budget: { source: "reviewed-adapter-fixture", timeMs: 15000 } };
  const bad = binary.slice();
  bad[bad.length - 1] ^= 1;
  assert.throws(() => checked(bad), /unreviewed/);
  const args = { ...release, seed: 0n, actions: [...moves, { op: "records" }] };
  const forged = signature.slice();
  forged[0] ^= 1;
  // The host verifies admission before dispatch. Hashing arbitrary
  // bytes belongs inside the timed worker, before guest instantiation.
  for (const [change, reason, workers] of [[{ signature: forged }, "admission", 0], [{ bytes: bad }, "artifact", 1]]) {
    const denied = await runIsolated({ ...args, ...change }, host);
    assert.equal(denied.ok, false);
    assert.equal(denied.reason, reason);
    assert.equal(starts, workers);
    assert.equal(denied.results, undefined);
  }
  // Independent oracle from the owned app's Game.roc expectations.
  const played = await runIsolated(args, host);
  assert.ok(played.ok, played.reason);
  const { board, turn } = JSON.parse(played.results[0]);
  assert.equal(turn, "X");
  assert.equal(board, "------------------OX-------OX------XO---------------------------");
  const { object } = await captureDemo(release, host, script);
  const seen = [];
  async function verify(name, bytes) {
    const proof = await verifyDemo({ record, signature, bytes: checked(bytes) }, host, object.id, object.bytes);
    assert.equal(proof.summary.demo, object.id);
    assert.ok(proof.summary.restored && proof.summary.replayed && proof.summary.touchCommands === 1);
    assert.equal(proof.metering.length, 3);
    for (const pass of proof.metering)
      assert.ok(pass.fuel > 0 && pass.memoryBytes > 0 && pass.bandwidthBytes === 0);
    seen.push(name);
  }
  await verify("local", binary);
  return {
    verify,
    async finish() {
      assert.deepEqual(seen, ["local", "peer", "restart", "rejoin"]);
      if (mode === "cloudflare") {
        const { revision, bytes } = await cloud();
        await verify("cloudflare", bytes);
        console.log("Hosted GET revision", revision);
      }
      console.log("PASS reviewed artifact, restore and offline replay", seen.join(" "), buildSha256, object.id);
    },
  };
}
