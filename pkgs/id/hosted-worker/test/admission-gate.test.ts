import { test } from "node:test";
import assert from "node:assert/strict";

import {
  AdmissionGate,
  AdmissionRejection,
  ScopeBindingAuthorizer,
  StaticSignerDirectory,
  admissionContext,
  type AdmissionContext,
} from "../src/admission-gate.ts";
import { encodeCanonical, type CborValue } from "../../../hosted-primitives/src/canonical-cbor.ts";

// Mirror of crates/id-core/tests/admission_gate.rs: the same
// actor table and the same scenario → rejection-class table, so
// the hosted worker's gate is held to the Rust gate's decisions.
// Payloads use the atlas-chunk-sha256-utf8 profile — the profile
// this build compiles a verifier for.

const DOMAIN = "id/atlas";
const OTHER_DOMAIN = "id/other";
const PROFILE = "atlas-chunk-sha256-utf8";

const text = (value: string): CborValue => ({ kind: "text", value });
const bytes = (value: Uint8Array): CborValue => ({ kind: "bytes", value });
const uint = (value: bigint): CborValue => ({ kind: "uint", value });
const map = (entries: [CborValue, CborValue][]): CborValue => ({
  kind: "map",
  value: entries,
});

const encoder = new TextEncoder();

function toHex(data: Uint8Array): string {
  return [...data].map((b) => b.toString(16).padStart(2, "0")).join("");
}

async function sha256(data: Uint8Array): Promise<Uint8Array> {
  return new Uint8Array(await crypto.subtle.digest("SHA-256", data as BufferSource));
}

interface Actor {
  signerId: string;
  pair: CryptoKeyPair;
  publicRaw: Uint8Array;
}

async function makeActor(signerId: string): Promise<Actor> {
  const pair = (await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"])) as CryptoKeyPair;
  const publicRaw = new Uint8Array(await crypto.subtle.exportKey("raw", pair.publicKey));
  return { signerId, pair, publicRaw };
}

const alice = await makeActor("alice");
const bob = await makeActor("bob");
const mallory = await makeActor("mallory");

function directory(): StaticSignerDirectory {
  const dir = new StaticSignerDirectory();
  dir.register("alice", alice.publicRaw);
  dir.register("bob", bob.publicRaw);
  return dir;
}

function gate(policy?: { admittedDomains?: Set<string>; maxPayloadBytes?: number }): AdmissionGate {
  return new AdmissionGate(
    policy ?? { admittedDomains: new Set([DOMAIN]), maxPayloadBytes: 64 },
    directory(),
    new ScopeBindingAuthorizer(),
  );
}

function context(principal: string, tenant: string): AdmissionContext {
  return admissionContext(principal, tenant, "admission:write");
}

/** The signature preimage, built independently of the gate's own copy. */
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

interface EnvelopeOptions {
  actor: Actor;
  tenant: string;
  domain: string;
  payload: Uint8Array;
  profile?: string;
  digestOverride?: Uint8Array;
  signWith?: CryptoKey;
  signatureOverride?: Uint8Array;
}

async function buildEnvelope(opts: EnvelopeOptions): Promise<Uint8Array> {
  const digest = opts.digestOverride ?? (await sha256(opts.payload));
  const body = map([
    [text("v"), uint(1n)],
    [text("domain"), text(opts.domain)],
    [text("context"), text(opts.tenant)],
    [text("signer_id"), text(opts.actor.signerId)],
    [text("key"), bytes(opts.actor.publicRaw)],
    [text("suite"), text("ed25519")],
    [
      text("payload_id"),
      map([
        [text("digest"), bytes(digest)],
        [text("profile"), text(opts.profile ?? PROFILE)],
      ]),
    ],
    [text("payload_length"), uint(BigInt(opts.payload.length))],
  ]);
  const signature =
    opts.signatureOverride ??
    new Uint8Array(
      await crypto.subtle.sign(
        "Ed25519",
        opts.signWith ?? opts.actor.pair.privateKey,
        signaturePreimage(body, opts.domain) as BufferSource,
      ),
    );
  return encodeCanonical(
    map([
      [text("body"), body],
      [text("payload"), bytes(opts.payload)],
      [text("signature"), bytes(signature)],
    ]),
  );
}

async function rejectionClass(promise: Promise<unknown>): Promise<string> {
  try {
    await promise;
  } catch (error) {
    assert.ok(error instanceof AdmissionRejection, `expected AdmissionRejection, got ${error}`);
    return error.rejectionClass;
  }
  assert.fail("expected the admission to be rejected");
}

const payload = encoder.encode("hello atlas");

test("valid producer is admitted with a full receipt", async () => {
  const envelope = await buildEnvelope({
    actor: alice,
    tenant: "tenant-a",
    domain: DOMAIN,
    payload,
  });
  const receipt = await gate().admitCanonical(envelope, context("alice", "tenant-a"));
  assert.equal(receipt.signerId, "alice");
  assert.equal(receipt.tenantScope, "tenant-a");
  assert.equal(receipt.payloadLength, payload.length);
  assert.equal(receipt.payloadProfile, PROFILE);
  assert.equal(receipt.payloadDigestHex, toHex(await sha256(payload)));
});

test("tampered payload is refused at the payload stage", async () => {
  const envelope = await buildEnvelope({
    actor: alice,
    tenant: "tenant-a",
    domain: DOMAIN,
    payload: encoder.encode("forged payload"),
    digestOverride: await sha256(payload),
  });
  assert.equal(await rejectionClass(gate().admitCanonical(envelope, context("alice", "tenant-a"))), "payload");
});

test("forged and unsigned envelopes are refused as bad signatures", async () => {
  const forged = await buildEnvelope({
    actor: alice,
    tenant: "tenant-a",
    domain: DOMAIN,
    payload,
    signWith: bob.pair.privateKey,
  });
  assert.equal(await rejectionClass(gate().admitCanonical(forged, context("alice", "tenant-a"))), "bad_signature");

  // Invariant 1: no unsigned-local exception.
  const unsigned = await buildEnvelope({
    actor: alice,
    tenant: "tenant-a",
    domain: DOMAIN,
    payload,
    signatureOverride: new Uint8Array(64),
  });
  assert.equal(await rejectionClass(gate().admitCanonical(unsigned, context("alice", "tenant-a"))), "bad_signature");
});

test("unknown signer and wrong principal fail signer binding", async () => {
  const unknown = await buildEnvelope({
    actor: mallory,
    tenant: "tenant-a",
    domain: DOMAIN,
    payload,
  });
  assert.equal(await rejectionClass(gate().admitCanonical(unknown, context("mallory", "tenant-a"))), "signer_binding");

  const alices = await buildEnvelope({
    actor: alice,
    tenant: "tenant-a",
    domain: DOMAIN,
    payload,
  });
  assert.equal(await rejectionClass(gate().admitCanonical(alices, context("bob", "tenant-a"))), "signer_binding");
});

test("wrong tenant scope is unauthorized", async () => {
  const envelope = await buildEnvelope({
    actor: alice,
    tenant: "tenant-a",
    domain: DOMAIN,
    payload,
  });
  assert.equal(await rejectionClass(gate().admitCanonical(envelope, context("alice", "tenant-b"))), "unauthorized");
});

test("oversized payload and unadmitted domain are policy refusals", async () => {
  const oversized = await buildEnvelope({
    actor: alice,
    tenant: "tenant-a",
    domain: DOMAIN,
    payload: encoder.encode("123456789"),
  });
  const smallGate = gate({ admittedDomains: new Set([DOMAIN]), maxPayloadBytes: 8 });
  assert.equal(await rejectionClass(smallGate.admitCanonical(oversized, context("alice", "tenant-a"))), "policy");

  const otherDomain = await buildEnvelope({
    actor: alice,
    tenant: "tenant-a",
    domain: OTHER_DOMAIN,
    payload,
  });
  assert.equal(await rejectionClass(gate().admitCanonical(otherDomain, context("alice", "tenant-a"))), "policy");
});

test("garbage bytes are malformed; the blake3 profile is unsupported in this build", async () => {
  assert.equal(
    await rejectionClass(gate().admitCanonical(new Uint8Array(24).fill(0xff), context("alice", "tenant-a"))),
    "malformed",
  );

  const blake3 = await buildEnvelope({
    actor: alice,
    tenant: "tenant-a",
    domain: DOMAIN,
    payload,
    profile: "raw-blake3-256",
    digestOverride: new Uint8Array(32),
  });
  assert.equal(await rejectionClass(gate().admitCanonical(blake3, context("alice", "tenant-a"))), "unsupported");
});

test("context fields are validated", () => {
  assert.throws(
    () => admissionContext("", "tenant-a", "admission:write"),
    (error: unknown) => error instanceof AdmissionRejection && error.rejectionClass === "malformed",
  );
  assert.throws(
    () => admissionContext("alice", "tenant a", "admission:write"),
    (error: unknown) => error instanceof AdmissionRejection && error.rejectionClass === "malformed",
  );
  assert.ok(admissionContext("alice", "tenant-a", "x".repeat(255)));
});

async function withImportKeySpy<T>(fn: (getCount: () => number) => Promise<T>): Promise<T> {
  const original = crypto.subtle.importKey.bind(crypto.subtle);
  let calls = 0;
  crypto.subtle.importKey = (async (...args: Parameters<SubtleCrypto["importKey"]>) => {
    calls += 1;
    return original(...args);
  }) as SubtleCrypto["importKey"];
  try {
    return await fn(() => calls);
  } finally {
    crypto.subtle.importKey = original;
  }
}

test("AdmissionGate caches imported Ed25519 CryptoKeys across repeated admissions", async () => {
  const g = gate();
  const env1 = await buildEnvelope({
    actor: alice,
    tenant: "tenant-a",
    domain: DOMAIN,
    payload: encoder.encode("one"),
  });
  const env2 = await buildEnvelope({
    actor: alice,
    tenant: "tenant-a",
    domain: DOMAIN,
    payload: encoder.encode("two"),
  });
  const envBob = await buildEnvelope({
    actor: bob,
    tenant: "tenant-a",
    domain: DOMAIN,
    payload: encoder.encode("bob"),
  });

  await withImportKeySpy(async (calls) => {
    await g.admitCanonical(env1, context("alice", "tenant-a"));
    assert.equal(calls(), 1);
    await g.admitCanonical(env2, context("alice", "tenant-a"));
    assert.equal(calls(), 1, "second admission for alice reuses cached CryptoKey");
    await g.admitCanonical(envBob, context("bob", "tenant-a"));
    assert.equal(calls(), 2, "distinct signer triggers a new import");
    await g.admitCanonical(envBob, context("bob", "tenant-a"));
    assert.equal(calls(), 2, "second admission for bob reuses cached CryptoKey");
  });
});

test("AdmissionGate evicts the least-recently-used CryptoKey when capacity is exceeded", async () => {
  const g = new AdmissionGate(
    { admittedDomains: new Set([DOMAIN]), maxPayloadBytes: 64 },
    directory(),
    new ScopeBindingAuthorizer(),
    { maxKeyCacheSize: 2 },
  );
  const envAlice = await buildEnvelope({ actor: alice, tenant: "tenant-a", domain: DOMAIN, payload });
  const envBob = await buildEnvelope({ actor: bob, tenant: "tenant-a", domain: DOMAIN, payload });
  const envMallory = await buildEnvelope({ actor: mallory, tenant: "tenant-a", domain: DOMAIN, payload });

  await withImportKeySpy(async (calls) => {
    await g.admitCanonical(envAlice, context("alice", "tenant-a")); // cache: [alice]
    await g.admitCanonical(envBob, context("bob", "tenant-a")); // cache: [alice, bob]
    assert.equal(calls(), 2);

    // Access alice to make bob the LRU entry: cache becomes [bob, alice].
    await g.admitCanonical(envAlice, context("alice", "tenant-a"));
    assert.equal(calls(), 2);

    // Mallory verifies signature before signer_binding rejects, so her valid key enters cache and evicts bob.
    assert.equal(await rejectionClass(g.admitCanonical(envMallory, context("mallory", "tenant-a"))), "signer_binding");
    assert.equal(calls(), 3); // cache: [alice, mallory]

    // Alice is still cached.
    await g.admitCanonical(envAlice, context("alice", "tenant-a"));
    assert.equal(calls(), 3);

    // Bob was evicted, so bob requires a fresh importKey call.
    await g.admitCanonical(envBob, context("bob", "tenant-a"));
    assert.equal(calls(), 4);
  });
});

test("AdmissionGate does not cache failed importKey calls and validates cache size", async () => {
  assert.throws(
    () =>
      new AdmissionGate({ admittedDomains: new Set([DOMAIN]) }, directory(), new ScopeBindingAuthorizer(), {
        maxKeyCacheSize: -1,
      }),
    RangeError,
  );
  assert.throws(
    () =>
      new AdmissionGate({ admittedDomains: new Set([DOMAIN]) }, directory(), new ScopeBindingAuthorizer(), {
        maxKeyCacheSize: 1.5,
      }),
    RangeError,
  );

  // maxKeyCacheSize: 0 disables caching completely.
  const noCache = new AdmissionGate(
    { admittedDomains: new Set([DOMAIN]), maxPayloadBytes: 64 },
    directory(),
    new ScopeBindingAuthorizer(),
    { maxKeyCacheSize: 0 },
  );
  const envAlice = await buildEnvelope({ actor: alice, tenant: "tenant-a", domain: DOMAIN, payload });
  await withImportKeySpy(async (calls) => {
    await noCache.admitCanonical(envAlice, context("alice", "tenant-a"));
    await noCache.admitCanonical(envAlice, context("alice", "tenant-a"));
    assert.equal(calls(), 2);
  });

  // Invalid raw key that fails crypto.subtle.importKey must never be cached.
  const g = gate();
  const badKeyActor: Actor = { ...alice, publicRaw: new Uint8Array(32).fill(0xff) };
  const badEnv = await buildEnvelope({ actor: badKeyActor, tenant: "tenant-a", domain: DOMAIN, payload });
  let failedCalls = 0;
  const origImport = crypto.subtle.importKey.bind(crypto.subtle);
  crypto.subtle.importKey = (async () => {
    failedCalls += 1;
    throw new Error("simulated invalid Ed25519 key");
  }) as SubtleCrypto["importKey"];
  try {
    assert.equal(await rejectionClass(g.admitCanonical(badEnv, context("alice", "tenant-a"))), "signer_binding");
    assert.equal(await rejectionClass(g.admitCanonical(badEnv, context("alice", "tenant-a"))), "signer_binding");
  } finally {
    crypto.subtle.importKey = origImport;
  }
  assert.equal(failedCalls, 2, "failed importKey calls must not be cached");
});

test("concurrent cold-cache admissions for the same signer coalesce key imports", async () => {
  const payload = encoder.encode("burst-admission");
  const envelope = await buildEnvelope({ actor: alice, tenant: "tenant-a", domain: DOMAIN, payload });
  const g = gate();
  const ctx = context("alice", "tenant-a");

  let importCalls = 0;
  const originalImportKey = crypto.subtle.importKey.bind(crypto.subtle);
  crypto.subtle.importKey = ((...args: Parameters<SubtleCrypto["importKey"]>) => {
    importCalls += 1;
    return originalImportKey(...args);
  }) as SubtleCrypto["importKey"];

  try {
    const receipts = await Promise.all([
      g.admitCanonical(envelope, ctx),
      g.admitCanonical(envelope, ctx),
      g.admitCanonical(envelope, ctx),
      g.admitCanonical(envelope, ctx),
    ]);
    assert.equal(receipts.length, 4);
    assert.equal(importCalls, 1, "concurrent cold-cache requests must share a single importKey call");
  } finally {
    crypto.subtle.importKey = originalImportKey;
  }
});

test("parseEnvelope rejects non-text CBOR map keys and unknown payload_id fields", async () => {
  const payload = encoder.encode("strict-keys");
  const digest = await sha256(payload);
  const badPayloadIdBody = map([
    [text("v"), uint(1n)],
    [text("domain"), text(DOMAIN)],
    [text("context"), text("tenant-a")],
    [text("signer_id"), text("alice")],
    [text("key"), bytes(alice.publicRaw)],
    [text("suite"), text("ed25519")],
    [
      text("payload_id"),
      map([
        [text("digest"), bytes(digest)],
        [text("extra"), text("nope")],
        [text("profile"), text(PROFILE)],
      ]),
    ],
    [text("payload_length"), uint(BigInt(payload.length))],
  ]);
  const badEnv = encodeCanonical(
    map([
      [text("body"), badPayloadIdBody],
      [text("payload"), bytes(payload)],
      [text("signature"), bytes(new Uint8Array(64))],
    ]),
  );
  await assert.rejects(
    gate().admitCanonical(badEnv, context("alice", "tenant-a")),
    (err: unknown) => err instanceof AdmissionRejection && err.rejectionClass === "malformed",
  );

  const nonTextKeyEnv = encodeCanonical(
    map([
      [uint(0n), text("smuggled")],
      [text("body"), badPayloadIdBody],
      [text("payload"), bytes(payload)],
      [text("signature"), bytes(new Uint8Array(64))],
    ]),
  );
  await assert.rejects(
    gate().admitCanonical(nonTextKeyEnv, context("alice", "tenant-a")),
    (err: unknown) => err instanceof AdmissionRejection && err.rejectionClass === "malformed",
  );
});
