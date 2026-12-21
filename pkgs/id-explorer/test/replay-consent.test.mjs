import assert from "node:assert/strict";
import test from "node:test";
import { createRunSyncClient, readRunConsent, writeRunConsent } from "../player/replay-viewer.mjs";

test("Oracle: only an explicit private opt-in survives legacy replay preferences", () => {
  const values = new Map();
  const options = { prefix: "profile/", storage: {
    getItem: key => values.get(key),
    setItem: (key, value) => values.set(key, value),
  }};
  const key = "profile/id.runs.consent.v1";
  for (const privateArchive of [true, false, undefined, "true", 1, null]) {
    for (const publicGraph of [true, false, undefined, "true"]) {
      const stale = { privateArchive, publicGraph, replicate: true };
      values.set(key, JSON.stringify(stale));
      const expected = { privateArchive: privateArchive === true, publicGraph: false };
      assert.deepEqual(readRunConsent(options), expected);
      assert.deepEqual(writeRunConsent(stale, options), expected);
      assert.deepEqual(JSON.parse(values.get(key)), expected);
    }
  }
});

test("Oracle: automatic starts and manual uploads never send public or replication consent", async () => {
  const posts = [];
  const client = createRunSyncClient({
    origin: "https://id.test",
    fetchFn: async (url, init) => {
      posts.push([new URL(url).pathname, JSON.parse(init.body)]);
      return Response.json({ ok: true });
    },
  });
  for (const privateArchive of [false, true]) {
    const header = Object.freeze({ runId: "old-session", format: "id.run/v1",
      consent: Object.freeze({ privateArchive, publicGraph: true, replicate: true }) });
    const frames = [{ seq: 1 }];
    await client.startRun(header);
    await client.uploadBundle({ header, frames });
    const safe = { ...header, consent: { privateArchive, publicGraph: false } };
    assert.deepEqual(posts.splice(0), [
      ["/try/runs/start", safe],
      ["/try/runs/start", safe],
      ["/try/runs/old-session/frames", { frames }],
    ]);
    await assert.rejects(client.startRun({ header }), /single run header/);
    assert.equal(posts.length, 0);
  }
});
