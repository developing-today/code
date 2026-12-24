export const validatorsPath = "/try/validators/v1/";
export async function validatorResponse(request, bucket) {
  const path = new URL(request.url).pathname.slice(validatorsPath.length);
  const worker = /^release\/([a-f0-9]{40})\/(player\/replay-worker|reach\/wake-worker)\.mjs$/.exec(path);
  if (worker) {
    if (!["GET", "HEAD"].includes(request.method)) return new Response(null, { status: 405 });
    const get = name => validatorResponse(new Request(new URL(validatorsPath + name, request.url)), bucket);
    const release = await get("release/" + worker[1] + ".json");
    if (!release.ok) return release;
    const manifest = await release.json();
    const workerSha256 = worker[2] === "reach/wake-worker" ? manifest.wakeWorkerSha256 : manifest.workerSha256;
    if (!/^[0-9a-f]{64}$/.test(workerSha256)) return new Response(null, { status: 404 });
    // Only this first-party, self-contained release entry point is executable.
    // No script from the replication namespace can become a Worker.
    const result = await get("sha256/" + workerSha256 + ".mjs");
    if (!result.ok) return result;
    const headers = new Headers(result.headers);
    headers.set("content-type", "text/javascript");
    headers.set("cross-origin-resource-policy", "same-origin");
    headers.set("content-security-policy", "default-src 'none'; script-src 'wasm-unsafe-eval'; connect-src 'none'; worker-src 'none'");
    return new Response(request.method === "HEAD" ? null : result.body, { headers });
  }
  const blob = /^sha256\/([a-f0-9]{64})\.(wasm|mjs)$/.exec(path);
  const release = /^release\/([a-f0-9]{40})\.json$/.exec(path);
  if (!blob && !release) return new Response(null, { status: 404 });
  if (!["GET", "HEAD"].includes(request.method)) return new Response(null, { status: 405 });
  const object = await bucket.get("validators-v1-" + path.replaceAll("/", "-"));
  if (!object) return new Response(null, { status: 404 });
  if (object.size > 24 * 1024 * 1024) return new Response(null, { status: 502 });
  const data = await object.arrayBuffer();
  const digest = Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", data)),
    n => n.toString(16).padStart(2, "0")).join("");
  if (blob && digest !== blob[1]) return new Response(null, { status: 502 });
  if (release) {
    try {
      const doc = JSON.parse(new TextDecoder().decode(data));
      if (doc.schema !== "id.validator.release/v1" || doc.revision !== release[1]) throw Error();
    } catch { return new Response(null, { status: 502 }); }
  }
  return new Response(request.method === "HEAD" ? null : data, { headers: {
    "cache-control": "public, max-age=31536000, immutable",
    "content-type": release ? "application/json" : blob[2] === "wasm" ? "application/wasm" : "text/plain",
    "content-security-policy": "default-src 'none'; sandbox",
    "x-content-type-options": "nosniff",
    "x-id-object-sha256": digest, etag: '"' + digest + '"',
  } });
}
