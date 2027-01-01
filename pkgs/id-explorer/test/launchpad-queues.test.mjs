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
