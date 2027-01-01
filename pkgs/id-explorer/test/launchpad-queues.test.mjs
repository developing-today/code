import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { cloudflare, operate, parseOperation } from "../scripts/launchpad-queues.mjs";

const queues = ["id-super-jobs", "id-super-jobs-dlq"];

function plan(mask, adjust = () => {}) {
  const writes = [];
  const reads = [];
  const api = async (path, body) => {
    const response = {};
    if (body) {
      writes.push([path, body]);
      const i = queues.indexOf(body.queue_name);
      assert.equal(path, "/queues");
      assert.ok(i >= 0 && !(mask & (1 << i)));
      mask |= 1 << i;
      response.result = { queue_name: body.queue_name };
    } else {
      reads.push(path);
      if (path === "/queues?per_page=1") response.result_info = { total_count: 4 };
      else if (path.endsWith("/metrics")) response.result = { backlog_bytes: 0, backlog_count: 0 };
      else {
        const i = queues.findIndex(q => path === "/queues?name=" + q);
        assert.ok(i >= 0);
        response.result = mask & (1 << i) ? [{
          queue_name: queues[i], queue_id: String(i).repeat(32), producers: [], consumers: [],
          consumers_total_count: 0, producers_total_count: 0,
        }] : [];
      }
    }
    adjust(path, response);
    return response;
  };
  return { reads, writes, api };
}

test("oracle: #3352 accounts for each argument before I/O, workflow only runs manually on main", async () => {
  for (const args of [[], ["--dry-run"], ["provison"], ["inventory", "--force"], ["provision", "bad"]]) {
    assert.throws(() => parseOperation(args), /invalid argument/);
  }
  const { reads, api } = plan(0);
  await assert.rejects(operate("--unknown", api), /invalid argument/);
  assert.deepEqual(reads, []);
  const source = await readFile(new URL("../../../.github/workflows/id-launchpad-queues.yml", import.meta.url), "utf8");
  assert.match(source, /if: github.event_name == 'workflow_dispatch' && github.ref == 'refs\/heads\/main'/);
  assert.match(source, /default: inventory/);
  assert.doesNotMatch(source, /schedule:|pull_request|push:|wrangler|npm install|continue-on-error/);
});

test("oracle: every presence mask provisions only missing names, and repeated runs are idempotent", async () => {
  for (let mask = 0; mask < 4; mask++) {
    const { writes, api } = plan(mask);
    await operate("inventory", api);
    assert.deepEqual(writes, []);
    await operate("provision", api);
    await operate("provision", api);
    assert.deepEqual(writes, queues.filter((_, i) => !(mask & (1 << i)))
      .map(queue_name => ["/queues", { queue_name }]));
  }
});

test("oracle: unknown ownership, backlog, ambiguity or insufficient capacity blocks every create", async () => {
  for (const adjust of [
    (p, r) => { if (r.result?.length) r.result.push(r.result[0]); },
    (p, r) => { if (r.result?.length) r.result[0].queue_name = "elsewhere"; },
    (p, r) => { if (r.result?.length) r.result[0].producers_total_count = 1; },
    (p, r) => { if (r.result?.length) Object.assign(r.result[0], { consumers: [{ type: "http_pull" }], consumers_total_count: 1 }); },
    (p, r) => { if (r.result?.length) r.result[0].settings = { delivery_paused: true }; },
    (p, r) => { if (p.endsWith("/metrics")) r.result.backlog_count = 1; },
    (p, r) => { if (r.result_info) r.result_info.total_count = 10000; },
    (p, r) => { if (r.result_info) delete r.result_info; },
  ]) {
    const { api, writes } = plan(2, adjust);
    await assert.rejects(operate("provision", api));
    assert.deepEqual(writes, []);
  }
});

test("oracle: non-2xx and provider errors never echo the response body or retry", async () => {
  for (const [status, success] of [[403, true], [200, false]]) {
    let calls = 0;
    const api = cloudflare({ ACCOUNT_ID: "1".repeat(32), SHARED_TOKEN: "example" }, async (url, options) => {
      calls++;
      assert.equal(options.method, "GET");
      assert.equal(options.redirect, "error");
      assert.equal(options.headers.authorization, "Bearer example");
      return Response.json({ success, result: "private" }, { status });
    });
    await assert.rejects(api("/queues"), error => error.message === "Cloudflare Queues request failed, HTTP " + status);
    assert.equal(calls, 1);
  }
});

test("oracle: inventory checks provider headroom without writing even at the included queue limit", async () => {
  for (const total of [9998, 9999, 10000]) {
    const { api, writes, reads } = plan(0, (path, result) => {
      if (path === "/queues?per_page=1") result.result_info = { total_count: total };
    });
    if (total === 9998) await operate("inventory", api);
    else await assert.rejects(operate("inventory", api), /capacity/);
    assert.ok(reads.includes("/queues?per_page=1"));
    assert.deepEqual(writes, []);
  }
});

function proofPlan({ delay = 0, drift = false, refuse = false, adjust = () => {} } = {}) {
  const { api: inventory } = plan(3, (_, r) => {
    if (!r.result?.length) return;
    const row = r.result[0];
    row.producers = [{ type: "worker", script: "id-launchpad" }];
    row.producers_total_count = 1;
    if (row.queue_name === queues[0]) {
      row.consumers = [{
        type: "worker", script_name: "id-launchpad", dead_letter_queue: queues[1],
        settings: { max_retries: 5 },
      }];
      row.consumers_total_count = 1;
    }
    adjust(row);
  });
  const release = "ed".repeat(20);
  const sent = [];
  const deps = {
    version: () => drift && sent.length ? "01".repeat(20) : release,
    pause: async () => {},
  };
  let reads = 0;
  const api = async (path, data) => {
    if (path === "/r2/buckets/id-launchpad-releases") return {};
    if (path === "/r2/buckets/id-launchpad-releases/objects/operations%2Fid-queue-probe-v1.json") {
      if (refuse) throw new Error("unreadable receipt");
      if (!sent.length) return null;
      if (++reads <= delay) return { ...sent[0], nonce: "1".repeat(32), queueMs: 42 };
      return { ...sent[0], queueMs: 38 };
    }
    if (!data) return inventory(path);
    assert.equal(path, "/queues/" + "0".repeat(32) + "/messages");
    assert.equal(data.content_type, "json");
    assert.deepEqual(Object.keys(data.body).sort(), ["nonce", "release", "version"]);
    assert.match(data.body.nonce, /^[a-f0-9]{32}$/);
    assert.equal(data.body.release, release);
    assert.equal(data.body.version, "id.queue-probe/v1");
    sent.push(data.body);
    return {};
  };
  return { api, deps, sent, release };
}

test("queue listing identifies the bound consumer by script without weakening ownership checks", async () => {
  // The account list returns script on both producers and consumers.
  // Retain support for script_name only when every supplied name agrees.
  const worker = "id-launchpad";
  for (const [identity, valid] of [
    [{ script: worker }, true],
    [{ script_name: worker }, true],
    [{ script: worker, script_name: worker }, true],
    [{ script: worker, script_name: "other" }, false],
    [{ script: "other", script_name: worker }, false],
    [{ script: null, script_name: worker }, false],
    [{ script: worker, script_name: "" }, false],
    [{ script: "other" }, false],
    [{}, false],
  ]) {
    const { api, sent } = proofPlan({ adjust(row) {
      if (row.queue_name !== queues[0]) return;
      row.consumers = [{
        type: "worker", ...identity, dead_letter_queue: queues[1],
        settings: { batch_size: 100, max_retries: 5, max_wait_time_ms: 5000, retry_delay: 0 },
      }];
    } });
    if (valid) await operate("inventory", api);
    else await assert.rejects(operate("probe", api), /Unexpected owner/);
    assert.deepEqual(sent, []);
  }
  for (const adjust of [
    row => { row.producers[0].script_name = "other"; },
    row => { row.consumers[0].type = "http_pull"; },
    row => { row.consumers[0].dead_letter_queue = "other"; },
    row => { row.consumers[0].settings.max_retries = 50; },
  ]) {
    const { api, sent } = proofPlan({ adjust(row) { if (row.queue_name === queues[0]) adjust(row); } });
    await assert.rejects(operate("probe", api), /Unexpected owner/);
    assert.deepEqual(sent, []);
  }
});

test("oracle: probe needs two bound queues, a readable reserved receipt, fresh nonce and stable release", async () => {
  for (let mask = 0; mask < 4; mask++) {
    const { api, writes } = plan(mask);
    await assert.rejects(operate("probe", api), /verified and bound/);
    assert.deepEqual(writes, []);
  }
  for (const params of [{ delay: 2 }, { delay: 15 }, { drift: true }, { refuse: true }]) {
    const { api, deps, sent, release } = proofPlan(params);
    const result = operate("probe", api, deps);
    if (params.delay === 2) {
      assert.deepEqual(await result, { version: "id.queue-probe/v1", release, queueMs: 38 });
    } else {
      await assert.rejects(result, /Release changed|within 15 checks|unreadable receipt/);
    }
    assert.equal(sent.length, params.refuse ? 0 : 1);
  }
});

test("oracle: the fixed job queue, dead-letter queue and release bucket match the deployed manifest", async () => {
  const jsonc = await readFile(new URL("../wrangler.launchpad.jsonc", import.meta.url), "utf8");
  const cfg = JSON.parse(jsonc.replace(/^\s*\/\/.*$/gm, ""));
  assert.equal(cfg.name, "id-launchpad");
  assert.deepEqual(cfg.queues.producers, [
    { binding: "SUPER_JOBS", queue: queues[0] }, { binding: "SUPER_JOBS_DLQ", queue: queues[1] },
  ]);
  assert.deepEqual(cfg.queues.consumers, [{
    queue: queues[0], max_batch_size: 100, max_batch_timeout: 5, max_retries: 5, dead_letter_queue: queues[1],
  }]);
  assert.equal(cfg.r2_buckets.find(r => r.binding === "PACKAGES").bucket_name, "id-launchpad-releases");
});

test("oracle: a sender cannot supply a duration, source timestamps, or an object path", async () => {
  const { isProbe, isReceipt, recordProbe } = await import("../src/queue-probe.mjs");
  const body = { version: "id.queue-probe/v1", nonce: "a1".repeat(16), release: "ab".repeat(20) };
  assert.equal(isProbe(body), true);
  for (const field of ["queueMs", "actor", "path", "timestamp"]) {
    assert.equal(isProbe({ ...body, [field]: 0 }), false);
  }
  let acked = 0;
  let accessed = 0;
  const message = { body, ack() { acked++; } };
  const PACKAGES = { get() { accessed++; } };
  for (const bad of [null, -1, NaN, Infinity, 0.5]) {
    assert.equal(isReceipt({ ...body, queueMs: bad }), false);
    await recordProbe(message, { VERSION: body.release, PACKAGES }, bad);
  }
  await recordProbe(message, { VERSION: "ff".repeat(20), PACKAGES }, 1);
  assert.equal(acked, 6);
  assert.equal(accessed, 0);
});
