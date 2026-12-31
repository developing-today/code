import test from "node:test";
import assert from "node:assert/strict";
import { putRelease, bindReleasePreview } from "../store/publish.mjs";

function deferred() {
  let resolve, reject;
  const promise = new Promise((res, rej) => { resolve = res; reject = rej; });
  return { promise, resolve, reject };
}

function stubGlobals(t, href, fetchImpl) {
  const prevLocation = globalThis.location;
  const prevFetch = globalThis.fetch;
  globalThis.location = { href };
  globalThis.fetch = fetchImpl;
  t.after(() => {
    if (prevLocation === undefined) delete globalThis.location;
    else globalThis.location = prevLocation;
    if (prevFetch === undefined) delete globalThis.fetch;
    else globalThis.fetch = prevFetch;
  });
}

test("oracle: putRelease forwards non-prepare commands directly to api without fetch", async t => {
  let fetchCalled = false;
  stubGlobals(t, "https://example.org/try/store/", async () => { fetchCalled = true; });
  const received = [];
  const res = await putRelease({ op: "publish", id: "demo" }, async cmd => {
    received.push(cmd);
    return { ok: true };
  });
  assert.deepEqual(res, { ok: true });
  assert.deepEqual(received, [{ op: "publish", id: "demo" }]);
  assert.equal(fetchCalled, false);
});

test("oracle: putRelease surfaces JSON error details and avoids SyntaxError on HTML 502 / empty 413 / invalid 200 JSON", async t => {
  const baseHref = "https://example.org/try/store/index.html";
  const prepareApi = async meta => {
    assert.equal(meta.op, "prepare");
    assert.equal(meta.file, undefined);
    return { upload: "tok-123" };
  };
  const file = new Uint8Array([1, 2, 3]);

  // 1. JSON error body preserves server error message
  stubGlobals(t, baseHref, async () => new Response(JSON.stringify({ error: "Digest mismatch" }), {
    status: 400, headers: { "content-type": "application/json" },
  }));
  await assert.rejects(
    () => putRelease({ op: "prepare", id: "demo", file }, prepareApi),
    err => !(err instanceof SyntaxError) && err.message === "Digest mismatch",
  );

  // 2. HTML 502 Bad Gateway never throws SyntaxError
  globalThis.fetch = async () => new Response("<html><body>502 Bad Gateway</body></html>", {
    status: 502, headers: { "content-type": "text/html" },
  });
  await assert.rejects(
    () => putRelease({ op: "prepare", id: "demo", file }, prepareApi),
    err => !(err instanceof SyntaxError) && /Package upload failed \(HTTP 502\)\./.test(err.message),
  );

  // 3. Empty 413 Payload Too Large never throws SyntaxError
  globalThis.fetch = async () => new Response("", { status: 413 });
  await assert.rejects(
    () => putRelease({ op: "prepare", id: "demo", file }, prepareApi),
    err => !(err instanceof SyntaxError) && /Package upload failed \(HTTP 413\)\./.test(err.message),
  );

  // 4. 200 OK with malformed non-JSON body rejects with clean Error (not SyntaxError)
  globalThis.fetch = async () => new Response("<html>captive portal</html>", { status: 200 });
  await assert.rejects(
    () => putRelease({ op: "prepare", id: "demo", file }, prepareApi),
    err => !(err instanceof SyntaxError) && err.message === "Package upload returned an invalid response.",
  );
});

test("oracle: putRelease sends PUT to ./api?upload=... and preserves community=1 flag", async t => {
  const seenUrls = [];
  stubGlobals(t, "https://example.org/try/store/?community=1", async (url, init) => {
    seenUrls.push({ href: url.href, method: init.method });
    return new Response(JSON.stringify({ id: "pkg-1", seq: 2 }), {
      status: 200, headers: { "content-type": "application/json" },
    });
  });
  const out = await putRelease({ op: "prepare", id: "pkg-1", file: new Uint8Array([9]) }, async () => ({ upload: "u-9" }));
  assert.deepEqual(out, { id: "pkg-1", seq: 2 });
  assert.deepEqual(seenUrls, [{ href: "https://example.org/try/store/api?upload=u-9&community=1", method: "PUT" }]);

  globalThis.location = { href: "https://example.org/try/store/" };
  seenUrls.length = 0;
  await putRelease({ op: "prepare", id: "pkg-1", file: new Uint8Array([9]) }, async () => ({ upload: "u-10" }));
  assert.deepEqual(seenUrls, [{ href: "https://example.org/try/store/api?upload=u-10", method: "PUT" }]);
});

test("oracle: bindReleasePreview discards stale slow resolve/reject after newer selection or clear", async () => {
  const input = new EventTarget();
  input.files = [];
  const preview = { textContent: "" };
  const pending = new Map();
  const inspect = file => {
    const d = deferred();
    pending.set(file.name, d);
    return d.promise;
  };
  bindReleasePreview(input, preview, inspect);

  // Slow A selected, then fast B selected before A finishes -> B wins, late A resolve ignored.
  input.files = [{ name: "a.bin" }];
  input.dispatchEvent(new Event("change"));
  assert.equal(preview.textContent, "Inspecting package…");

  input.files = [{ name: "b.bin" }];
  input.dispatchEvent(new Event("change"));
  pending.get("b.bin").resolve({ summary: "b.bin (10 B)", sha256: "bbbbbbbbbbbb1234" });
  await Promise.resolve();
  await Promise.resolve();
  assert.equal(preview.textContent, "b.bin (10 B) · sha256 bbbbbbbbbbbb…");

  pending.get("a.bin").resolve({ summary: "a.bin (99 B)", sha256: "aaaaaaaaaaaa5678" });
  await Promise.resolve();
  await Promise.resolve();
  assert.equal(preview.textContent, "b.bin (10 B) · sha256 bbbbbbbbbbbb…");

  // Slow C selected, fast D resolves, then C rejects -> D stays displayed.
  input.files = [{ name: "c.bin" }];
  input.dispatchEvent(new Event("change"));
  input.files = [{ name: "d.bin" }];
  input.dispatchEvent(new Event("change"));
  pending.get("d.bin").resolve({ summary: "d.bin (4 B)", sha256: "dddddddddddd9999" });
  await Promise.resolve();
  await Promise.resolve();
  assert.equal(preview.textContent, "d.bin (4 B) · sha256 dddddddddddd…");

  pending.get("c.bin").reject(new Error("corrupt"));
  await Promise.resolve();
  await Promise.resolve();
  assert.equal(preview.textContent, "d.bin (4 B) · sha256 dddddddddddd…");

  // Slow E selected, then input cleared -> late E resolve/reject does not overwrite empty preview.
  input.files = [{ name: "e.bin" }];
  input.dispatchEvent(new Event("change"));
  input.files = [];
  input.dispatchEvent(new Event("change"));
  assert.equal(preview.textContent, "");
  pending.get("e.bin").resolve({ summary: "e.bin (1 B)", sha256: "eeeeeeeeeeee0000" });
  await Promise.resolve();
  await Promise.resolve();
  assert.equal(preview.textContent, "");
});

test("oracle: bindReleasePreview works with real inspectPackageFile on a normal file", async () => {
  const input = new EventTarget();
  const preview = { textContent: "" };
  const onChange = bindReleasePreview(input, preview);
  const bytes = new TextEncoder().encode("hello package");
  input.files = [{ name: "hello.txt", size: bytes.byteLength, arrayBuffer: async () => bytes.buffer }];
  await onChange();
  assert.match(preview.textContent, /sha256 [0-9a-f]{12}…/);
});

test("oracle: parseBuildProofJson validates JSON object inputs and rejects malformed/non-object values (Round 7 G9)", async () => {
  const { parseBuildProofJson } = await import("../store/publish.mjs");
  assert.equal(parseBuildProofJson(""), null);
  assert.equal(parseBuildProofJson("   "), null);
  assert.equal(parseBuildProofJson(null), null);
  assert.deepEqual(
    parseBuildProofJson('{"planKey":"abc","artifactSha256":"def","signature":"sig"}'),
    { planKey: "abc", artifactSha256: "def", signature: "sig" },
  );
  assert.throws(() => parseBuildProofJson("{not-json"), /valid JSON/);
  assert.throws(() => parseBuildProofJson("[1,2,3]"), /JSON object/);
  assert.throws(() => parseBuildProofJson('"string"'), /JSON object/);
  assert.throws(() => parseBuildProofJson("42"), /JSON object/);
});

test("oracle: store/publish.mjs exposes collapsible previousLicenseFiles and buildProof controls wired into compile_source and publish payloads (Round 7 G9)", async () => {
  const { readFileSync } = await import("node:fs");
  const { resolve } = await import("node:path");
  const { fileURLToPath } = await import("node:url");
  const here = fileURLToPath(new URL(".", import.meta.url));
  const src = readFileSync(resolve(here, "../store/publish.mjs"), "utf8");

  assert.match(src, /class="pub-provenance-advanced"/);
  assert.match(src, /name="previousLicenseFiles"/);
  assert.match(src, /name="buildProof"/);
  assert.match(src, /name="buildProofFile"/);
  assert.match(src, /previousLicenseFiles\.length \? \{ previousLicenseFiles \}/);
  assert.match(src, /buildProof \? \{ buildProof \}/);
  assert.match(src, /extraProvenance\.previousLicenseFiles\s*=/);
  assert.match(src, /extraProvenance\.buildProof\s*=/);
});

