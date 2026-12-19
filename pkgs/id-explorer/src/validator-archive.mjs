export const validatorsPath = "/try/validators/v1/";
export async function validatorResponse(request, bucket) {
  const path = new URL(request.url).pathname.slice(validatorsPath.length);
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
