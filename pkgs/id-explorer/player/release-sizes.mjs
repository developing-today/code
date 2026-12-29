// Private host measurement for a single immutable binary. The host selects
// authorized source file lengths. Nothing here affects execution policy.
const measured = new WeakSet();
function check(ok) {
  if (!ok) throw Error("Release sizes unavailable");
}

export async function measureReleaseSizes({ appId, buildSha256, bytes, sourceLengths }) {
  check(typeof appId === "string" && /^[A-Za-z0-9._-]{1,128}$/.test(appId) &&
    typeof buildSha256 === "string" && /^[0-9a-f]{64}$/.test(buildSha256));
  check(bytes instanceof Uint8Array && bytes.byteLength > 0);
  // A caller retaining the original buffer cannot race verification and encoding.
  const module = new Uint8Array(bytes);
  let sourceBytes = null, sourceFiles = null;
  if (sourceLengths !== undefined) {
    check(Array.isArray(sourceLengths) && sourceLengths.length > 0);
    sourceBytes = 0;
    for (const size of sourceLengths) {
      check(Number.isSafeInteger(size) && size >= 0 && Number.isSafeInteger(sourceBytes + size));
      sourceBytes += size;
    }
    sourceFiles = sourceLengths.length;
  }
  const sha = await crypto.subtle.digest("SHA-256", module);
  check(Array.from(new Uint8Array(sha), x => x.toString(16).padStart(2, "0")).join("") === buildSha256);
  const stream = new Response(module).body.pipeThrough(new CompressionStream("gzip"));
  let gzipBytes = 0;
  for await (const chunk of stream) gzipBytes += chunk.byteLength;
  check(Number.isSafeInteger(gzipBytes) && gzipBytes > 0);
  const sizes = Object.freeze({ appId, buildSha256, sourceFiles, sourceBytes,
    compiledBytes: module.byteLength, gzipBytes });
  measured.add(sizes);
  return sizes;
}

export function checkedReleaseSizes(sizes, appId, buildSha256) {
  check(measured.has(sizes) && sizes.appId === appId && sizes.buildSha256 === buildSha256);
  return sizes;
}
