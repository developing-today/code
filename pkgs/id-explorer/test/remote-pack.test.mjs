import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest, pack } from "../graph/pack.mjs";
import { loadPack, publicHost, publishPack } from "../graph/remote.mjs";

const bytes = new TextEncoder().encode("Do not send this text by default");
const hash = digest(bytes);
const file = { kind: "file", label: "A note", sources: [], format: "text", size: bytes.length, hash };
const state = { objects: new Map([[descriptor(file), file]]), blobs: new Map([[hash, bytes]]) };
const refs = pack(state);
const root = digest(refs);

test("oracle: only the public Launchpad origin and local preview can expose sharing", () => {
  for (const url of ["https://id-launchpad.developing-today.workers.dev", "http://localhost:8787", "http://127.0.0.1"]) {
    assert.ok(publicHost(new URL(url)));
  }
  for (const url of ["https://id-explorer.developing-today.workers.dev", "https://localhost.example",
    "http://id-launchpad.developing-today.workers.dev", "file:///tmp/index.html"]) {
    assert.equal(publicHost(new URL(url)), false);
  }
});

test("oracle: the portable reference pack determines the verified root in both modes", async () => {
  for (const full of [undefined, true]) {
    const wire = full ? pack(state, true) : refs;
    const id = await publishPack(state, full, async (path, options) => {
      assert.equal(path, "/try/graph/api?room=connections");
      assert.equal(options.method, "POST");
      assert.equal(options.redirect, "error");
      assert.equal(options.credentials, "same-origin");
      assert.equal(options.headers["content-type"], "application/octet-stream");
      assert.deepEqual(options.body, wire);
      return Response.json({ id: root });
    });
    assert.equal(id, root);
    const received = await loadPack(id, full, async (path, options) => {
      const url = new URL(path, "https://example.test");
      assert.equal(url.pathname, "/try/graph/api");
      assert.equal(url.searchParams.get("pack"), id);
      assert.equal(url.searchParams.get("full"), full ? "1" : "0");
      assert.equal(options.credentials, "omit");
      assert.equal(options.referrerPolicy, "no-referrer");
      return new Response(wire);
    });
    assert.deepEqual(received.objects, state.objects);
    assert.deepEqual(received.blobs, full ? state.blobs : new Map());
  }
});

test("oracle: never merge substituted, damaged or wrong-mode packs", async () => {
  const damaged = pack(state, true);
  damaged[damaged.length - 1] ^= 1;
  await assert.rejects(loadPack(root, true, async () => new Response(damaged)), /damaged/);
  await assert.rejects(loadPack(hash, false, async () => new Response(refs)), /collection ID/);
  await assert.rejects(loadPack(root, false, async () => new Response(pack(state, true))), /mode/);
  await assert.rejects(loadPack(root, true, async () => new Response(refs)), /mode/);
  await assert.rejects(publishPack(state, false, async () => Response.json({ id: hash })), /verify/);
  await assert.rejects(publishPack(state, false,
    async () => Response.json({ error: "Sign in" }, { status: 401 })), /Sign in/);
});

test("oracle: malformed roots, missing bytes and excess objects cause no network request", async () => {
  let calls = 0;
  const send = async () => { calls++; return new Response(); };
  await assert.rejects(loadPack(root + "&full=1", false, send), /BLAKE3/);
  await assert.rejects(publishPack({ ...state, blobs: new Map() }, true, send), /Missing/);
  const objects = new Map(Array.from({ length: 251 }, (_, n) => [n, file]));
  await assert.rejects(publishPack({ objects }, false, send), /250/);
  assert.equal(calls, 0);
});

test("oracle: v2 property values are public even when file contents are omitted", async () => {
  const prop = { kind: "property", key: "color", value: "blue", subject: descriptor(file) };
  const objects = new Map([...state.objects, [descriptor(prop), prop]]);
  const id = await publishPack({ ...state, objects }, false, async (_, { body }) => {
    assert.equal(new TextDecoder().decode(body).includes("blue"), true);
    assert.equal(new TextDecoder().decode(body).includes("Do not send this text"), false);
    return Response.json({ id: digest(body) });
  });
  const received = await loadPack(id, false, async () => new Response(pack({ ...state, objects })));
  assert.deepEqual(received, { objects, blobs: new Map() });
});
