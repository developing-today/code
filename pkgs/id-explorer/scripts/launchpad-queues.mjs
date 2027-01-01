// #3352: exactly one positional operation, no flags. Parse before doing I/O.
// #27686: fixed names only. Never adopt an in-use queue, pull or inspect
// customer messages, purge a queue, or deploy code.
import { randomBytes } from "node:crypto";
import { setTimeout as wait } from "node:timers/promises";
import { PROBE, PROBE_KEY, isReceipt } from "../src/queue-probe.mjs";
const names = ["id-super-jobs", "id-super-jobs-dlq"];
const worker = "id-launchpad";
const bucket = "/r2/buckets/id-launchpad-releases";
const receipt = bucket + "/objects/" + encodeURIComponent(PROBE_KEY);
// Both plans include up to 10,000 queues. Never request an increase.
// https://developers.cloudflare.com/queues/platform/limits/
const includedQueues = 10000;

export function parseOperation(args) {
  const valid = ["inventory", "provision", "probe"].includes(args[0]);
  if (args.length !== 1 || !valid) {
    const bad = valid ? args[1] : args[0] ?? "(missing)";
    throw new Error("Expected inventory, provision or probe, invalid argument " + bad);
  }
  return args[0];
}

export function cloudflare(env, request = fetch) {
  const { ACCOUNT_ID, CONTAINERS_TOKEN, SHARED_TOKEN } = env;
  const token = CONTAINERS_TOKEN || SHARED_TOKEN;
  if (!token || !/^[a-f0-9]{32}$/i.test(ACCOUNT_ID ?? "")) {
    throw new Error("Cloudflare account and API token required");
  }
  const base = "https://api.cloudflare.com/client/v4/accounts/" + ACCOUNT_ID;
  return async (path, body) => {
    const response = await request(base + path, {
      method: body ? "POST" : "GET", redirect: "error", signal: AbortSignal.timeout(15000),
      headers: {
        authorization: "Bearer " + token, accept: "application/json",
        ...(body ? { "content-type": "application/json" } : {}),
      },
      body: body && JSON.stringify(body),
    });
    // Neither user-controlled response text nor credentials enter the CI log.
    if (path === receipt && response.status === 404) return null;
    const data = await response.json().catch(() => null);
    if (path === receipt) {
      if (!response.ok || !isReceipt(data)) throw new Error("Cannot validate private queue receipt");
      return data;
    }
    if (!response.ok || data?.success !== true || data.errors?.length) {
      throw new Error("Cloudflare Queues request failed, HTTP " + response.status);
    }
    return data;
  };
}

// Cloudflare's list response uses script. A response carrying the
// script_name spelling must identify the same Worker in every field.
function isLaunchpad(binding) {
  if (binding?.type !== "worker") return false;
  const fields = ["script", "script_name"].filter(key => Object.hasOwn(binding, key));
  return fields.length > 0 && fields.every(key => binding[key] === worker);
}

async function inspect(api, name) {
  const { result } = await api("/queues?name=" + name);
  if (!Array.isArray(result) || result.length > 1) throw new Error("Ambiguous inventory for " + name);
  if (!result.length) return { name, state: "missing" };
  const [row] = result;
  const { queue_name, queue_id, producers, consumers } = row;
  if (queue_name !== name || !/^[a-f0-9]{32}$/i.test(queue_id) ||
      !Array.isArray(producers) || producers.length !== row.producers_total_count ||
      !Array.isArray(consumers) || consumers.length !== row.consumers_total_count) {
    throw new Error("Incomplete inventory for " + name);
  }
  if (row.settings?.delivery_paused || row.settings?.delivery_delay > 0) {
    throw new Error("Non-default delivery settings on " + name);
  }
  const { result: metrics } = await api("/queues/" + queue_id + "/metrics");
  if (metrics?.backlog_count !== 0 || metrics.backlog_bytes !== 0) {
    throw new Error("Cannot establish empty backlog for " + name);
  }
  if (producers.length === 0 && consumers.length === 0) return { name, state: "unused" };
  const own = producers.length === 1 && isLaunchpad(producers[0]);
  const [reader] = consumers;
  const bound = name === names[1] ? consumers.length === 0 :
    consumers.length === 1 && isLaunchpad(reader) &&
    reader.dead_letter_queue === names[1] && reader.settings?.max_retries === 5;
  if (!own || !bound) throw new Error("Unexpected owner or consumer settings on " + name);
  return { name, state: "bound", id: queue_id };
}

async function deployedVersion() {
  // Do not attach provider credentials to the public endpoint.
  const response = await fetch("https://id-launchpad.developing-today.workers.dev/version", {
    redirect: "error", cache: "no-store", signal: AbortSignal.timeout(10000),
  });
  const data = await response.json();
  if (!response.ok || !/^[a-f0-9]{40}$/.test(data?.version) ||
      response.headers.get("x-id-queue-probe") !== PROBE) {
    throw new Error("Deployed Worker does not advertise queue measurement");
  }
  return data.version;
}

async function probe(api, queues, { version = deployedVersion, pause = wait }) {
  if (!queues.every(q => q.state === "bound")) throw new Error("Both queues must be verified and bound");
  const release = await version();
  await api(bucket);
  // Check read access and prior format before submitting one synthetic message.
  await api(receipt);
  const nonce = randomBytes(16).toString("hex");
  const body = { version: PROBE, release, nonce };
  await api("/queues/" + queues[0].id + "/messages", { content_type: "json", body });
  for (let attempt = 0; attempt < 15; attempt++) {
    await pause(2000);
    const proof = await api(receipt);
    if (!isReceipt(proof) || proof.nonce !== nonce) continue;
    if (proof.release !== release || await version() !== release) throw new Error("Release changed during queue probe");
    const result = { version: PROBE, release, queueMs: proof.queueMs };
    console.log("Broker timestamp to Worker delivery", JSON.stringify(result));
    return result;
  }
  throw new Error("No matching queue residence receipt within 15 checks");
}

export async function operate(operation, api, deps = {}) {
  parseOperation([operation]);
  const queues = await Promise.all(names.map(name => inspect(api, name)));
  for (const { name, state } of queues) console.log(name, state);
  const missing = queues.filter(q => q.state === "missing");
  const { result_info } = await api("/queues?per_page=1");
  const total = result_info?.total_count;
  if (!Number.isSafeInteger(total) || total < 0 || total < queues.length - missing.length || total + missing.length > includedQueues) {
    throw new Error("Cannot establish queue capacity");
  }
  console.log("Launchpad queue plan", {
    current: total, included: includedQueues, remaining: includedQueues - total,
    required: missing.length, projected: total + missing.length,
  });
  if (operation === "inventory") return;
  if (operation === "probe") return probe(api, queues, deps);
  if (queues.some(q => q.state === "bound") && !queues.every(q => q.state === "bound")) {
    throw new Error("Mixed binding state, refusing to provision");
  }
  for (const { name } of missing) {
    const created = await api("/queues", { queue_name: name });
    if (created.result?.queue_name !== name || (await inspect(api, name)).state !== "unused") {
      throw new Error("Creation not confirmed for " + name + ", rerun inventory");
    }
    console.log(name, "created, empty, no bindings");
  }
}

if (import.meta.main) {
  let operation;
  try {
    operation = parseOperation(process.argv.slice(2));
  } catch (error) {
    console.error(error.message);
    process.exitCode = 2;
  }
  if (operation) await operate(operation, cloudflare(process.env));
}
