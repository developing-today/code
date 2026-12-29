// Bridge authentication: ID-key proof against the binding contract.
//
// A bridge session or HTTPS call is authenticated twice over, like
// every other route in this package: the front door's routed
// binding guard (the caller is the bound account), and a proof that
// the caller holds the ID key the binding record names — the
// current Iroh root key of binding #3808's BindingRecord. The proof
// is an Ed25519 signature by that key over a transcript naming the
// binding, a single-use server nonce, the leg being authenticated,
// and the hash of the body it authorizes:
//
//   id.bridge-auth.v1\n<binding_id>\n<nonce hex>\n<context>\n<body hash hex>
//
// Nonces are minted by the store side (the challenge route, or the
// first WebSocket frame), live five minutes like the binding
// ceremony's challenges, and are consumed on first use — success or
// failure — so a captured proof cannot be replayed. A store with no
// bound key on record refuses every bridge route: fail closed, the
// package's standing rule. Key material is never logged and never
// leaves the key holder; the store keeps only the public key the
// binding already publishes.

import { blake3 } from "../../../hosted-primitives/src/blake3.ts";
import { bytesToHex, hexToBytes, verifyEd25519 } from "./ed25519.ts";
import type { BridgeStore } from "./bridge-store.ts";

export const NONCE_TTL_MS = 5 * 60 * 1000;
export const RESUME_TOKEN_TTL_MS = 24 * 3600 * 1000;
export const VERIFIED_PEER_TTL_MS = 24 * 3600 * 1000;
export const MAX_META_SESSIONS_PER_PREFIX = 32;

/** The leg a proof authorizes. `b02-snapshot` is the tenant root
 * key publishing B02 revocation policy (#19800): a distinct context,
 * so an ordinary Bridge batch proof can never be replayed as policy. */
export type AuthContext = "push" | "pull" | "heads" | "ws" | "export" | "b02-snapshot";

const encoder = new TextEncoder();
const EMPTY_BODY_HASH_HEX = bytesToHex(blake3(new Uint8Array(0)));

const TEXT_ENCODER = new TextEncoder();
let cachedEmptyBodyHashHex: string | null = null;

function emptyBodyHashHex(): string {
  if (cachedEmptyBodyHashHex === null) {
    cachedEmptyBodyHashHex = bodyHashHex(new Uint8Array(0));
  }
  return cachedEmptyBodyHashHex;
}

/** Byte-wise constant-time string equality over UTF-8 bytes. */
function constantTimeStringEqual(a: string, b: string): boolean {
  const ab = TEXT_ENCODER.encode(a);
  const bb = TEXT_ENCODER.encode(b);
  const len = Math.max(ab.length, bb.length);
  let diff = ab.length ^ bb.length;
  for (let i = 0; i < len; i++) {
    diff |= (ab[i] ?? 0) ^ (bb[i] ?? 0);
  }
  return diff === 0;
}

const VALID_AUTH_CONTEXTS: ReadonlySet<string> = new Set<AuthContext>([
  "push",
  "pull",
  "heads",
  "ws",
  "export",
  "b02-snapshot",
]);

const HEX_64_RE = /^[0-9a-fA-F]{64}$/;

function isValidAuthContext(value: unknown): value is AuthContext {
  return typeof value === "string" && VALID_AUTH_CONTEXTS.has(value);
}

function isValidBindingId(value: unknown): value is string {
  return typeof value === "string" && value.length > 0 && !value.includes("\n") && !value.includes("\r");
}

function isValidNonceHex(value: unknown): value is string {
  return typeof value === "string" && HEX_64_RE.test(value);
}

function isValidFiniteNumber(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value);
}

const verifiedPeers = new WeakSet<object>();
const verifiedBatches = new WeakSet<object>();

function isFiniteTimestamp(value: number): boolean {
  return typeof value === "number" && Number.isFinite(value);
}

function isValidExpiresAt(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value);
}

/** Isolate-scoped operational counters for Bridge authentication paths. */
export interface BridgeAuthStats {
  noncesIssued: number;
  proofsVerified: number;
  proofsRejected: number;
  emptyBodyHashHits: number;
  peersRestored: number;
  peersExpired: number;
  peersRejected: number;
  resumeTokensIssued: number;
  resumeTokensValid: number;
  resumeTokensRejected: number;
}

const bridgeAuthMetrics: BridgeAuthStats = {
  noncesIssued: 0,
  proofsVerified: 0,
  proofsRejected: 0,
  emptyBodyHashHits: 0,
  peersRestored: 0,
  peersExpired: 0,
  peersRejected: 0,
  resumeTokensIssued: 0,
  resumeTokensValid: 0,
  resumeTokensRejected: 0,
};

/** Returns a snapshot of Bridge authentication telemetry counters. */
export function bridgeAuthStats(): BridgeAuthStats {
  return { ...bridgeAuthMetrics };
}

/** Resets Bridge authentication telemetry counters to zero. */
export function resetBridgeAuthStats(): void {
  bridgeAuthMetrics.noncesIssued = 0;
  bridgeAuthMetrics.proofsVerified = 0;
  bridgeAuthMetrics.proofsRejected = 0;
  bridgeAuthMetrics.emptyBodyHashHits = 0;
  bridgeAuthMetrics.peersRestored = 0;
  bridgeAuthMetrics.peersExpired = 0;
  bridgeAuthMetrics.peersRejected = 0;
  bridgeAuthMetrics.resumeTokensIssued = 0;
  bridgeAuthMetrics.resumeTokensValid = 0;
  bridgeAuthMetrics.resumeTokensRejected = 0;
}

/** Runtime capability minted only after a Bridge proof succeeds. */
export interface VerifiedBridgePeer {
  readonly bindingId: string;
  readonly peerId: string;
  readonly topic: AuthContext;
  /** Opaque stored capability used only to restore a hibernating WS session. */
  readonly receiptId: string | null;
}

/** Sealed evidence for one exact authenticated Bridge batch. */
export interface VerifiedBridgeBatch {
  readonly bindingId: string;
  readonly peerId: string;
  readonly topic: AuthContext;
  readonly batchDigest: string;
  readonly byteLength: number;
}

function mintVerifiedBridgePeer(
  bindingId: string,
  peerId: string,
  topic: AuthContext,
  receiptId: string | null,
): VerifiedBridgePeer {
  const peer = Object.freeze({ bindingId, peerId, topic, receiptId });
  verifiedPeers.add(peer);
  return peer;
}

/** Restores a capability persisted after successful WebSocket AUTH.
 * The random receipt ID must already exist in the authenticated store. */
export async function restoreVerifiedBridgePeer(
  store: BridgeStore,
  receiptId: string,
  bindingId: string,
  peerId: string,
  topic: AuthContext,
  nowMs: number = Date.now(),
): Promise<VerifiedBridgePeer | null> {
  if (
    !isValidFiniteNumber(nowMs) ||
    typeof receiptId !== "string" ||
    receiptId.length === 0 ||
    !isValidBindingId(bindingId) ||
    !isValidAuthContext(topic)
  ) {
    bridgeAuthMetrics.peersRejected++;
    return null;
  }
  const metaKey = `bridge:verified-peer:${receiptId}`;
  const raw = store.metaGet(metaKey);
  if (!raw) {
    bridgeAuthMetrics.peersRejected++;
    return null;
  }
  try {
    const persisted = JSON.parse(raw) as {
      bindingId: string;
      peerId: string;
      topic: AuthContext;
      nonce: string;
      signatureHex: string;
      expiresAt?: unknown;
    };
    if (
      persisted.bindingId !== bindingId ||
      persisted.peerId !== peerId ||
      persisted.topic !== topic ||
      !isValidNonceHex(persisted.nonce) ||
      typeof persisted.signatureHex !== "string"
    ) {
      bridgeAuthMetrics.peersRejected++;
      return null;
    }
    if (!isValidFiniteNumber(persisted.expiresAt)) {
      bridgeAuthMetrics.peersRejected++;
      return null;
    }
    if (nowMs > persisted.expiresAt) {
      store.metaDelete?.(metaKey);
      bridgeAuthMetrics.peersExpired++;
      return null;
    }
    const key = hexToBytes(peerId);
    const signature = hexToBytes(persisted.signatureHex);
    if (key.length !== 32 || signature.length !== 64) {
      bridgeAuthMetrics.peersRejected++;
      return null;
    }
    const transcript = authTranscript(bindingId, persisted.nonce, topic, emptyBodyHashHex());
    if (!(await verifyEd25519(key, signature, transcript))) {
      bridgeAuthMetrics.peersRejected++;
      return null;
    }
    bridgeAuthMetrics.peersRestored++;
    return mintVerifiedBridgePeer(bindingId, peerId, topic, receiptId);
  } catch {
    bridgeAuthMetrics.peersRejected++;
    return null;
  }
}

export function mintVerifiedBridgeBatch(peer: VerifiedBridgePeer, body: Uint8Array): VerifiedBridgeBatch {
  if (!verifiedPeers.has(peer)) throw new Error("Bridge peer was not verified");
  const receipt = Object.freeze({
    bindingId: peer.bindingId,
    peerId: peer.peerId,
    topic: peer.topic,
    batchDigest: bodyHashHex(body),
    byteLength: body.length,
  });
  verifiedBatches.add(receipt);
  return receipt;
}

export function assertVerifiedBridgeBatch(
  receipt: VerifiedBridgeBatch,
  bindingId: string,
  topic: AuthContext,
  body: Uint8Array,
): void {
  if (
    !verifiedBatches.has(receipt) ||
    receipt.bindingId !== bindingId ||
    receipt.topic !== topic ||
    receipt.byteLength !== body.length ||
    receipt.batchDigest !== bodyHashHex(body)
  ) {
    throw new Error("Bridge batch receipt is invalid or bound to different bytes");
  }
}

export function authTranscript(
  bindingId: string,
  nonceHex: string,
  context: AuthContext,
  bodyHashHex: string,
): Uint8Array {
  return TEXT_ENCODER.encode(`id.bridge-auth.v1\n${bindingId}\n${nonceHex}\n${context}\n${bodyHashHex}`);
}

export function bodyHashHex(body: Uint8Array): string {
  return bytesToHex(blake3(body));
}

function randomHex(bytes: number): string {
  const out = new Uint8Array(bytes);
  crypto.getRandomValues(out);
  return bytesToHex(out);
}

/** Mints a challenge nonce and records it in the store's meta. One
 * live nonce per binding: minting replaces the previous one. */
export function issueNonce(store: BridgeStore, nowMs: number): { nonce: string; expiresAt: number } {
  if (!isValidFiniteNumber(nowMs)) {
    throw new RangeError("issueNonce requires a finite nowMs timestamp");
  }
  const nonce = randomHex(32);
  const expiresAt = nowMs + NONCE_TTL_MS;
  store.metaSet("bridge:nonce", JSON.stringify({ nonce, expiresAt }));
  bridgeAuthMetrics.noncesIssued++;
  return { nonce, expiresAt };
}

/** Verifies a proof and consumes the nonce either way. Returns true
 * only for a fresh nonce and a signature by the bound key over the
 * exact transcript for this leg and body. */
export async function verifyProof(
  store: BridgeStore,
  args: {
    bindingId: string;
    irohHex: string;
    context: AuthContext;
    body: Uint8Array;
    nonce: string;
    signatureHex: string;
    nowMs: number;
    persistPeer?: boolean;
  },
): Promise<VerifiedBridgePeer | null> {
  const raw = store.metaGet("bridge:nonce");
  store.metaDelete("bridge:nonce");
  if (!raw) {
    bridgeAuthMetrics.proofsRejected++;
    return null;
  }
  let record: { nonce: string; expiresAt: number };
  try {
    record = JSON.parse(raw) as { nonce: string; expiresAt: number };
  } catch {
    bridgeAuthMetrics.proofsRejected++;
    return null;
  }
  if (
    !isValidNonceHex(record.nonce) ||
    !isValidFiniteNumber(record.expiresAt) ||
    !isValidFiniteNumber(args.nowMs) ||
    !isValidBindingId(args.bindingId) ||
    !isValidAuthContext(args.context) ||
    !isValidNonceHex(args.nonce) ||
    !constantTimeStringEqual(record.nonce, args.nonce) ||
    args.nowMs > record.expiresAt
  ) {
    bridgeAuthMetrics.proofsRejected++;
    return null;
  }
  let signature: Uint8Array;
  let key: Uint8Array;
  try {
    signature = hexToBytes(args.signatureHex);
    key = hexToBytes(args.irohHex);
  } catch {
    bridgeAuthMetrics.proofsRejected++;
    return null;
  }
  if (key.length !== 32 || signature.length !== 64) {
    bridgeAuthMetrics.proofsRejected++;
    return null;
  }
  const digestHex =
    args.body.length === 0 ? (bridgeAuthMetrics.emptyBodyHashHits++, emptyBodyHashHex()) : bodyHashHex(args.body);
  const transcript = authTranscript(args.bindingId, args.nonce, args.context, digestHex);
  if (!(await verifyEd25519(key, signature, transcript))) {
    bridgeAuthMetrics.proofsRejected++;
    return null;
  }
  const receiptId = args.persistPeer ? randomHex(32) : null;
  if (receiptId) {
    store.pruneMetaByPrefix?.("bridge:verified-peer:", args.nowMs, MAX_META_SESSIONS_PER_PREFIX - 1);
    store.metaSet(
      `bridge:verified-peer:${receiptId}`,
      JSON.stringify({
        bindingId: args.bindingId,
        peerId: args.irohHex,
        topic: args.context,
        nonce: args.nonce,
        signatureHex: args.signatureHex,
        expiresAt: args.nowMs + VERIFIED_PEER_TTL_MS,
      }),
    );
  }
  bridgeAuthMetrics.proofsVerified++;
  return mintVerifiedBridgePeer(args.bindingId, args.irohHex, args.context, receiptId);
}

/** Issues a resume token at the end of a completed session. The
 * token is a bearer reference to the session's end state, stored
 * server-side with its binding and expiry; the positions a client
 * presents with it are evidence, never authority — the range
 * exchange re-derives the truth either way. */
export function issueResumeToken(store: BridgeStore, bindingId: string, nowMs: number): string {
  if (!isValidBindingId(bindingId)) {
    throw new RangeError("issueResumeToken requires a non-empty single-line bindingId");
  }
  if (!isValidFiniteNumber(nowMs)) {
    throw new RangeError("issueResumeToken requires a finite nowMs timestamp");
  }
  store.pruneMetaByPrefix?.("bridge:resume:", nowMs, MAX_META_SESSIONS_PER_PREFIX - 1);
  const token = randomHex(32);
  store.metaSet(`bridge:resume:${token}`, JSON.stringify({ bindingId, expiresAt: nowMs + RESUME_TOKEN_TTL_MS }));
  bridgeAuthMetrics.resumeTokensIssued++;
  return token;
}

export function checkResumeToken(store: BridgeStore, token: string, bindingId: string, nowMs: number): boolean {
  if (!isValidFiniteNumber(nowMs) || typeof token !== "string" || token.length === 0 || !isValidBindingId(bindingId)) {
    bridgeAuthMetrics.resumeTokensRejected++;
    return false;
  }
  const metaKey = `bridge:resume:${token}`;
  const raw = store.metaGet(metaKey);
  if (!raw) {
    bridgeAuthMetrics.resumeTokensRejected++;
    return false;
  }
  try {
    const record = JSON.parse(raw) as { bindingId?: unknown; expiresAt?: unknown };
    if (!isValidFiniteNumber(record.expiresAt) || nowMs > record.expiresAt) {
      store.metaDelete?.(metaKey);
      bridgeAuthMetrics.resumeTokensRejected++;
      return false;
    }
    const valid = isValidBindingId(record.bindingId) && constantTimeStringEqual(record.bindingId, bindingId);
    if (valid) {
      bridgeAuthMetrics.resumeTokensValid++;
    } else {
      bridgeAuthMetrics.resumeTokensRejected++;
    }
    return valid;
  } catch {
    bridgeAuthMetrics.resumeTokensRejected++;
    return false;
  }
}
