// Universal signed-and-validated admission gate for both cores
// (slice A9120-signature-gate, #10275; design part A, cross-cutting
// invariants 1, 6 and 7 — statements S1.12–S1.20, S3.4–S3.10,
// S4.19–S4.28).
//
// TypeScript mirror of crates/id-core/src/admission_gate.rs: the
// same pipeline, the same stage order, the same typed rejection
// classes, so an admission decision is identical across the Rust
// core and this hosted worker. Every admission path passes this
// gate before any state transition is accepted; local producers
// sign before entering — there is no unsigned-local exception.
//
// Pipeline: (1) semantic validation of the canonical record,
// (2) signature and payload verification (digest recomputed on
// receipt), (3) signer binding against the directory and the
// authenticated principal, (4) namespace/tenant authorization
// through the injected seam, (5) policy (admitted domains,
// payload budget).
//
// Profile dispatch mirrors the Rust compiled-verifier registry:
// this build compiles the atlas-chunk-sha256-utf8 verifier
// (WebCrypto SHA-256). A payload ID under raw-blake3-256 — or any
// unknown profile — is refused `unsupported`, exactly as a Rust
// node whose dispatch excludes the profile refuses it; the Rust
// core remains the authority for blake3 admissions.

import {
  CborError,
  decodeCanonical,
  encodeCanonical,
  type CborValue,
} from "../../../hosted-primitives/src/canonical-cbor.ts";

/** The stable failure class of a rejection (mirrors the Rust `class()`). */
export type AdmissionRejectionClass =
  | "malformed"
  | "unsupported"
  | "payload"
  | "bad_signature"
  | "signer_binding"
  | "unauthorized"
  | "policy";

/** Typed admission refusal; `rejectionClass` names the gate stage. */
export class AdmissionRejection extends Error {
  readonly rejectionClass: AdmissionRejectionClass;
  constructor(rejectionClass: AdmissionRejectionClass, message: string) {
    super(message);
    this.rejectionClass = rejectionClass;
  }
}

const malformed = (message: string) => new AdmissionRejection("malformed", message);

/** Longest admitted context field, in bytes (mirrors the Rust bound). */
export const MAX_CONTEXT_BYTES = 255;

/**
 * The authenticated tenant/scope context an admission is judged
 * against (the #9083 contract shape, mirroring A9116's mutation
 * context field for field). Authentication happens outside the
 * gate; the gate consumes its result.
 */
export interface AdmissionContext {
  principal: string;
  tenantScope: string;
  authorizationScope: string;
}

const TEXT_ENCODER = new TextEncoder();
const UTF8_FATAL_DECODER = new TextDecoder("utf-8", { fatal: true });

function checkContextField(field: string, text: string): void {
  if (text.length === 0 || text.length > MAX_CONTEXT_BYTES) {
    throw malformed(`context field ${field}: is not 1 to 255 visible ASCII characters`);
  }
  for (let i = 0; i < text.length; i++) {
    const code = text.charCodeAt(i);
    if (code < 0x21 || code > 0x7e) {
      throw malformed(`context field ${field}: is not 1 to 255 visible ASCII characters`);
    }
  }
}

/** A validated admission context; throws `malformed` on a bad field. */
export function admissionContext(principal: string, tenantScope: string, authorizationScope: string): AdmissionContext {
  checkContextField("principal", principal);
  checkContextField("tenant_scope", tenantScope);
  checkContextField("authorization_scope", authorizationScope);
  return { principal, tenantScope, authorizationScope };
}

/** Gate policy: admitted signing domains and the payload budget. */
export interface GatePolicy {
  /** Admitted domains; an empty or absent set admits every domain. */
  admittedDomains?: ReadonlySet<string>;
  /** Payload budget in bytes; defaults to the Rust default content budget. */
  maxPayloadBytes?: number;
}

const DEFAULT_MAX_PAYLOAD_BYTES = 64 * 2 ** 30;

/**
 * Signer binding source: resolves a signer identity to the key
 * registered for it. Unknown signers and key mismatches refuse.
 */
export interface SignerDirectory {
  keyFor(signerId: string): Uint8Array | undefined;
}

/** A {@link SignerDirectory} over a fixed registration table. */
export class StaticSignerDirectory implements SignerDirectory {
  readonly #keys = new Map<string, Uint8Array>();

  register(signerId: string, key: Uint8Array): void {
    this.#keys.set(signerId, new Uint8Array(key));
  }

  keyFor(signerId: string): Uint8Array | undefined {
    return this.#keys.get(signerId);
  }

  /** Removes a registered signer key; returns true if the signer existed. */
  unregister(signerId: string): boolean {
    return this.#keys.delete(signerId);
  }

  /** Whether `signerId` is currently registered in this directory. */
  has(signerId: string): boolean {
    return this.#keys.has(signerId);
  }

  /** Number of registered signers in this directory. */
  size(): number {
    return this.#keys.size;
  }

  /** Sorted snapshot of registered signer IDs for diagnostics. */
  signerIds(): string[] {
    return [...this.#keys.keys()].sort();
  }
}

/** The body fields the authorization seam judges. */
export interface BodyView {
  domain: string;
  context: string;
  signerId: string;
}

/**
 * Namespace/tenant authorization seam. Implementations judge the
 * authenticated context against the body's requested scope and
 * throw an `unauthorized` {@link AdmissionRejection} to refuse.
 */
export interface AdmissionAuthorizer {
  authorize(context: AdmissionContext, body: BodyView): void;
}

/**
 * The shipped authorizer: the body's context (its requested
 * namespace/tenant scope) must equal the authenticated tenant
 * scope exactly (invariant 6).
 */
export class ScopeBindingAuthorizer implements AdmissionAuthorizer {
  authorize(context: AdmissionContext, body: BodyView): void {
    if (body.context !== context.tenantScope) {
      throw new AdmissionRejection(
        "unauthorized",
        `body context ${JSON.stringify(body.context)} is not the authenticated tenant scope ${JSON.stringify(context.tenantScope)}`,
      );
    }
  }
}

/** Proof of admission, minted only by the gate after every check. */
export interface AdmissionReceipt {
  signerId: string;
  tenantScope: string;
  payloadLength: number;
  payloadProfile: string;
  /** Hex digest of the payload under its profile. */
  payloadDigestHex: string;
  /** Hex SHA-256 of the canonical envelope bytes (this build's receipt digest). */
  envelopeDigestHex: string;
}

const SIGNATURE_DOMAIN_PREFIX = TEXT_ENCODER.encode("id/signed-body/v1\0");
const SUITE_ED25519 = "ed25519";
const BODY_VERSION = 1n;
const MAX_LABEL_BYTES = 256;
const PROFILE_ATLAS_SHA256_UTF8 = "atlas-chunk-sha256-utf8";

const BODY_FIELDS = new Set([
  "v",
  "domain",
  "context",
  "subject",
  "graph",
  "predecessor",
  "signer_id",
  "key",
  "suite",
  "payload_id",
  "payload_length",
]);

type MapEntries = [CborValue, CborValue][];

function indexAllowedMap(
  entries: MapEntries,
  what: string,
  allowed: ReadonlySet<string>,
): Map<string, CborValue> {
  const indexed = new Map<string, CborValue>();
  for (const [key, value] of entries) {
    if (key.kind !== "text") {
      throw malformed(`${what}: map keys must be text`);
    }
    if (!allowed.has(key.value)) {
      throw malformed(`${what}: unknown field ${key.value}`);
    }
    if (indexed.has(key.value)) {
      throw malformed(`${what}: duplicate field ${key.value}`);
    }
    indexed.set(key.value, value);
  }
  return indexed;
}

function requireMap(value: CborValue, what: string): MapEntries {
  if (value.kind !== "map") throw malformed(`${what}: is not a map`);
  return value.value;
}

function requireText(value: CborValue | undefined, field: string): string {
  if (value === undefined || value.kind !== "text") {
    throw malformed(`field ${field}: missing or not text`);
  }
  return value.value;
}

function requireBytes(value: CborValue | undefined, field: string): Uint8Array {
  if (value === undefined || value.kind !== "bytes") {
    throw malformed(`field ${field}: missing or not bytes`);
  }
  return value.value;
}

function requireUint(value: CborValue | undefined, field: string): bigint {
  if (value === undefined || value.kind !== "uint") {
    throw malformed(`field ${field}: missing or not an unsigned integer`);
  }
  return value.value;
}

const ENVELOPE_FIELDS = new Set(["body", "payload", "signature"]);
const PAYLOAD_ID_FIELDS = new Set(["profile", "digest"]);

function checkLabel(field: string, label: string): void {
  if (label.length === 0) throw malformed(`field ${field}: must not be empty`);
  let ascii = true;
  for (let i = 0; i < label.length; i++) {
    if (label.charCodeAt(i) > 0x7f) {
      ascii = false;
      break;
    }
  }
  const byteLen = ascii ? label.length : TEXT_ENCODER.encode(label).length;
  if (byteLen > MAX_LABEL_BYTES) throw malformed(`field ${field}: is too long`);
}

function bytesEqual(a: Uint8Array, b: Uint8Array): boolean {
  if (a.length !== b.length) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i += 1) {
    diff |= (a[i] ?? 0) ^ (b[i] ?? 0);
  }
  return diff === 0;
}

const HEX_TABLE: readonly string[] = Array.from({ length: 256 }, (_, i) =>
  i.toString(16).padStart(2, "0"),
);

function toHex(data: Uint8Array): string {
  let out = "";
  for (let i = 0; i < data.length; i++) {
    out += HEX_TABLE[data[i]];
  }
  return out;
}

interface ParsedEnvelope {
  bodyValue: CborValue;
  domain: string;
  context: string;
  signerId: string;
  key: Uint8Array;
  suite: string;
  payloadProfile: string;
  payloadDigest: Uint8Array;
  payloadLength: bigint;
  payload: Uint8Array;
  signature: Uint8Array;
}

/** Strict structural extraction, mirroring the Rust `Fields` discipline. */
function parseEnvelope(decoded: CborValue): ParsedEnvelope {
  const envelope = indexAllowedMap(requireMap(decoded, "envelope"), "envelope", ENVELOPE_FIELDS);
  const bodyValue = envelope.get("body");
  if (bodyValue === undefined) throw malformed("field body: missing");
  const body = indexAllowedMap(requireMap(bodyValue, "body"), "body", BODY_FIELDS);
  const version = requireUint(body.get("v"), "v");
  if (version !== BODY_VERSION) {
    throw new AdmissionRejection("unsupported", `unsupported body version ${version}`);
  }
  const payloadIdValue = body.get("payload_id");
  if (payloadIdValue === undefined) throw malformed("field payload_id: missing");
  const payloadId = indexAllowedMap(
    requireMap(payloadIdValue, "payload_id"),
    "payload_id",
    PAYLOAD_ID_FIELDS,
  );
  return {
    bodyValue,
    domain: requireText(body.get("domain"), "domain"),
    context: requireText(body.get("context"), "context"),
    signerId: requireText(body.get("signer_id"), "signer_id"),
    key: requireBytes(body.get("key"), "key"),
    suite: requireText(body.get("suite"), "suite"),
    payloadProfile: requireText(payloadId.get("profile"), "payload_id.profile"),
    payloadDigest: requireBytes(payloadId.get("digest"), "payload_id.digest"),
    payloadLength: requireUint(body.get("payload_length"), "payload_length"),
    payload: requireBytes(envelope.get("payload"), "payload"),
    signature: requireBytes(envelope.get("signature"), "signature"),
  };
}

/** The exact bytes the body signature covers (mirrors the Rust preimage). */
function signaturePreimage(bodyValue: CborValue, domain: string): Uint8Array {
  const encoded = encodeCanonical(bodyValue);
  const domainBytes = TEXT_ENCODER.encode(domain);
  const out = new Uint8Array(SIGNATURE_DOMAIN_PREFIX.length + 4 + domainBytes.length + encoded.length);
  let pos = 0;
  out.set(SIGNATURE_DOMAIN_PREFIX, pos);
  pos += SIGNATURE_DOMAIN_PREFIX.length;
  new DataView(out.buffer).setUint32(pos, domainBytes.length, false);
  pos += 4;
  out.set(domainBytes, pos);
  pos += domainBytes.length;
  out.set(encoded, pos);
  return out;
}

const DEFAULT_MAX_KEY_CACHE_SIZE = 256;

/** Optional runtime tuning for {@link AdmissionGate}. */
export interface AdmissionGateOptions {
  /** Maximum number of imported Ed25519 CryptoKeys cached per gate instance (0 disables caching). */
  maxKeyCacheSize?: number;
  /** Optional raw CBOR envelope byte cap enforced before decoding (throws `policy` rejection). */
  maxEnvelopeBytes?: number;
}

/** Point-in-time admission and per-stage rejection telemetry for {@link AdmissionGate}. */
export interface AdmissionGateStats {
  readonly admitted: number;
  readonly rejected: number;
  readonly rejectionsByClass: Readonly<Record<AdmissionRejectionClass, number>>;
}

const DEFAULT_BATCH_CONCURRENCY = 8;

/** Options for {@link AdmissionGate.admitCanonicalBatch}. */
export interface AdmissionBatchOptions {
  /** Maximum number of envelopes verified concurrently (default 8). */
  concurrency?: number;
}

/** Per-envelope result returned by {@link AdmissionGate.admitCanonicalBatch}. */
export type AdmissionBatchOutcome =
  | { readonly ok: true; readonly receipt: AdmissionReceipt }
  | { readonly ok: false; readonly error: AdmissionRejection };

/** Aggregate acceptance rate and per-stage rejection counts for a batch run. */
export interface AdmissionBatchSummary {
  readonly total: number;
  readonly admitted: number;
  readonly rejected: number;
  readonly acceptanceRate: number;
  readonly rejectionsByClass: Readonly<Record<AdmissionRejectionClass, number>>;
}

/** Summarizes a completed {@link AdmissionGate.admitCanonicalBatch} result array. */
export function summarizeAdmissionBatch(outcomes: readonly AdmissionBatchOutcome[]): AdmissionBatchSummary {
  const rejectionsByClass: Record<AdmissionRejectionClass, number> = {
    malformed: 0,
    unsupported: 0,
    payload: 0,
    bad_signature: 0,
    signer_binding: 0,
    unauthorized: 0,
    policy: 0,
  };
  let admitted = 0;
  let rejected = 0;
  for (const item of outcomes) {
    if (item.ok) {
      admitted += 1;
    } else {
      rejected += 1;
      rejectionsByClass[item.error.rejectionClass] += 1;
    }
  }
  const total = outcomes.length;
  return {
    total,
    admitted,
    rejected,
    acceptanceRate: total === 0 ? 0 : admitted / total,
    rejectionsByClass,
  };
}

/** Snapshot of the admission gate's Ed25519 CryptoKey LRU cache telemetry. */
export interface KeyCacheStats {
  readonly size: number;
  readonly maxSize: number;
  readonly hits: number;
  readonly misses: number;
  readonly evictions: number;
  readonly coalescedImports: number;
}

/** Snapshot of the admission gate's Ed25519 CryptoKey LRU cache telemetry. */
export interface KeyCacheStats {
  readonly size: number;
  readonly maxSize: number;
  readonly hits: number;
  readonly misses: number;
  readonly evictions: number;
  readonly coalescedImports: number;
}

/** The admission gate. One gate, every path. */
export class AdmissionGate {
  readonly #policy: GatePolicy;
  readonly #directory: SignerDirectory;
  readonly #authorizer: AdmissionAuthorizer;
  readonly #maxKeyCacheSize: number;
  readonly #maxEnvelopeBytes: number | undefined;
  readonly #keyCache = new Map<string, CryptoKey>();
  readonly #pendingKeyImports = new Map<string, Promise<CryptoKey>>();
  #keyCacheEpoch = 0;
  #keyCacheHits = 0;
  #keyCacheMisses = 0;
  #keyCacheEvictions = 0;
  #keyCacheCoalesced = 0;
  #admitted = 0;
  #rejected = 0;
  #rejectionsByClass: Record<AdmissionRejectionClass, number> = {
    malformed: 0,
    unsupported: 0,
    payload: 0,
    bad_signature: 0,
    signer_binding: 0,
    unauthorized: 0,
    policy: 0,
  };

  constructor(
    policy: GatePolicy,
    directory: SignerDirectory,
    authorizer: AdmissionAuthorizer,
    options?: AdmissionGateOptions,
  ) {
    this.#policy = policy;
    this.#directory = directory;
    this.#authorizer = authorizer;
    const maxKeyCacheSize = options?.maxKeyCacheSize ?? DEFAULT_MAX_KEY_CACHE_SIZE;
    if (!Number.isSafeInteger(maxKeyCacheSize) || maxKeyCacheSize < 0) {
      throw new RangeError(`invalid maxKeyCacheSize: ${String(maxKeyCacheSize)}`);
    }
    this.#maxKeyCacheSize = maxKeyCacheSize;
    if (options?.maxEnvelopeBytes !== undefined) {
      if (!Number.isSafeInteger(options.maxEnvelopeBytes) || options.maxEnvelopeBytes < 0) {
        throw new RangeError(`invalid maxEnvelopeBytes: ${String(options.maxEnvelopeBytes)}`);
      }
      this.#maxEnvelopeBytes = options.maxEnvelopeBytes;
    }
  }

  /** Returns a point-in-time snapshot of Ed25519 key-cache telemetry. */
  keyCacheStats(): KeyCacheStats {
    return {
      size: this.#keyCache.size,
      maxSize: this.#maxKeyCacheSize,
      hits: this.#keyCacheHits,
      misses: this.#keyCacheMisses,
      evictions: this.#keyCacheEvictions,
      coalescedImports: this.#keyCacheCoalesced,
    };
  }

  /**
   * Clears cached CryptoKey entries (for example after signer key rotation or
   * memory pressure) while retaining monotonic lifetime telemetry counters.
   */
  clearKeyCache(): void {
    this.#keyCache.clear();
  }

  /** Returns a point-in-time snapshot of admission acceptance and per-class rejection counts. */
  stats(): AdmissionGateStats {
    return {
      admitted: this.#admitted,
      rejected: this.#rejected,
      rejectionsByClass: { ...this.#rejectionsByClass },
    };
  }

  /** Resets admission and rejection counters without clearing the Ed25519 key cache. */
  resetStats(): void {
    this.#admitted = 0;
    this.#rejected = 0;
    this.#rejectionsByClass = {
      malformed: 0,
      unsupported: 0,
      payload: 0,
      bad_signature: 0,
      signer_binding: 0,
      unauthorized: 0,
      policy: 0,
    };
  }

  /**
   * Evicts a single raw Ed25519 public key from the LRU CryptoKey cache
   * without cold-flushing unrelated warm signers.
   */
  evictKey(rawKey: Uint8Array): boolean {
    return this.#keyCache.delete(toHex(rawKey));
  }

  /** Fraction of key-cache lookups served from cache (`0` before any lookup). */
  keyCacheHitRate(): number {
    const total = this.#keyCacheHits + this.#keyCacheMisses;
    return total === 0 ? 0 : this.#keyCacheHits / total;
  }

  /** Resets key-cache telemetry counters for per-window scrapes while keeping warm entries. */
  resetKeyCacheStats(): void {
    this.#keyCacheHits = 0;
    this.#keyCacheMisses = 0;
    this.#keyCacheEvictions = 0;
    this.#keyCacheCoalesced = 0;
  }

  /** Returns a point-in-time snapshot of Ed25519 key-cache telemetry. */
  keyCacheStats(): KeyCacheStats {
    return {
      size: this.#keyCache.size,
      maxSize: this.#maxKeyCacheSize,
      hits: this.#keyCacheHits,
      misses: this.#keyCacheMisses,
      evictions: this.#keyCacheEvictions,
      coalescedImports: this.#keyCacheCoalesced,
    };
  }

  /**
   * Clears cached CryptoKey entries (for example after signer key rotation or
   * memory pressure) while retaining monotonic lifetime telemetry counters.
   * Advances the cache epoch so any in-flight `importKey` started before the
   * clear does not repopulate the cache when it settles.
   */
  clearKeyCache(): void {
    this.#keyCacheEpoch += 1;
    this.#keyCache.clear();
  }

  /** Returns a point-in-time snapshot of admission acceptance and per-class rejection counts. */
  stats(): AdmissionGateStats {
    return {
      admitted: this.#admitted,
      rejected: this.#rejected,
      rejectionsByClass: { ...this.#rejectionsByClass },
    };
  }

  /** Resets admission and rejection counters without clearing the Ed25519 key cache. */
  resetStats(): void {
    this.#admitted = 0;
    this.#rejected = 0;
    this.#rejectionsByClass = {
      malformed: 0,
      unsupported: 0,
      payload: 0,
      bad_signature: 0,
      signer_binding: 0,
      unauthorized: 0,
      policy: 0,
    };
  }

  /**
   * Runs the full admission pipeline over canonical envelope
   * bytes. Resolves with the receipt on acceptance; rejects with
   * an {@link AdmissionRejection} naming the failing stage.
   */
  async admitCanonical(bytes: Uint8Array, context: AdmissionContext): Promise<AdmissionReceipt> {
    try {
      const receipt = await this.#admitCanonicalInner(bytes, context);
      this.#admitted += 1;
      return receipt;
    } catch (error) {
      if (error instanceof AdmissionRejection) {
        this.#rejected += 1;
        this.#rejectionsByClass[error.rejectionClass] += 1;
      }
      throw error;
    }
  }

  /**
   * Verifies a batch of canonical envelopes with bounded concurrency while
   * preserving input order. Individual {@link AdmissionRejection} errors are
   * captured per element so one invalid envelope never aborts the batch; any
   * unexpected non-rejection error still propagates.
   */
  async admitCanonicalBatch(
    envelopes: readonly Uint8Array[],
    context: AdmissionContext,
    options?: AdmissionBatchOptions,
  ): Promise<AdmissionBatchOutcome[]> {
    const concurrency = options?.concurrency ?? DEFAULT_BATCH_CONCURRENCY;
    if (!Number.isSafeInteger(concurrency) || concurrency < 1) {
      throw new RangeError(`invalid batch concurrency: ${String(concurrency)}`);
    }
    if (envelopes.length === 0) return [];
    const results = new Array<AdmissionBatchOutcome>(envelopes.length);
    let nextIndex = 0;
    const workerCount = Math.min(concurrency, envelopes.length);
    const workers: Promise<void>[] = [];
    for (let w = 0; w < workerCount; w += 1) {
      workers.push(
        (async () => {
          while (true) {
            const index = nextIndex;
            if (index >= envelopes.length) return;
            nextIndex += 1;
            try {
              const receipt = await this.admitCanonical(envelopes[index], context);
              results[index] = { ok: true, receipt };
            } catch (error) {
              if (error instanceof AdmissionRejection) {
                results[index] = { ok: false, error };
                continue;
              }
              throw error;
            }
          }
        })(),
      );
    }
    await Promise.all(workers);
    return results;
  }

  async #admitCanonicalInner(bytes: Uint8Array, context: AdmissionContext): Promise<AdmissionReceipt> {
    if (this.#maxEnvelopeBytes !== undefined && bytes.length > this.#maxEnvelopeBytes) {
      throw new AdmissionRejection(
        "policy",
        `envelope of ${bytes.length} bytes exceeds the maximum of ${this.#maxEnvelopeBytes} bytes`,
      );
    }
    // Stage 1 — semantic validation: canonical decode, strict
    // field sets, label bounds, canonical round trip.
    let decoded: CborValue;
    try {
      decoded = decodeCanonical(bytes);
    } catch (error) {
      if (error instanceof CborError) throw malformed(`envelope encoding: ${error.message}`);
      throw error;
    }
    const parsed = parseEnvelope(decoded);
    checkLabel("domain", parsed.domain);
    checkLabel("context", parsed.context);
    if (!bytesEqual(encodeCanonical(decoded), bytes)) {
      throw malformed("envelope: is not in canonical form");
    }
    if (parsed.key.length !== 32) throw malformed("field key: has the wrong length");
    if (parsed.signature.length !== 64) {
      throw malformed("field signature: has the wrong length");
    }
    if (parsed.payloadDigest.length !== 32) {
      throw malformed("field payload_id.digest: has the wrong length");
    }

    // Stage 2 — signature and payload verification.
    if (parsed.suite !== SUITE_ED25519) {
      throw new AdmissionRejection("unsupported", `unsupported signature suite ${JSON.stringify(parsed.suite)}`);
    }
    if (BigInt(parsed.payload.length) !== parsed.payloadLength) {
      throw new AdmissionRejection(
        "payload",
        `payload is ${parsed.payload.length} bytes but the body commits ${parsed.payloadLength}`,
      );
    }
    await this.#verifyPayloadDigest(parsed);
    await this.#verifySignature(parsed);

    // Stage 3 — signer binding.
    const registered = this.#directory.keyFor(parsed.signerId);
    if (registered === undefined) {
      throw new AdmissionRejection(
        "signer_binding",
        `signer ${JSON.stringify(parsed.signerId)}: signer is not registered in the directory`,
      );
    }
    if (!bytesEqual(registered, parsed.key)) {
      throw new AdmissionRejection(
        "signer_binding",
        `signer ${JSON.stringify(parsed.signerId)}: registered key does not match the body key`,
      );
    }
    if (context.principal !== parsed.signerId) {
      throw new AdmissionRejection(
        "signer_binding",
        `signer ${JSON.stringify(parsed.signerId)}: the authenticated principal is not the signer`,
      );
    }

    // Stage 4 — namespace/tenant authorization (injected seam).
    this.#authorizer.authorize(context, {
      domain: parsed.domain,
      context: parsed.context,
      signerId: parsed.signerId,
    });

    // Stage 5 — policy: admitted domain and payload budget.
    const admitted = this.#policy.admittedDomains;
    if (admitted !== undefined && admitted.size > 0 && !admitted.has(parsed.domain)) {
      throw new AdmissionRejection("policy", `domain ${JSON.stringify(parsed.domain)} is not admitted by policy`);
    }
    const maxPayload = this.#policy.maxPayloadBytes ?? DEFAULT_MAX_PAYLOAD_BYTES;
    if (!Number.isSafeInteger(maxPayload) || maxPayload < 0) {
      throw new AdmissionRejection("policy", `invalid policy maximum payload budget: ${String(maxPayload)}`);
    }
    if (parsed.payloadLength > BigInt(maxPayload)) {
      throw new AdmissionRejection(
        "policy",
        `payload of ${parsed.payloadLength} bytes exceeds the policy maximum of ${maxPayload} bytes`,
      );
    }

    const envelopeDigest = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes as BufferSource));
    return {
      signerId: parsed.signerId,
      tenantScope: parsed.context,
      payloadLength: parsed.payload.length,
      payloadProfile: parsed.payloadProfile,
      payloadDigestHex: toHex(parsed.payloadDigest),
      envelopeDigestHex: toHex(envelopeDigest),
    };
  }

  async #verifyPayloadDigest(parsed: ParsedEnvelope): Promise<void> {
    if (parsed.payloadProfile === PROFILE_ATLAS_SHA256_UTF8) {
      // The atlas profile is defined over UTF-8 text.
      try {
        UTF8_FATAL_DECODER.decode(parsed.payload);
      } catch {
        throw new AdmissionRejection("payload", "atlas-chunk-sha256-utf8 is defined over UTF-8 text");
      }
      const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", parsed.payload as BufferSource));
      if (!bytesEqual(digest, parsed.payloadDigest)) {
        throw new AdmissionRejection("payload", "payload digest does not match the payload ID");
      }
      return;
    }
    // raw-blake3-256 has no compiled verifier in this build; an
    // unknown profile is unsupported on any build.
    throw new AdmissionRejection("unsupported", `unsupported content profile ${JSON.stringify(parsed.payloadProfile)}`);
  }

  async #verifySignature(parsed: ParsedEnvelope): Promise<void> {
    const cacheKey = toHex(parsed.key);
    let key = this.#keyCache.get(cacheKey);
    if (key !== undefined) {
      this.#keyCacheHits += 1;
      // Refresh LRU order on cache hit.
      this.#keyCache.delete(cacheKey);
      this.#keyCache.set(cacheKey, key);
    } else {
      this.#keyCacheMisses += 1;
      const cacheEpoch = this.#keyCacheEpoch;
      // Coalesce concurrent cold-cache imports for the same raw public key.
      let pending = this.#pendingKeyImports.get(cacheKey);
      if (pending === undefined) {
        pending = crypto.subtle
          .importKey("raw", parsed.key as BufferSource, "Ed25519", false, ["verify"])
          .finally(() => {
            this.#pendingKeyImports.delete(cacheKey);
          });
        this.#pendingKeyImports.set(cacheKey, pending);
      } else {
        this.#keyCacheCoalesced += 1;
      }
      try {
        key = await pending;
      } catch {
        throw new AdmissionRejection(
          "signer_binding",
          `signer ${JSON.stringify(parsed.signerId)}: the body key is not a valid Ed25519 public key`,
        );
      }
      if (this.#maxKeyCacheSize > 0 && cacheEpoch === this.#keyCacheEpoch) {
        if (this.#keyCache.has(cacheKey)) {
          this.#keyCache.delete(cacheKey);
        } else if (this.#keyCache.size >= this.#maxKeyCacheSize) {
          const oldest = this.#keyCache.keys().next().value;
          if (oldest !== undefined) {
            this.#keyCache.delete(oldest);
            this.#keyCacheEvictions += 1;
          }
        }
        this.#keyCache.set(cacheKey, key);
      }
    }
    const ok = await crypto.subtle.verify(
      "Ed25519",
      key,
      parsed.signature as BufferSource,
      signaturePreimage(parsed.bodyValue, parsed.domain) as BufferSource,
    );
    if (!ok) throw new AdmissionRejection("bad_signature", "signature does not verify");
  }
}
