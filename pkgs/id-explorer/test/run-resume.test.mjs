import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { runInNewContext } from "node:vm";
import { createRunSyncClient } from "../player/replay-viewer.mjs";

const owner = "u-" + "a".repeat(64);
const other = "u-" + "b".repeat(64);
const header = {
  runId: "resume-owner-test", appId: "rally",
  participants: [{ seat: 1, playerId: owner }],
  consent: { privateArchive: true, publicGraph: false },
};
const frames = Array.from({ length: 130 }, (_, i) => ({ seq: i + 1, payload: { value: i } }));

test("Oracle: every saved prefix across 64-frame boundaries uploads only its missing suffix", async () => {
  for (let length = 0; length <= frames.length; ++length) {
    const sent = [];
    const client = createRunSyncClient({
      ownerId: () => owner, requireOwner: true,
      fetchFn: async (url, init) => {
        if (url.endsWith("/start")) return Response.json({ duplicate: true, run: { frameCount: length } });
        if (!init.method) return Response.json({ owner, header, frames: frames.slice(0, length) });
        const batch = JSON.parse(init.body).frames;
        assert.ok(batch.length > 0 && batch.length <= 64);
        sent.push(...batch);
        return Response.json({ ok: true });
      },
    });
    const response = await client.uploadBundle({ header, frames });
    assert.equal(response.ok, true);
    assert.deepEqual(sent, frames.slice(length));
  }
});

test("Oracle: a lost response permits exactly matching frames only, with bounded payload splitting", async () => {
  for (const fault of ["none", "wrong-owner", "wrong-run", "changed", "short", "switch"]) {
    const sent = [];
    let viewer = owner;
    const client = createRunSyncClient({
      ownerId: () => viewer, requireOwner: true,
      fetchFn: async (url, init) => {
        if (!init.method) {
          const saved = structuredClone(frames.slice(0, fault === "short" ? 6 : 7));
          if (fault === "changed") saved[4].payload.value = -1;
          if (fault === "switch") viewer = other;
          return Response.json({
            owner: fault === "wrong-owner" ? other : owner,
            header: fault === "wrong-run" ? { ...header, runId: "other-run" } : header,
            frames: saved,
          });
        }
        const batch = JSON.parse(init.body).frames;
        if (batch[0].seq < 8) return Response.json({ expectedSeq: 8 }, { status: 409 });
        if (batch.length > 5) return Response.json({}, { status: 413 });
        sent.push(...batch);
        return Response.json({ ok: true });
      },
    });
    const response = await client.flushFrames(header.runId, frames.slice(3));
    assert.equal(response.ok, fault === "none");
    assert.deepEqual(sent, fault === "none" ? frames.slice(7) : []);
  }
});

test("Oracle: a terminal single-frame 413 and an identity switch abort before any later batch", async () => {
  for (const status of [200, 413]) {
    let viewer = owner, calls = 0;
    const client = createRunSyncClient({
      ownerId: () => viewer, requireOwner: true,
      fetchFn: async () => {
        calls++;
        viewer = other;
        return Response.json({}, { status });
      },
    });
    const result = await client.flushFrames(header.runId, status === 200 ? frames : frames.slice(0, 1));
    assert.ok(!result.ok);
    assert.equal(calls, 1);
  }
});

const savedFlags = [undefined, null, "true", 1, false, true];
function savedHeader(publicGraph) {
  const consent = { privateArchive: true };
  if (publicGraph !== undefined) consent.publicGraph = publicGraph;
  return { ...header, consent };
}

test("Oracle: saved replay uploads keep the archive private unless public sharing is explicitly true", async () => {
  for (const flag of savedFlags) {
    let posted;
    const client = createRunSyncClient({
      ownerId: () => owner, requireOwner: true,
      fetchFn: async (url, init) => {
        if (url.endsWith("/start")) posted = JSON.parse(init.body).consent;
        return Response.json({ ok: true });
      },
    });
    const result = await client.uploadBundle({ header: savedHeader(flag), frames: frames.slice(0, 1) });
    assert.equal(result.ok, true);
    assert.deepEqual(posted, { privateArchive: true, publicGraph: flag === true });
  }
});

test("Oracle: queued replay recovery preserves saved consent and checks the owner beyond the first 50 rows", async () => {
  const source = readFileSync(new URL("../player/player.mjs", import.meta.url), "utf8");
  const flush = source.slice(source.indexOf("let queueFlushing = false;"), source.indexOf("function startFreshRunSession("));
  for (const flag of savedFlags) for (const changed of [false, true]) for (const current of [false, true, "off"]) {
    const pending = { runId: header.runId, appId: header.appId, header: savedHeader(flag), frames, synced: false };
    const history = [...Array.from({ length: 99 }, () => ({ header, synced: true })), pending];
    const sent = [];
    const context = {
      runStore: {
        listRuns: async ({ limit }) => history.slice(0, limit),
        getRun: async () => changed
          ? { ...pending, header: { ...pending.header, participants: [{ playerId: other }] } }
          : pending,
        putRun: async () => {}, stats: async () => ({}),
      },
      runSync: { uploadBundle: async bundle => {
        sent.push([bundle.header.runId, bundle.header.consent.privateArchive, bundle.header.consent.publicGraph]);
        return { ok: true };
      } },
      isRunHosted: () => true, verifiedRunSyncOwner: () => owner, navigator: { onLine: true },
      runSyncPromise: Promise.resolve(), hydrateVerifyState() {}, emitSyncState() {}, awaitLocalWrite() {},
      isPoolApp: () => false, activeSyncRunId: null, runSession: null, syncedRunIds: new Set(),
      activeRunConsent: () => ({ privateArchive: current !== "off", publicGraph: current === true }),
      replayPanel: null,
    };
    await runInNewContext(flush + "\nflushQueuedRuns()", context);
    assert.deepEqual(sent, changed || current === "off" ? [] : [[header.runId, true, current && flag === true]]);
    assert.equal(pending.synced, !changed && current !== "off");
  }
});

test("Oracle: a final response belongs only to the account that sent the request", async () => {
  for (const after of [null, other, owner]) for (const verify of [false, true]) {
    let viewer = owner;
    const client = createRunSyncClient({
      ownerId: () => viewer, requireOwner: true,
      fetchFn: async () => {
        viewer = after;
        return Response.json({ verified: true, rank: 1 });
      },
    });
    const result = await (verify ? client.verifyRun(header.runId)
      : client.flushFrames(header.runId, frames.slice(0, 1)));
    if (after === owner) assert.equal(result.data.rank, 1);
    else assert.deepEqual(result, { skipped: true });
  }
});

test("Oracle: a stale queued upload cannot update the next player's rank or cache", async () => {
  const source = readFileSync(new URL("../player/player.mjs", import.meta.url), "utf8");
  const flush = source.slice(source.indexOf("let queueFlushing = false;"), source.indexOf("function startFreshRunSession("));
  const row = { runId: header.runId, appId: header.appId, header, frames, synced: false };
  const calls = [];
  let viewer = owner;
  const context = {
    runStore: {
      listRuns: async () => [row], getRun: async () => row,
      putRun: async () => calls.push("write"), stats: async () => ({}),
    },
    runSync: { uploadBundle: async () => {
      calls.push("upload");
      viewer = other;
      return { ok: true };
    } },
    isRunHosted: () => true, verifiedRunSyncOwner: () => viewer, navigator: { onLine: true },
    runSyncPromise: Promise.resolve(), hydrateVerifyState() {}, emitSyncState: state => calls.push(state),
    awaitLocalWrite() {}, isPoolApp: () => false, activeSyncRunId: null, runSession: null,
    activeRunConsent: () => ({ privateArchive: true, publicGraph: true }),
    syncedRunIds: new Set(), replayPanel: null,
  };
  await runInNewContext(flush + "\nflushQueuedRuns()", context);
  assert.deepEqual(calls, ["uploading", "upload"]);
  assert.equal(row.synced, false);
  assert.equal(context.activeSyncRunId, null);
});

test("Oracle: disabling sync stops future starts, batches and verification without blocking archive removal", async () => {
  const sent = [];
  let allowed = true;
  const client = createRunSyncClient({
    ownerId: () => owner, requireOwner: true, canUpload: () => allowed,
    fetchFn: async (url, init) => {
      sent.push([init.method, url.split("/").at(-1)]);
      allowed = false;
      return Response.json({ ok: true });
    },
  });
  assert.deepEqual(await client.flushFrames(header.runId, frames), { skipped: true });
  assert.deepEqual(await client.uploadBundle({ header, frames }), { skipped: true });
  assert.deepEqual(await client.startRun(header), { skipped: true });
  assert.deepEqual(await client.verifyRun(header.runId), { skipped: true });
  assert.equal((await client.deleteRun(header.runId)).ok, true);
  assert.deepEqual(sent, [["POST", "frames"], ["DELETE", header.runId]]);
});

test("Oracle: re-enabling sync cannot upload local-only history or another player's bundle", async () => {
  const client = createRunSyncClient({
    ownerId: () => owner, requireOwner: true, canUpload: () => true,
    fetchFn: async () => assert.fail("the private replay left this device"),
  });
  for (const saved of [
    { ...header, consent: { privateArchive: false, publicGraph: true } },
    { ...header, consent: undefined },
    { ...header, participants: [{ seat: 1, playerId: other }] },
  ]) {
    assert.deepEqual(await client.uploadBundle({ header: saved, frames }), { skipped: true });
  }
});

test("A retry budget never acknowledges a score and stale responses never update a new session", async () => {
  const source = readFileSync(new URL("../player/player.mjs", import.meta.url), "utf8");
  const queue = source.slice(source.indexOf("function trackLocalWrite("), source.indexOf("function startFreshRunSession("));
  for (const outcome of ["lost", "issuer", "rank", "invalid", "refused", "locked", "off", "success"]) {
    const row = { runId: header.runId, appId: header.appId, header, frames, summary: { lifecycle: "ended" },
      synced: true, verified: false, verifyDone: true, verifyAttempts: 3 };
    let viewer = owner, enabled = true, checks = 0, writes = 0;
    const events = [];
    const context = {
      runStore: {
        listRuns: async () => [structuredClone(row)], getRun: async () => structuredClone(row),
        putRun: async next => { writes++; delete row.verifyDone; Object.assign(row, next); },
        stats: async () => ({ unsyncedCount: 0 }),
      },
      runSync: { verifyRun: async () => {
        checks++;
        if (outcome === "locked") viewer = other;
        if (outcome === "off") enabled = false;
        if (outcome === "lost") throw Error("Disconnected");
        if (outcome === "issuer") return { ok: true, data: { verified: false, status: "issuer_unavailable" } };
        if (outcome === "rank") return { ok: true, data: { verified: true, syncState: "pending", rank: 1, totalPlayers: 2 } };
        if (outcome === "invalid") return { ok: true, data: { verified: true, runId: "other-run" } };
        if (outcome === "refused") return { ok: false, status: 422, data: { verified: false, status: "diverged" } };
        return { ok: true, data: { verified: true, status: "verified" } };
      } },
      isRunHosted: () => true, verifiedRunSyncOwner: () => viewer, navigator: { onLine: true },
      runSyncPromise: Promise.resolve(), emitSyncState: (state, detail) => events.push([state, detail.label]),
      isPoolApp: () => false, activeSyncRunId: null, runSession: null,
      activeRunConsent: () => ({ privateArchive: enabled, publicGraph: true }),
      syncedRunIds: new Set(), verifiedRunIds: new Set(), verifyDoneRunIds: new Set(),
      verifyBackoff: new Map(), pendingLocalWrites: new Map(), replayPanel: null,
    };
    const flush = runInNewContext(queue + "\nflushQueuedRuns", context);
    await flush();
    await flush();
    assert.equal(checks, 1, outcome);
    if (outcome === "locked" || outcome === "off") {
      assert.equal(writes, 0);
      assert.equal(events.length, 1);
    } else if (outcome === "refused" || outcome === "success") {
      assert.equal(row.verifyDone, true);
      assert.equal(row.verified, outcome === "success");
      if (outcome === "refused") assert.match(events.at(-1)[1], /rejected/);
    } else {
      assert.equal(row.verifyDone, undefined, outcome);
      assert.equal(row.verifyAttempts, 4);
      assert.ok(row.verifyAfter > Date.now());
      assert.deepEqual(events.at(-1), ["queued", "Uploaded · rank check retrying"]);
    }
  }
});
