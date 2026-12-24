// Unit tests for `../web/hosting-persistence-client.mjs` (`IDBUNDLE/2`
// backups, auto-saves, and replays); persisted guest snapshots remain
// opaque UTF-8 payloads per `../ABI.md` and `../../roc-world/ABI.md`.
import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

import {
  HostingPersistenceError,
  blake3Hex,
  createHostingPersistenceClient,
} from "../web/hosting-persistence-client.mjs";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const clientPath = path.join(__dirname, "../web/hosting-persistence-client.mjs");

function makeMockFetch(responder) {
  const calls = [];
  const fetchImpl = async (url, init = {}) => {
    calls.push({ url, init });
    const out = await responder(url, init);
    const status = out.status ?? 200;
    const headersMap = new Map(
      Object.entries(out.headers ?? { "content-type": "application/json" }).map(([k, v]) => [
        k.toLowerCase(),
        String(v),
      ]),
    );
    const headers = { get: (k) => headersMap.get(String(k).toLowerCase()) ?? null };
    if (out.rawBytes) {
      return {
        ok: status >= 200 && status < 300,
        status,
        headers,
        arrayBuffer: async () =>
          out.rawBytes.buffer.slice(
            out.rawBytes.byteOffset,
            out.rawBytes.byteOffset + out.rawBytes.byteLength,
          ),
        json: async () => JSON.parse(new TextDecoder().decode(out.rawBytes)),
        text: async () => new TextDecoder().decode(out.rawBytes),
      };
    }
    const text = JSON.stringify(out.body ?? { ok: true });
    return {
      ok: status >= 200 && status < 300,
      status,
      headers,
      json: async () => out.body ?? { ok: true },
      text: async () => text,
    };
  };
  return { fetchImpl, calls };
}

test("pure ESM module has zero DOM or Node-only imports", async () => {
  const src = await readFile(clientPath, "utf8");
  assert.doesNotMatch(src, /\bfrom\s+["']node:/);
  assert.doesNotMatch(src, /\brequire\(/);
  assert.doesNotMatch(src, /\b(document|window|localStorage|sessionStorage|Buffer|process)\b/);
});

test("blake3Hex matches canonical empty, hello, and multi-chunk vectors", () => {
  assert.equal(
    blake3Hex(""),
    "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262",
  );
  assert.equal(
    blake3Hex("hello"),
    "ea8f163db38682925e4491c5e58d4bb3506ef8c14eb78a86e908c5624a67200f",
  );
  assert.equal(
    blake3Hex("a".repeat(2048)),
    "11654ac17d073b0905429320fee0a34776cb5f10a9767287c70b627fc4f45539",
  );
});

test("all hosting, pool, custody, and multi-node methods use credentials same-origin", async () => {
  const { fetchImpl, calls } = makeMockFetch(() => ({ body: { ok: true } }));
  const client = createHostingPersistenceClient({ fetchImpl, baseUrl: "http://127.0.0.1:3000/" });

  await client.listLanGames();
  await client.hostLanGame({
    appId: "chess",
    worldId: "w-1",
    title: "LAN Chess",
    maxPlayers: 2,
    relayUrls: ["https://relay.example:3340"],
    lanAddrs: ["192.168.1.5:4433"],
    shape: "solo-lan",
    persistence: "autosaved",
    ttlSecs: 600,
    autoCreatePersistence: true,
  });
  await client.updateLanTelemetry({
    instanceId: "inst-1",
    path: "lan_direct",
    rttMs: 5,
    targetShape: "community-hub",
  });
  await client.listPoolInstances();
  await client.routeParticipant({ appId: "chess", role: "player", journalTip: 10 });
  await client.scalePool({ appId: "chess", overload: "warning", drainIdle: true, idleAdvanceMs: 5000 });
  await client.updatePoolLoad({ instanceId: "inst-1", activePlayers: 2, drain: false });
  await client.getSyncCustody();
  await client.triggerCustodySync({ itemId: "evt-1", payload: "hi", ackPeer: "p1" });
  await client.attestHost({ attestation: { epoch: 1 }, pinHostLabel: "h1" });
  await client.listMultiNodeSessions();

  assert.equal(calls.length, 11);
  for (const call of calls) {
    assert.equal(call.init.credentials, "same-origin");
    assert.ok(call.url.startsWith("http://127.0.0.1:3000/api/hosting/"));
  }
  const hostBody = JSON.parse(calls[1].init.body);
  assert.equal(hostBody.auto_create_persistence, true);
  assert.equal(hostBody.app_id, "chess");
  assert.equal(calls[2].url, "http://127.0.0.1:3000/api/hosting/lan/telemetry");
  assert.equal(calls[6].url, "http://127.0.0.1:3000/api/hosting/pool/load");
});

test("instances, policy demotion guard, autosave, replay BLAKE3, and seek", async () => {
  const { fetchImpl, calls } = makeMockFetch(() => ({ body: { ok: true } }));
  const client = createHostingPersistenceClient({ fetchImpl });

  await client.createInstance({ instanceId: "g-1", appId: "chess", policy: "autosaved" });
  await client.listInstances({ summary: true });
  await client.getInstance("g/1");

  // Client-side allowDemotion guard rejects unpinning without allowDemotion.
  assert.throws(
    () =>
      client.setInstancePolicy("g-1", {
        policy: "autosaved",
        reason: "done",
        currentPolicy: "pinned_permanent",
        allowDemotion: false,
      }),
    (err) => err instanceof HostingPersistenceError && err.code === "demotion_not_authorized",
  );
  // Missing reason rejected client-side.
  assert.throws(
    () => client.setInstancePolicy("g-1", { policy: "pinned_permanent", reason: "  " }),
    (err) => err instanceof HostingPersistenceError && err.code === "missing_reason",
  );
  await client.setInstancePolicy("g-1", {
    policy: "autosaved",
    reason: "unpin",
    currentPolicy: "pinned_permanent",
    allowDemotion: true,
  });

  await client.putAutoSave("g-1", { tick: 12, writeLeaseEpoch: 1, state: "{\"n\":1}", milestone: true });
  await client.getLatestAutoSave("g-1");
  await client.listAutoSaves("g-1");

  await client.appendReplayFrame("g-1", {
    tick: 1,
    actor: "p1",
    action: { move: "e4" },
    initialState: "{\"b\":0}",
    keyframeState: "{\"b\":1}",
    sealSegment: true,
  });
  await client.getReplay("g-1");
  await client.verifyReplay("g-1");
  await client.seekReplay("g-1", { tick: 1 });
  assert.throws(
    () => client.seekReplay("g-1", {}),
    (err) => err instanceof HostingPersistenceError && err.code === "missing_seek_target",
  );

  assert.equal(calls[1].url, "/api/instances?summary=1");
  assert.equal(calls[2].url, "/api/instances/g%2F1");
  const frameBody = JSON.parse(calls[7].init.body);
  assert.equal(frameBody.initial_state_blake3, blake3Hex("{\"b\":0}"));
  assert.equal(frameBody.post_state_blake3, blake3Hex("{\"b\":1}"));
  assert.equal(frameBody.seal_segment, true);
  assert.equal(calls[10].url, "/api/instances/g-1/replay/seek?tick=1");
  for (const call of calls) {
    assert.equal(call.init.credentials, "same-origin");
  }
});

test("IDBUNDLE/2 backup methods handle binary download/upload and delete", async () => {
  const archive = new Uint8Array([0x49, 0x44, 0x42, 0x32]);
  const { fetchImpl, calls } = makeMockFetch((url, init) => {
    if (url.endsWith("/download")) {
      return {
        status: 200,
        headers: {
          "content-type": "application/octet-stream",
          "x-id-archive-blake3": "deadbeef",
        },
        rawBytes: archive,
      };
    }
    if (init.method === "DELETE") {
      return { body: { ok: true, deleted: true, backup_id: "bk-1" } };
    }
    return { body: { ok: true, valid: true } };
  });
  const client = createHostingPersistenceClient({ fetchImpl });

  await client.createBackup("bk-1");
  await client.listBackups();
  const dl = await client.downloadBackup("bk-1");
  assert.deepEqual(dl.bytes, archive);
  assert.equal(dl.archiveBlake3, "deadbeef");
  await client.verifyBackup(archive, { store: true });
  await client.restoreBackup(archive, { noAutoPin: true });
  const del = await client.deleteBackup("bk-1");
  assert.equal(del.deleted, true);

  assert.equal(calls[3].url, "/api/backup/verify?store=1");
  assert.equal(calls[4].url, "/api/backup/restore?no_auto_pin=1");
  assert.equal(calls[5].init.method, "DELETE");
  assert.equal(calls[5].url, "/api/backup/bk-1");
  for (const call of calls) {
    assert.equal(call.init.credentials, "same-origin");
  }
});

test("structured error envelopes raise HostingPersistenceError with status/code/message", async () => {
  const { fetchImpl } = makeMockFetch(() => ({
    status: 409,
    body: {
      ok: false,
      error: "stale_write_lease_epoch",
      message: "stale write_lease_epoch 1 (active 2)",
    },
  }));
  const client = createHostingPersistenceClient({ fetchImpl });
  await assert.rejects(
    () => client.putAutoSave("g-1", { tick: 1, writeLeaseEpoch: 1, state: "{}" }),
    (err) =>
      err instanceof HostingPersistenceError &&
      err.status === 409 &&
      err.code === "stale_write_lease_epoch" &&
      err.message.includes("active 2"),
  );
});

test("setInstancePolicy enforces strict boolean allowDemotion and normalizes policy aliases", async () => {
  const { fetchImpl, calls } = makeMockFetch(() => ({ body: { ok: true } }));
  const client = createHostingPersistenceClient({ fetchImpl });

  for (const truthyNonBool of ["false", "0", "no", 1, {}]) {
    assert.throws(
      () =>
        client.setInstancePolicy("p-1", {
          policy: "autosaved",
          reason: "check",
          currentPolicy: "pinned_permanent",
          allowDemotion: truthyNonBool,
        }),
      (err) => err instanceof HostingPersistenceError && err.code === "demotion_not_authorized",
    );
  }

  for (const alias of ["pinned", "pinned-permanent", "permanent", "PINNED_PERMANENT"]) {
    assert.throws(
      () =>
        client.setInstancePolicy("p-1", {
          policy: "auto_saved",
          reason: "unpin",
          currentPolicy: alias,
          allow_demotion: "false",
        }),
      (err) => err instanceof HostingPersistenceError && err.code === "demotion_not_authorized",
    );
  }

  // Keeping a pinned instance under any pinned alias is not a demotion.
  for (const targetAlias of ["pinned", "pinned-permanent", "permanent"]) {
    await client.setInstancePolicy("p-1", {
      policy: targetAlias,
      reason: "refresh",
      currentPolicy: "pinned_permanent",
      allowDemotion: false,
    });
  }
  assert.equal(calls.length, 3);
  assert.equal(JSON.parse(calls[0].init.body).allow_demotion, false);

  // Explicit boolean true overrides missing snake_case and allows demotion.
  await client.setInstancePolicy("p-1", {
    policy: "ephemeral",
    reason: "explicit",
    currentPolicy: "pinned",
    allowDemotion: true,
  });
  assert.equal(JSON.parse(calls[3].init.body).allow_demotion, true);

  // Dual-key conflicts or explicit null fail closed without issuing a request.
  for (const dualConflict of [
    { allowDemotion: true, allow_demotion: false },
    { allowDemotion: false, allow_demotion: true },
    { allowDemotion: null, allow_demotion: true },
    { allowDemotion: true, allow_demotion: null },
    { allowDemotion: 1, allow_demotion: true },
    { allowDemotion: true, allow_demotion: "true" },
  ]) {
    assert.throws(
      () =>
        client.setInstancePolicy("p-1", {
          policy: "autosaved",
          reason: "dual-conflict",
          currentPolicy: "pinned_permanent",
          ...dualConflict,
        }),
      (err) => err instanceof HostingPersistenceError && err.code === "demotion_not_authorized",
    );
  }
  assert.equal(calls.length, 4);

  // Undefined sibling key does not block an explicit boolean true.
  await client.setInstancePolicy("p-1", {
    policy: "autosaved",
    reason: "dual-undefined",
    currentPolicy: "pinned_permanent",
    allowDemotion: undefined,
    allow_demotion: true,
  });
  assert.equal(JSON.parse(calls[4].init.body).allow_demotion, true);

  await client.setInstancePolicy("p-1", {
    policy: "autosaved",
    reason: "dual-both-true",
    currentPolicy: "pinned_permanent",
    allowDemotion: true,
    allow_demotion: true,
  });
  assert.equal(JSON.parse(calls[5].init.body).allow_demotion, true);
});

test("requestJson, requestBinaryJson, and downloadBackup fail closed on invalid/HTML 200 and preserve error text", async () => {
  const makeRawFetch = (status, ct, text) => async () => ({
    ok: status >= 200 && status < 300,
    status,
    headers: { get: (k) => (String(k).toLowerCase() === "content-type" ? ct : null) },
    json: async () => JSON.parse(text),
    text: async () => text,
    arrayBuffer: async () => new TextEncoder().encode(text).buffer,
  });

  // Malformed JSON on 200 fails closed in both requestJson and requestBinaryJson.
  const badJsonClient = createHostingPersistenceClient({
    fetchImpl: makeRawFetch(200, "application/json", "{broken"),
  });
  await assert.rejects(
    () => badJsonClient.listLanGames(),
    (err) =>
      err instanceof HostingPersistenceError &&
      err.status === 200 &&
      err.code === "invalid_json",
  );
  await assert.rejects(
    () => badJsonClient.verifyBackup(new Uint8Array([1, 2, 3])),
    (err) =>
      err instanceof HostingPersistenceError &&
      err.status === 200 &&
      err.code === "invalid_json",
  );

  // HTML SPA fallback on 200 fails closed.
  const html200Client = createHostingPersistenceClient({
    fetchImpl: makeRawFetch(200, "text/html", "<!doctype html><html>login</html>"),
  });
  await assert.rejects(
    () => html200Client.listLanGames(),
    (err) =>
      err instanceof HostingPersistenceError &&
      err.status === 200 &&
      err.code === "invalid_json",
  );
  await assert.rejects(
    () => html200Client.restoreBackup(new Uint8Array([1, 2, 3])),
    (err) =>
      err instanceof HostingPersistenceError &&
      err.status === 200 &&
      err.code === "invalid_json",
  );

  // Whitespace-only body on 200 JSON fails closed, while 204 and exact empty string succeed.
  const wsClient = createHostingPersistenceClient({
    fetchImpl: makeRawFetch(200, "application/json", "   "),
  });
  await assert.rejects(
    () => wsClient.listLanGames(),
    (err) => err instanceof HostingPersistenceError && err.code === "invalid_json",
  );
  const emptyClient = createHostingPersistenceClient({
    fetchImpl: makeRawFetch(200, "application/json", ""),
  });
  assert.deepEqual(await emptyClient.listLanGames(), { ok: true });
  const noContentClient = createHostingPersistenceClient({
    fetchImpl: makeRawFetch(204, "", ""),
  });
  assert.deepEqual(await noContentClient.deleteBackup("bk-1"), { ok: true });

  // Non-JSON HTML error bodies are preserved on requestBinaryJson and downloadBackup.
  const html502Client = createHostingPersistenceClient({
    fetchImpl: makeRawFetch(502, "text/html", "<html>Bad Gateway</html>"),
  });
  await assert.rejects(
    () => html502Client.verifyBackup(new Uint8Array([1])),
    (err) =>
      err instanceof HostingPersistenceError &&
      err.status === 502 &&
      err.message.includes("Bad Gateway"),
  );
  await assert.rejects(
    () => html502Client.downloadBackup("bk-1"),
    (err) =>
      err instanceof HostingPersistenceError &&
      err.status === 502 &&
      err.message.includes("Bad Gateway"),
  );
});

test("encodeSeg rejects dot-segment identifiers and createBackup trims before truthiness check", async () => {
  const { fetchImpl, calls } = makeMockFetch(() => ({ body: { ok: true } }));
  const client = createHostingPersistenceClient({ fetchImpl });

  for (const badId of [".", "..", " . ", " .. ", "", "   "]) {
    assert.throws(
      () => client.getInstance(badId),
      (err) => err instanceof HostingPersistenceError && err.code === "invalid_identifier",
    );
    assert.throws(
      () => client.deleteBackup(badId),
      (err) => err instanceof HostingPersistenceError && err.code === "invalid_identifier",
    );
  }

  await client.createBackup("   ");
  await client.createBackup("\t\n");
  await client.createBackup(null);
  await client.createBackup("  bk-trimmed  ");
  assert.equal(calls.length, 4);
  assert.deepEqual(JSON.parse(calls[0].init.body), {});
  assert.deepEqual(JSON.parse(calls[1].init.body), {});
  assert.deepEqual(JSON.parse(calls[2].init.body), {});
  assert.deepEqual(JSON.parse(calls[3].init.body), { backup_id: "bk-trimmed" });
});
