import { test } from "node:test";
import assert from "node:assert/strict";
import {
  AdmissionGate,
  AdmissionRejection,
  ScopeBindingAuthorizer,
  StaticSignerDirectory,
  admissionContext,
} from "../src/admission-gate.ts";
import { encodeCanonical, type CborValue } from "../../../hosted-primitives/src/canonical-cbor.ts";

const DOMAIN = "id/atlas";
const PROFILE = "atlas-chunk-sha256-utf8";
const encoder = new TextEncoder();

const text = (value: string): CborValue => ({ kind: "text", value });
const bytes = (value: Uint8Array): CborValue => ({ kind: "bytes", value });
const uint = (value: bigint): CborValue => ({ kind: "uint", value });
const map = (entries: [CborValue, CborValue][]): CborValue => ({ kind: "map", value: entries });

function signaturePreimage(body: CborValue, domain: string): Uint8Array {
  const prefix = encoder.encode("id/signed-body/v1\0");
  const domainBytes = encoder.encode(domain);
  const encoded = encodeCanonical(body);
  const out = new Uint8Array(prefix.length + 4 + domainBytes.length + encoded.length);
  let pos = 0;
  out.set(prefix, pos);
  pos += prefix.length;
  new DataView(out.buffer).setUint32(pos, domainBytes.length, false);
  pos += 4;
  out.set(domainBytes, pos);
  pos += domainBytes.length;
  out.set(encoded, pos);
  return out;
}

async function makeSignedEnvelope(
  signerId: string,
  tenantScope: string,
  keyPair: CryptoKeyPair,
  payloadText: string,
): Promise<{ envelope: Uint8Array; pubKey: Uint8Array }> {
  const pubKey = new Uint8Array(await crypto.subtle.exportKey("raw", keyPair.publicKey));
  const payload = encoder.encode(payloadText);
  const payloadDigest = new Uint8Array(await crypto.subtle.digest("SHA-256", payload));
  const body = map([
    [text("v"), uint(1n)],
    [text("domain"), text(DOMAIN)],
    [text("context"), text(tenantScope)],
    [text("signer_id"), text(signerId)],
    [text("key"), bytes(pubKey)],
    [text("suite"), text("ed25519")],
    [
      text("payload_id"),
      map([
        [text("digest"), bytes(payloadDigest)],
        [text("profile"), text(PROFILE)],
      ]),
    ],
    [text("payload_length"), uint(BigInt(payload.length))],
  ]);
  const preimage = signaturePreimage(body, DOMAIN);
  const signature = new Uint8Array(await crypto.subtle.sign("Ed25519", keyPair.privateKey, preimage));
  const envelope = encodeCanonical(
    map([
      [text("body"), body],
      [text("payload"), bytes(payload)],
      [text("signature"), bytes(signature)],
    ]),
  );
  return { envelope, pubKey };
}

test("AdmissionGate tracks key cache hits, misses, coalescing, evictions, and clearKeyCache", async () => {
  const kp1 = (await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"])) as CryptoKeyPair;
  const kp2 = (await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"])) as CryptoKeyPair;

  const env1 = await makeSignedEnvelope("signer-1", "tenant-1", kp1, "hello-1");
  const env2 = await makeSignedEnvelope("signer-2", "tenant-1", kp2, "hello-2");

  const directory = new StaticSignerDirectory();
  directory.register("signer-1", env1.pubKey);
  directory.register("signer-2", env2.pubKey);
  const authorizer = new ScopeBindingAuthorizer();

  const gate = new AdmissionGate({ admittedDomains: new Set([DOMAIN]), maxPayloadBytes: 4096 }, directory, authorizer, {
    maxKeyCacheSize: 1,
  });

  assert.deepEqual(gate.keyCacheStats(), {
    size: 0,
    maxSize: 1,
    hits: 0,
    misses: 0,
    evictions: 0,
    coalescedImports: 0,
  });

  // Concurrent cold calls for signer-1 coalesce the key import.
  const ctx1 = admissionContext("signer-1", "tenant-1", "admission:write");
  await Promise.all([gate.admitCanonical(env1.envelope, ctx1), gate.admitCanonical(env1.envelope, ctx1)]);
  const afterConcurrent = gate.keyCacheStats();
  assert.equal(afterConcurrent.size, 1);
  assert.ok(afterConcurrent.misses >= 1 && afterConcurrent.misses <= 2);
  assert.equal(afterConcurrent.misses + afterConcurrent.hits, 2);
  assert.equal(afterConcurrent.coalescedImports, afterConcurrent.misses - 1);
  assert.equal(afterConcurrent.evictions, 0);

  // Warm call hits the cache.
  const hitsBeforeWarm = afterConcurrent.hits;
  await gate.admitCanonical(env1.envelope, ctx1);
  assert.equal(gate.keyCacheStats().hits, hitsBeforeWarm + 1);

  // Second signer evicts signer-1 because maxKeyCacheSize is 1.
  const ctx2 = admissionContext("signer-2", "tenant-1", "admission:write");
  await gate.admitCanonical(env2.envelope, ctx2);
  const afterEvict = gate.keyCacheStats();
  assert.equal(afterEvict.size, 1);
  assert.equal(afterEvict.evictions, 1);

  // clearKeyCache empties entries while preserving lifetime counters.
  gate.clearKeyCache();
  const afterClear = gate.keyCacheStats();
  assert.equal(afterClear.size, 0);
  assert.equal(afterClear.hits, hitsBeforeWarm + 1);
  assert.equal(afterClear.evictions, 1);
});

test("AdmissionGate single-pass parseEnvelope rejects unknown fields and enforces UTF-8 label byte bounds", async () => {
  const kp = (await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"])) as CryptoKeyPair;
  const pubKey = new Uint8Array(await crypto.subtle.exportKey("raw", kp.publicKey));
  const payload = encoder.encode("check");
  const payloadDigest = new Uint8Array(await crypto.subtle.digest("SHA-256", payload));
  const directory = new StaticSignerDirectory();
  directory.register("signer-1", pubKey);
  const gate = new AdmissionGate({}, directory, new ScopeBindingAuthorizer());
  const ctx = admissionContext("signer-1", "tenant-1", "admission:write");

  const validBody = map([
    [text("v"), uint(1n)],
    [text("domain"), text(DOMAIN)],
    [text("context"), text("tenant-1")],
    [text("signer_id"), text("signer-1")],
    [text("key"), bytes(pubKey)],
    [text("suite"), text("ed25519")],
    [
      text("payload_id"),
      map([
        [text("digest"), bytes(payloadDigest)],
        [text("profile"), text(PROFILE)],
      ]),
    ],
    [text("payload_length"), uint(BigInt(payload.length))],
  ]);

  // Unknown top-level envelope field
  const badEnvelope = encodeCanonical(
    map([
      [text("body"), validBody],
      [text("extra"), uint(1n)],
      [text("payload"), bytes(payload)],
      [text("signature"), bytes(new Uint8Array(64))],
    ]),
  );
  await assert.rejects(
    () => gate.admitCanonical(badEnvelope, ctx),
    (err: unknown) =>
      err instanceof AdmissionRejection &&
      err.rejectionClass === "malformed" &&
      /envelope: unknown field extra/.test(err.message),
  );

  // Non-ASCII UTF-8 label exceeding 256 bytes (129 * 2 = 258 UTF-8 bytes, but UTF-16 length is 129)
  const overlongUtf8Domain = "é".repeat(129);
  const longDomainBody = map([
    [text("v"), uint(1n)],
    [text("domain"), text(overlongUtf8Domain)],
    [text("context"), text("tenant-1")],
    [text("signer_id"), text("signer-1")],
    [text("key"), bytes(pubKey)],
    [text("suite"), text("ed25519")],
    [
      text("payload_id"),
      map([
        [text("digest"), bytes(payloadDigest)],
        [text("profile"), text(PROFILE)],
      ]),
    ],
    [text("payload_length"), uint(BigInt(payload.length))],
  ]);
  const longDomainEnv = encodeCanonical(
    map([
      [text("body"), longDomainBody],
      [text("payload"), bytes(payload)],
      [text("signature"), bytes(new Uint8Array(64))],
    ]),
  );
  await assert.rejects(
    () => gate.admitCanonical(longDomainEnv, ctx),
    (err: unknown) =>
      err instanceof AdmissionRejection &&
      err.rejectionClass === "malformed" &&
      /field domain: is too long/.test(err.message),
  );
});
