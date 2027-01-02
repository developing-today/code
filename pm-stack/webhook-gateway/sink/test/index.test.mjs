// Oracle: billed KV operations. A recorded arrival must carry a
// TTL (storage self-retires, no delete bill) and list metadata
// (GET / serves it with zero KV gets); legacy keys without
// metadata still read back via get.
import assert from "node:assert/strict";
import test from "node:test";
import worker from "../src/index.js";

function fakeKv() {
  const entries = new Map();
  const ops = { get: 0, put: 0, delete: 0, list: 0 };
  return {
    entries,
    ops,
    async put(name, value, options) {
      ops.put += 1;
      entries.set(name, { value, metadata: options?.metadata, options });
    },
    async get(name) {
      ops.get += 1;
      return entries.get(name)?.value ?? null;
    },
    async delete(name) {
      ops.delete += 1;
      entries.delete(name);
    },
    async list({ prefix } = {}) {
      ops.list += 1;
      return {
        keys: [...entries.entries()]
          .filter(([name]) => !prefix || name.startsWith(prefix))
          .map(([name, e]) => ({ name, metadata: e.metadata })),
        list_complete: true,
      };
    },
  };
}

test("arrival put carries TTL + metadata; GET / needs zero gets", async () => {
  const kv = fakeKv();
  const env = { SINK_LOG: kv };
  const post = await worker.fetch(
    new Request("https://sink.test/", {
      method: "POST",
      headers: { "x-github-delivery": "d-1", "x-github-event": "push" },
      body: "{}",
    }),
    env,
  );
  assert.equal(post.status, 200);
  const [[, entry]] = [...kv.entries.entries()];
  assert.equal(entry.options.expirationTtl, 7 * 24 * 3600);
  assert.equal(entry.metadata.delivery_id, "d-1");

  const get = await worker.fetch(new Request("https://sink.test/"), env);
  assert.equal(get.status, 200);
  assert.match(await get.text(), /"delivery_id":"d-1"/);
  assert.equal(kv.ops.get, 0);
});

test("legacy key without metadata falls back to get", async () => {
  const kv = fakeKv();
  kv.entries.set("arrivals/000000000000001-legacy", {
    value: JSON.stringify({ delivery_id: "old" }),
    metadata: undefined,
  });
  const get = await worker.fetch(
    new Request("https://sink.test/"),
    { SINK_LOG: kv },
  );
  assert.match(await get.text(), /"delivery_id":"old"/);
  assert.equal(kv.ops.get, 1);
});
