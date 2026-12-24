// The serialized release job is the only writer. Each descriptor is the last
// write for its revision. An interrupted transfer leaves reusable blobs.
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

const hash = bytes => createHash("sha256").update(bytes).digest("hex");
const revisionPattern = /^[a-f0-9]{40}$/;
export function collect(revision, read = name => readFileSync("built/try/" + name)) {
  if (!revisionPattern.test(revision)) throw Error("Expected a Git commit");
  const objects = new Map();
  const descriptor = { schema: "id.validator.release/v1", revision, abi: "id.roc-web-wasm/v1", apps: [] };
  function add(path, suffix) {
    const data = read(path);
    if (!data.length || data.length > 24 * 1024 * 1024) throw Error("Invalid asset size " + path);
    const id = hash(data);
    objects.set("sha256/" + id + "." + suffix, data);
    return id;
  }
  const seen = new Set();
  for (const { id, version, wasmSha256 } of JSON.parse(read("player/catalog.json"))) {
    if (!/^[a-z0-9][a-z0-9_-]*$/.test(id) || seen.has(id)) throw Error("Invalid app ID " + id);
    seen.add(id);
    const buildSha256 = add("player/apps/" + id + "-web.wasm", "wasm");
    if (buildSha256 !== wasmSha256) throw Error("Catalog digest mismatch " + id);
    descriptor.apps.push({ appId: id, version: version ?? null, buildSha256, validatorSha256: buildSha256 });
  }
  if (!seen.size) throw Error("Empty catalog");
  for (const [name, path] of Object.entries({
    runtime: "player/runtime", engine: "player/live-session", rally: "super/rally",
    services: "player/club/app-services", worker: "player/replay-worker",
    wakeWorker: "reach/wake-worker",
  })) {
    try { descriptor[name + "Sha256"] = add(path + ".mjs", "mjs"); }
    catch (e) {
      if (name !== "worker" || e.code !== "ENOENT") throw e;
    }
  }
  return { objects, descriptor };
}

export async function archive({ objects, descriptor }, storage) {
  const release = "release/" + descriptor.revision + ".json";
  const data = Buffer.from(JSON.stringify(descriptor));
  const existing = await storage.get(release);
  if (existing && !data.equals(existing)) throw Error("Refused to replace a different release");
  const index = "last-complete.json";
  const last = new Set(JSON.parse((await storage.get(index)) ?? "[]"));
  const missing = [...objects.keys()].filter(key => !last.has(key));
  await Promise.all(Array.from({ length: 4 }, async () => {
    while (missing.length) {
      const key = missing.pop();
      await storage.put(key, objects.get(key));
    }
  }));
  if (!existing) await storage.put(release, data);
  await storage.put(index, Buffer.from(JSON.stringify([...objects.keys()])));
  console.log("Archived", descriptor.revision, descriptor.apps.length, "apps", hash(data));
}

export function cloudflare(env, send = fetch) {
  const account = env.CLOUDFLARE_ACCOUNT_ID;
  const token = env.CLOUDFLARE_API_TOKEN;
  if (!/^[0-9a-f]{32}$/.test(account) || !token) throw Error("Missing R2 publisher credentials");
  const url = "https://api.cloudflare.com/client/v4/accounts/" + account +
    "/r2/buckets/id-launchpad-releases/objects/";
  async function request(key, body) {
    // Flat keys avoid URL path normalization. The public API only serves
    // exact object and release IDs, never the mutable transfer index.
    const target = url + "validators-v1-" + key.replaceAll("/", "-");
    for (let attempt = 0; ; attempt++) {
      const response = await send(target, { method: body ? "PUT" : "GET", body, redirect: "error",
        headers: { authorization: "Bearer " + token, "content-type": "application/octet-stream" } });
      if (!body && response.status === 404) return null;
      if (response.ok) {
        if (!body) return Buffer.from(await response.arrayBuffer());
        await response.body?.cancel();
        return;
      }
      await response.body?.cancel();
      if (attempt >= 4 || (response.status < 500 && response.status !== 429))
        throw Error("R2 " + response.status + " for " + key);
      await new Promise(resolve => setTimeout(resolve, 1000 * (2 ** attempt)));
    }
  }
  return { get: key => request(key), put: request };
}

if (process.argv[1] && pathToFileURL(process.argv[1]).href === import.meta.url) {
  if (process.argv.length !== 2) throw Error("Usage: node archive-validators.mjs");
  await archive(collect(process.env.GITHUB_SHA), cloudflare(process.env));
}
