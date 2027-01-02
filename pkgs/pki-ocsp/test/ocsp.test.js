// Oracle: RFC 6960 request shape + the fail-closed contract in README.md.
// A missing/stale/malformed input must never produce a 200, and a
// published pre-signed response must be served byte-for-byte.
import assert from "node:assert/strict";
import test from "node:test";
import { distributionKey, handle, objectKeys, parseCertId } from "../src/index.js";

function tlv(tag, value) {
  const v = Buffer.from(value);
  const len =
    v.length < 0x80
      ? Buffer.from([v.length])
      : Buffer.from([0x81, v.length]);
  return Buffer.concat([Buffer.from([tag]), len, v]);
}
const seq = (...parts) => tlv(0x30, Buffer.concat(parts));
const octets = (hex) => tlv(0x04, Buffer.from(hex, "hex"));
const int = (hex) => tlv(0x02, Buffer.from(hex, "hex"));

const NAME_HASH = "aa".repeat(20);
const KEY_HASH = "bb".repeat(20);

function ocspRequest({ nameHash = NAME_HASH, keyHash = KEY_HASH, serial = "0100" } = {}) {
  const certId = seq(
    seq(tlv(0x06, Buffer.from("2b0e03021a", "hex")), tlv(0x05, Buffer.alloc(0))),
    octets(nameHash),
    octets(keyHash),
    int(serial),
  );
  return seq(seq(seq(seq(certId))));
}

function fakeEnv(objects) {
  return {
    PKI_ARTIFACTS: {
      async get(key) {
        return objects[key] ?? null;
      },
    },
  };
}
const published = (body, customMetadata) => ({
  body,
  size: Buffer.byteLength(body),
  httpEtag: '"etag-1"',
  customMetadata: customMetadata ?? {
    this_update: new Date(Date.now() - 60_000).toISOString(),
    next_update: new Date(Date.now() + 86_400_000).toISOString(),
  },
});

test("parseCertId extracts hashes and strips serial sign padding", () => {
  const id = parseCertId(new Uint8Array(ocspRequest({ serial: "00ff01" })));
  assert.equal(id.issuerNameHash, NAME_HASH);
  assert.equal(id.issuerKeyHash, KEY_HASH);
  assert.equal(id.serialHex, "ff01");
  assert.deepEqual(objectKeys(id), [
    `ocsp/v1/${KEY_HASH}/ff01.der`,
    `ocsp/v1/${NAME_HASH}/ff01.der`,
  ]);
});

test("bare GET /ocsp fails closed 503 plain (nothing published yet)", async () => {
  const res = await handle(new Request("http://pki.developing.today/ocsp"), fakeEnv({}));
  assert.equal(res.status, 503);
  assert.match(res.headers.get("content-type"), /text\/plain/);
  assert.match(await res.text(), /no OCSP response has been published/);
});

test("well-formed POST with no published response is 503, never synthesized", async () => {
  const res = await handle(
    new Request("http://pki.developing.today/ocsp", {
      method: "POST",
      headers: { "content-type": "application/ocsp-request" },
      body: ocspRequest(),
    }),
    fakeEnv({}),
  );
  assert.equal(res.status, 503);
});

test("published pre-signed response served byte-for-byte via POST and GET", async () => {
  const der = Buffer.from([0x30, 0x03, 0x0a, 0x01, 0x00]);
  const env = fakeEnv({ [`ocsp/v1/${KEY_HASH}/100.der`]: published(der) });
  const post = await handle(
    new Request("http://pki.developing.today/ocsp", {
      method: "POST",
      headers: { "content-type": "application/ocsp-request" },
      body: ocspRequest(),
    }),
    env,
  );
  assert.equal(post.status, 200);
  assert.equal(post.headers.get("content-type"), "application/ocsp-response");
  assert.deepEqual(Buffer.from(await post.arrayBuffer()), der);

  const b64 = encodeURIComponent(ocspRequest().toString("base64"));
  const get = await handle(
    new Request(`http://pki.developing.today/ocsp/${b64}`),
    env,
  );
  assert.equal(get.status, 200);
  assert.deepEqual(Buffer.from(await get.arrayBuffer()), der);
});

test("stale published response (next_update passed) is not served", async () => {
  const env = fakeEnv({
    [`ocsp/v1/${KEY_HASH}/100.der`]: published("x", {
      this_update: "2019-01-01T00:00:00Z",
      next_update: "2020-01-01T00:00:00Z",
    }),
  });
  const res = await handle(
    new Request("http://pki.developing.today/ocsp", {
      method: "POST",
      headers: { "content-type": "application/ocsp-request" },
      body: ocspRequest(),
    }),
    env,
  );
  assert.equal(res.status, 503);
  assert.match(await res.text(), /stale/);
});

test("malformed request 400, wrong method 405, wrong type 415, other path 404", async () => {
  const env = fakeEnv({});
  const bad = await handle(
    new Request("http://pki.developing.today/ocsp", {
      method: "POST",
      headers: { "content-type": "application/ocsp-request" },
      body: Buffer.from([0x30, 0x00]),
    }),
    env,
  );
  assert.equal(bad.status, 400);
  const put = await handle(
    new Request("http://pki.developing.today/ocsp", { method: "PUT" }),
    env,
  );
  assert.equal(put.status, 405);
  const wrongType = await handle(
    new Request("http://pki.developing.today/ocsp", {
      method: "POST",
      headers: { "content-type": "text/plain" },
      body: "x",
    }),
    env,
  );
  assert.equal(wrongType.status, 415);
  const other = await handle(new Request("http://pki.developing.today/crl.pem"), env);
  assert.equal(other.status, 404);
});

test("missing R2 binding fails closed 503", async () => {
  const res = await handle(
    new Request("http://pki.developing.today/ocsp", {
      method: "POST",
      headers: { "content-type": "application/ocsp-request" },
      body: ocspRequest(),
    }),
    {},
  );
  assert.equal(res.status, 503);
});

test("healthz is plain and states the no-key-online model", async () => {
  const res = await handle(
    new Request("http://pki.developing.today/ocsp/healthz"),
    fakeEnv({}),
  );
  assert.equal(res.status, 200);
  assert.match(await res.text(), /no signing key online/);
});

test("distribution: ca/crl/bundle artifacts serve with PKIX MIME, absence 404s", async () => {
  const env = fakeEnv({
    "ca/root-rsa-4096-g1.crt": published("DERBYTES"),
    "crl/root-rsa-4096-g1.crl": published("CRLBYTES"),
    "bundles/roots-all.pem": published("PEM"),
  });
  let res = await handle(new Request("http://pki.developing.today/ca/root-rsa-4096-g1.crt"), env);
  assert.equal(res.status, 200);
  assert.equal(res.headers.get("content-type"), "application/pkix-cert");
  assert.equal(await res.text(), "DERBYTES");
  res = await handle(new Request("http://pki.developing.today/crl/root-rsa-4096-g1.crl"), env);
  assert.equal(res.headers.get("content-type"), "application/pkix-crl");
  assert.match(res.headers.get("cache-control"), /max-age=3600/);
  res = await handle(new Request("http://pki.developing.today/ca/root-ed25519-g1.crt"), env);
  assert.equal(res.status, 404);
  res = await handle(new Request("http://pki.developing.today/ca/x.crt", { method: "POST" }), env);
  assert.equal(res.status, 405);
  assert.equal(distributionKey("/ca/../ocsp/v1/x.der"), null);
  assert.equal(distributionKey("/private/keys/root.pk8"), null);
  assert.equal(distributionKey("/manifest.json"), "manifest.json");
  assert.equal(distributionKey("/cps"), "cps");
  assert.equal(distributionKey("/cps.txt"), "cps.txt");
  assert.equal(distributionKey("/manifest.json.sig"), "manifest.json.sig");
});
