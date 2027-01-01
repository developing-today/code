// #3352: exactly one positional operation, no flags. Parse before doing I/O.
// #27686: fixed names only. Never adopt an in-use queue, modify an existing
// resource, pull or inspect customer messages, purge a queue, or deploy code.
const names = ["id-super-jobs", "id-super-jobs-dlq"];
const worker = "id-launchpad";
// Both plans include up to 10,000 queues. Never request an increase.
// https://developers.cloudflare.com/queues/platform/limits/
const includedQueues = 10000;

export function parseOperation(args) {
  const valid = ["inventory", "provision"].includes(args[0]);
  if (args.length !== 1 || !valid) {
    const bad = valid ? args[1] : args[0] ?? "(missing)";
    throw new Error("Expected inventory or provision, invalid argument " + bad);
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
    const data = await response.json().catch(() => null);
    if (!response.ok || data?.success !== true || data.errors?.length) {
      throw new Error("Cloudflare Queues request failed, HTTP " + response.status);
    }
    return data;
  };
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
  const own = producers.length === 1 && producers[0].type === "worker" && producers[0].script === worker;
  const [reader] = consumers;
  const bound = name === names[1] ? consumers.length === 0 :
    consumers.length === 1 && reader.type === "worker" && reader.script_name === worker &&
    reader.dead_letter_queue === names[1] && reader.settings?.max_retries === 5;
  if (!own || !bound) throw new Error("Unexpected owner or consumer settings on " + name);
  return { name, state: "bound", id: queue_id };
}

export async function operate(operation, api) {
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
