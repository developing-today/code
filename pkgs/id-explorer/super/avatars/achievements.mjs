import { SCALE_FACTORS, isPoolAchievementTainted, isPoolReference, snapshotPoolFields } from "./sprites-25d.mjs";

const encoder = new TextEncoder();

// FIPS 180-4 SHA-256 round constants
const SHA256_K = new Uint32Array([
  0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
  0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
  0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
  0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
  0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
  0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
  0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
  0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
]);

const SHA256_H0 = new Uint32Array([
  0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
  0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
]);

function rotr(x, n) {
  return (x >>> n) | (x << (32 - n));
}

function toBytes(input) {
  if (input instanceof Uint8Array) return input;
  if (typeof input === "string") return encoder.encode(input);
  return encoder.encode(String(input ?? ""));
}

export function sha256Bytes(input) {
  const msg = toBytes(input);
  const bitLen = msg.length * 8;
  const padLen = ((msg.length + 9 + 63) >> 6) << 6;
  const padded = new Uint8Array(padLen);
  padded.set(msg);
  padded[msg.length] = 0x80;

  const view = new DataView(padded.buffer);
  const hiBits = Math.floor(bitLen / 0x100000000);
  const loBits = bitLen >>> 0;
  view.setUint32(padLen - 8, hiBits, false);
  view.setUint32(padLen - 4, loBits, false);

  const hash = new Uint32Array(SHA256_H0);
  const w = new Uint32Array(64);

  for (let offset = 0; offset < padLen; offset += 64) {
    for (let i = 0; i < 16; i++) {
      w[i] = view.getUint32(offset + i * 4, false);
    }
    for (let i = 16; i < 64; i++) {
      const s0 = rotr(w[i - 15], 7) ^ rotr(w[i - 15], 18) ^ (w[i - 15] >>> 3);
      const s1 = rotr(w[i - 2], 17) ^ rotr(w[i - 2], 19) ^ (w[i - 2] >>> 10);
      w[i] = (w[i - 16] + s0 + w[i - 7] + s1) >>> 0;
    }

    let a = hash[0];
    let b = hash[1];
    let c = hash[2];
    let d = hash[3];
    let e = hash[4];
    let f = hash[5];
    let g = hash[6];
    let h = hash[7];

    for (let i = 0; i < 64; i++) {
      const S1 = rotr(e, 6) ^ rotr(e, 11) ^ rotr(e, 25);
      const ch = (e & f) ^ (~e & g);
      const temp1 = (h + S1 + ch + SHA256_K[i] + w[i]) >>> 0;
      const S0 = rotr(a, 2) ^ rotr(a, 13) ^ rotr(a, 22);
      const maj = (a & b) ^ (a & c) ^ (b & c);
      const temp2 = (S0 + maj) >>> 0;

      h = g;
      g = f;
      f = e;
      e = (d + temp1) >>> 0;
      d = c;
      c = b;
      b = a;
      a = (temp1 + temp2) >>> 0;
    }

    hash[0] = (hash[0] + a) >>> 0;
    hash[1] = (hash[1] + b) >>> 0;
    hash[2] = (hash[2] + c) >>> 0;
    hash[3] = (hash[3] + d) >>> 0;
    hash[4] = (hash[4] + e) >>> 0;
    hash[5] = (hash[5] + f) >>> 0;
    hash[6] = (hash[6] + g) >>> 0;
    hash[7] = (hash[7] + h) >>> 0;
  }

  const out = new Uint8Array(32);
  const outView = new DataView(out.buffer);
  for (let i = 0; i < 8; i++) outView.setUint32(i * 4, hash[i], false);
  return out;
}

function bytesToHex(bytes) {
  let s = "";
  for (let i = 0; i < bytes.length; i++) {
    s += bytes[i].toString(16).padStart(2, "0");
  }
  return s;
}

export function sha256Hex(input) {
  return bytesToHex(sha256Bytes(input));
}

export function hmacSha256Hex(secret, message) {
  let key = toBytes(secret);
  if (key.length > 64) key = sha256Bytes(key);
  const kPadI = new Uint8Array(64);
  const kPadO = new Uint8Array(64);
  for (let i = 0; i < 64; i++) {
    const b = i < key.length ? key[i] : 0;
    kPadI[i] = b ^ 0x36;
    kPadO[i] = b ^ 0x5c;
  }
  const msgBytes = toBytes(message);
  const inner = new Uint8Array(64 + msgBytes.length);
  inner.set(kPadI);
  inner.set(msgBytes, 64);
  const innerHash = sha256Bytes(inner);

  const outer = new Uint8Array(64 + 32);
  outer.set(kPadO);
  outer.set(innerHash, 64);
  return bytesToHex(sha256Bytes(outer));
}

export function timingSafeEqualHex(a, b) {
  if (typeof a !== "string" || typeof b !== "string") return false;
  if (!/^[0-9a-f]{64}$/.test(a) || !/^[0-9a-f]{64}$/.test(b)) return false;
  let diff = 0;
  for (let i = 0; i < 64; i++) {
    diff |= a.charCodeAt(i) ^ b.charCodeAt(i);
  }
  return diff === 0;
}

// Backroom Pool Table has zero achievements and zero leaderboard entries.
// Canonical app/reference matchers live in sprites-25d.mjs (aligned with src/league.mjs POOL_IDS).

// Backroom Pool Table has ZERO achievements and ZERO leaderboard entries.
export const ACHIEVEMENT_CATALOG = Object.freeze({
  reception_greeter: Object.freeze({
    id: "reception_greeter",
    title: "Hotel Check-In",
    category: "hotel",
    description: "Check in at Reception and send your first in-world message or postcard.",
    badgeGlyph: "🏨",
    badgeColor: "#7bf6d1",
    tier: "bronze",
    hiddenUntilEarned: false,
    requiresOnline: true,
  }),
  tabletop_winner: Object.freeze({
    id: "tabletop_winner",
    title: "Parlor Strategist",
    category: "hotel",
    description: "Win an online tabletop board or card match in the Lounge.",
    badgeGlyph: "♟",
    badgeColor: "#ffd58a",
    tier: "silver",
    hiddenUntilEarned: false,
    requiresOnline: true,
  }),
  garden_composer: Object.freeze({
    id: "garden_composer",
    title: "Plant Hall Maestro",
    category: "hotel",
    description: "Compose and share a 16-step melody on the Plant Hall Music Wall.",
    badgeGlyph: "♫",
    badgeColor: "#8ad694",
    tier: "bronze",
    hiddenUntilEarned: false,
    requiresOnline: true,
  }),
  soccer_striker: Object.freeze({
    id: "soccer_striker",
    title: "North Pitch Striker",
    category: "hotel",
    description: "Score a verified goal on either northern mini-soccer field.",
    badgeGlyph: "⚽",
    badgeColor: "#91cfff",
    tier: "bronze",
    hiddenUntilEarned: false,
    requiresOnline: true,
  }),
  shop_artisan: Object.freeze({
    id: "shop_artisan",
    title: "South Bar Artisan",
    category: "hotel",
    description: "Complete an official trade or craft at the South Bar Shop.",
    badgeGlyph: "🧵",
    badgeColor: "#ffad82",
    tier: "silver",
    hiddenUntilEarned: false,
    requiresOnline: true,
  }),
  rave_regular: Object.freeze({
    id: "rave_regular",
    title: "After-Hours Dancer",
    category: "hotel",
    description: "Join a synchronized night rave session in the NE Room.",
    badgeGlyph: "⚡",
    badgeColor: "#ff72c6",
    tier: "bronze",
    hiddenUntilEarned: false,
    requiresOnline: true,
  }),
  arcade_debut: Object.freeze({
    id: "arcade_debut",
    title: "Quarter Up",
    category: "arcade",
    description: "Finish a server-audited Arcade cabinet run.",
    badgeGlyph: "🕹",
    badgeColor: "#ffcf63",
    tier: "bronze",
    hiddenUntilEarned: false,
    requiresOnline: true,
  }),
  arcade_champion: Object.freeze({
    id: "arcade_champion",
    title: "High-Score Cabinet",
    category: "arcade",
    description: "Reach top rank on a Replay-Verified Arcade cabinet.",
    badgeGlyph: "🏆",
    badgeColor: "#ffcc58",
    tier: "gold",
    hiddenUntilEarned: false,
    requiresOnline: true,
  }),
  arcade_buddy: Object.freeze({
    id: "arcade_buddy",
    title: "Arcade Co-Op",
    category: "arcade",
    description: "Play a verified multiplayer Arcade cabinet session.",
    badgeGlyph: "🤝",
    badgeColor: "#78f0bd",
    tier: "silver",
    hiddenUntilEarned: false,
    requiresOnline: true,
  }),
  storm_watcher: Object.freeze({
    id: "storm_watcher",
    title: "Skylight Storm",
    category: "atmosphere",
    description: "Witness a thunderstorm pass above the three ceiling skylights.",
    badgeGlyph: "🌩",
    badgeColor: "#92daff",
    tier: "bronze",
    hiddenUntilEarned: false,
    requiresOnline: true,
  }),
  dragon_spotter: Object.freeze({
    id: "dragon_spotter",
    title: "Shadow Overhead",
    category: "atmosphere",
    description: "Spot the fast dragon-like silhouette gliding over the skylights.",
    badgeGlyph: "🐉",
    badgeColor: "#dbb4ff",
    tier: "gold",
    hiddenUntilEarned: true,
    requiresOnline: true,
  }),
  tube_commuter: Object.freeze({
    id: "tube_commuter",
    title: "Pneumatic Traveler",
    category: "warehouse",
    description: "Complete your first underground tube transit from the walk-in.",
    badgeGlyph: "🌀",
    badgeColor: "#80f1c6",
    tier: "silver",
    hiddenUntilEarned: true,
    requiresOnline: true,
  }),
  warehouse_cartographer: Object.freeze({
    id: "warehouse_cartographer",
    title: "Warehouse Cartographer",
    category: "warehouse",
    description: "Bookmark an Iris coordinate deep inside the warehouse.",
    badgeGlyph: "🧭",
    badgeColor: "#ffba68",
    tier: "silver",
    hiddenUntilEarned: true,
    requiresOnline: true,
  }),
  siberia_pioneer: Object.freeze({
    id: "siberia_pioneer",
    title: "Alrighty, Siberia",
    category: "warehouse",
    description: "Reach Arcade Siberia beyond coordinate 100.",
    badgeGlyph: "❄",
    badgeColor: "#abd2ff",
    tier: "gold",
    hiddenUntilEarned: true,
    requiresOnline: true,
  }),
});

export function listVisibleAchievements(earnedIds = []) {
  const earned = new Set(Array.isArray(earnedIds) ? earnedIds : earnedIds instanceof Set ? earnedIds : []);
  return Object.values(ACHIEVEMENT_CATALOG).filter(
    entry => !entry.hiddenUntilEarned || earned.has(entry.id)
  );
}

export function canonicalAchievementPayload({
  achievementId,
  playerId,
  runId = "",
  worldProof = "",
  issuedAt,
}) {
  return [
    "id.super.achievement.v1",
    String(achievementId ?? ""),
    String(playerId ?? ""),
    String(runId ?? ""),
    String(worldProof ?? ""),
    String(issuedAt ?? ""),
  ].join("\n");
}

export function computeAchievementDigest(fields) {
  return sha256Hex(canonicalAchievementPayload(fields));
}

export function computeAchievementHmac(secretKey, digest, proofId) {
  return hmacSha256Hex(secretKey, `${String(digest ?? "")}\n${String(proofId ?? "")}`);
}

export function signAchievementProof(fields, secretKey = null) {
  const snap = snapshotPoolFields(fields);
  if (isPoolAchievementTainted(snap)) {
    throw new Error("pool_has_no_score");
  }
  if (!fields || typeof fields !== "object" || Array.isArray(fields)) {
    throw new TypeError("achievement fields object required");
  }
  const achievementId = snap.achievementId;
  if (!Object.hasOwn(ACHIEVEMENT_CATALOG, achievementId)) {
    throw new RangeError(`Unknown achievement: ${achievementId}`);
  }
  const playerId = String(fields.playerId ?? "");
  if (!playerId) throw new RangeError("playerId required");
  const issuedAt = Number.isFinite(fields.issuedAt) ? fields.issuedAt : Date.now();
  const runId = typeof snap.runId === "string" ? snap.runId : "";
  const worldProof = typeof snap.worldProof === "string" ? snap.worldProof : "";
  const proofId = typeof snap.proofId === "string" && snap.proofId
    ? snap.proofId
    : runId || worldProof || `prf-${sha256Hex(`${achievementId}:${playerId}:${issuedAt}`).slice(0, 16)}`;

  const digest = computeAchievementDigest({ achievementId, playerId, runId, worldProof, issuedAt });
  const hmac = secretKey ? computeAchievementHmac(secretKey, digest, proofId) : undefined;

  const proof = Object.freeze({
    proofId,
    achievementId,
    playerId,
    runId,
    worldProof,
    issuedAt,
    expiresAt: Number.isFinite(fields?.expiresAt) ? fields.expiresAt : null,
    revoked: Boolean(fields?.revoked),
    offline: Boolean(fields?.offline),
    verified: fields?.verified !== false,
    digest,
    ...(hmac ? { hmac } : {}),
  });

  const claim = Object.freeze({
    proofId,
    achievementId,
    playerId,
    runId,
    worldProof,
    issuedAt,
    offline: Boolean(fields?.offline),
    digest,
    ...(hmac ? { hmac } : {}),
  });

  return { proof, claim };
}

export function createProofStore({ proofs = [], secretKey = null } = {}) {
  const records = new Map();

  function addProof(record) {
    if (!record || typeof record !== "object") throw new TypeError("proof record required");
    const snap = snapshotPoolFields(record);
    if (isPoolAchievementTainted(snap)) {
      throw new Error("pool_has_no_score");
    }
    if (Array.isArray(record)) throw new TypeError("proof record required");
    const hasOwnAchievements = Object.hasOwn(record, "achievements");
    const rawAchievements = record.achievements;
    let storedAchievements = rawAchievements;
    if (Array.isArray(rawAchievements)) {
      storedAchievements = rawAchievements.map((a) => {
        if (a && typeof a === "object") {
          const aSnap = snapshotPoolFields(a);
          if (isPoolAchievementTainted(aSnap)) throw new Error("pool_has_no_score");
          if (Array.isArray(a)) throw new TypeError("invalid achievement entry");
          const copy = {};
          for (const k of Object.keys(a)) {
            if (k === "__proto__") continue;
            Object.defineProperty(copy, k, {
              value: Object.hasOwn(aSnap, k) ? aSnap[k] : a[k],
              enumerable: true,
              writable: true,
              configurable: true,
            });
          }
          return copy;
        }
        if (isPoolReference(a)) throw new Error("pool_has_no_score");
        return a;
      });
    }
    const id = String(snap.proofId || snap.runId || snap.worldProof || "");
    if (!id) throw new RangeError("proofId required");
    const revoked = record.revoked;
    const verified = record.verified;
    const stored = {};
    for (const k of Object.keys(record)) {
      if (k === "__proto__") continue;
      const value =
        k === "achievements" && hasOwnAchievements
          ? storedAchievements
          : k === "revoked"
            ? revoked
            : k === "verified"
              ? verified
              : Object.hasOwn(snap, k)
                ? snap[k]
                : record[k];
      Object.defineProperty(stored, k, {
        value,
        enumerable: true,
        writable: true,
        configurable: true,
      });
    }
    // Fail closed on prototype-inherited revocation or unverified flags; never
    // promote a prototype-inherited verified: true into an own property.
    if (!Object.hasOwn(stored, "revoked") && revoked === true) {
      stored.revoked = true;
    }
    if (!Object.hasOwn(stored, "verified") && verified === false) {
      stored.verified = false;
    }
    stored.proofId = id;
    records.set(id, stored);
    return stored;
  }

  for (const r of Array.isArray(proofs) ? proofs : []) addProof(r);

  return {
    secretKey,
    addProof,
    getProof(proofId) {
      if (typeof proofId !== "string" || !proofId) return null;
      return records.get(proofId) || null;
    },
    revokeProof(proofId) {
      const existing = records.get(proofId);
      if (!existing) return false;
      records.set(proofId, { ...existing, revoked: true });
      return true;
    },
    issueSignedProof(fields) {
      const signed = signAchievementProof(fields, secretKey);
      addProof(signed.proof);
      return signed;
    },
    listProofs() {
      return Array.from(records.values());
    },
  };
}

function lookupProofRecord(proofStore, proofKey) {
  if (!proofStore || !proofKey) return null;
  if (proofStore instanceof Map) return proofStore.get(proofKey) || null;
  if (typeof proofStore.getProof === "function") return proofStore.getProof(proofKey) || null;
  if (typeof proofStore.get === "function") return proofStore.get(proofKey) || null;
  if (typeof proofStore === "object" && Object.hasOwn(proofStore, proofKey)) return proofStore[proofKey] || null;
  return null;
}

export function verifyAchievementClaim(claim, proofStore, opts = {}) {
  const fail = reason => Object.freeze({ valid: false, reason, achievement: null, proofId: null, badge: null });

  if (!claim || typeof claim !== "object") {
    return fail("invalid_claim_shape");
  }
  const claimSnap = snapshotPoolFields(claim);
  if (Array.isArray(claim)) {
    return fail(isPoolAchievementTainted(claimSnap) ? "pool_has_no_score" : "invalid_claim_shape");
  }
  const achievementId = claimSnap.achievementId;
  const { playerId, issuedAt, digest } = claim;
  if (
    typeof achievementId !== "string" ||
    typeof playerId !== "string" ||
    playerId.length === 0 ||
    !Number.isFinite(issuedAt) ||
    typeof digest !== "string" ||
    !/^[0-9a-f]{64}$/.test(digest)
  ) {
    return fail("invalid_claim_fields");
  }

  if (isPoolAchievementTainted(claimSnap)) {
    return fail("pool_has_no_score");
  }

  if (!Object.hasOwn(ACHIEVEMENT_CATALOG, achievementId)) {
    return fail("unknown_achievement");
  }
  const entry = ACHIEVEMENT_CATALOG[achievementId];

  const proofKey = claimSnap.proofId || claimSnap.runId || claimSnap.worldProof;
  if (typeof proofKey !== "string" || !proofKey) {
    return fail("proof_not_found");
  }

  const proof = lookupProofRecord(proofStore, proofKey);
  if (!proof || typeof proof !== "object") {
    return fail("proof_not_found");
  }

  const proofSnap = snapshotPoolFields(proof);
  if (isPoolAchievementTainted(proofSnap)) {
    return fail("pool_has_no_score");
  }
  if (Array.isArray(proof)) {
    return fail("proof_not_found");
  }
  const proofAchievements = proof.achievements;
  let cachedProofAchievements = null;
  if (Array.isArray(proofAchievements)) {
    cachedProofAchievements = [];
    for (const a of proofAchievements) {
      if (a && typeof a === "object") {
        const aSnap = snapshotPoolFields(a);
        if (isPoolAchievementTainted(aSnap)) return fail("pool_has_no_score");
        if (Array.isArray(a)) return fail("invalid_proof_shape");
        cachedProofAchievements.push(a);
      } else if (isPoolReference(a)) {
        return fail("pool_has_no_score");
      } else {
        cachedProofAchievements.push(a);
      }
    }
  }
  if (proof.playerId !== playerId) {
    return fail("player_mismatch");
  }
  const achievementMatches =
    proofSnap.achievementId === achievementId ||
    (cachedProofAchievements !== null && cachedProofAchievements.includes(achievementId));
  if (!achievementMatches) {
    return fail("achievement_mismatch");
  }
  if (proof.issuedAt !== issuedAt) {
    return fail("timestamp_mismatch");
  }
  if (entry.requiresOnline && (proof.offline === true || claim.offline === true)) {
    return fail("offline_not_eligible");
  }
  if (proof.verified === false) {
    return fail("unverified_proof");
  }
  if (proof.revoked === true) {
    return fail("proof_revoked");
  }

  const nowMs = Number.isFinite(opts.nowMs) ? opts.nowMs : Date.now();
  const expiresAt = proof.expiresAt;
  if (expiresAt != null && (!Number.isFinite(expiresAt) || nowMs >= expiresAt)) {
    return fail("proof_expired");
  }

  if (proofSnap.runId !== undefined && proofSnap.runId !== null && typeof proofSnap.runId !== "string") {
    return fail("run_mismatch");
  }
  const proofRunId = typeof proofSnap.runId === "string" ? proofSnap.runId : "";
  if (proofRunId.length > 0) {
    if (claimSnap.runId !== proofRunId) return fail("run_mismatch");
  } else if (claimSnap.runId !== undefined && claimSnap.runId !== null && claimSnap.runId !== "") {
    return fail("run_mismatch");
  }

  if (proofSnap.worldProof !== undefined && proofSnap.worldProof !== null && typeof proofSnap.worldProof !== "string") {
    return fail("world_proof_mismatch");
  }
  const proofWorldProof = typeof proofSnap.worldProof === "string" ? proofSnap.worldProof : "";
  if (proofWorldProof.length > 0) {
    if (claimSnap.worldProof !== proofWorldProof) return fail("world_proof_mismatch");
  } else if (claimSnap.worldProof !== undefined && claimSnap.worldProof !== null && claimSnap.worldProof !== "") {
    return fail("world_proof_mismatch");
  }

  const expectedDigest = computeAchievementDigest({
    achievementId,
    playerId,
    runId: proofRunId,
    worldProof: proofWorldProof,
    issuedAt: proof.issuedAt,
  });

  if (!timingSafeEqualHex(digest, expectedDigest) || !timingSafeEqualHex(proof.digest, expectedDigest)) {
    return fail("digest_mismatch");
  }

  const resolvedProofId = proofSnap.proofId || proofKey;
  const secretKey = opts.secretKey ?? proofStore?.secretKey ?? null;
  if (secretKey || claim.hmac !== undefined || proof.hmac !== undefined) {
    if (!secretKey) return fail("missing_hmac_secret");
    const expectedHmac = computeAchievementHmac(secretKey, expectedDigest, resolvedProofId);
    if (!timingSafeEqualHex(claim.hmac, expectedHmac) || !timingSafeEqualHex(proof.hmac, expectedHmac)) {
      return fail("hmac_mismatch");
    }
  }

  return Object.freeze({
    valid: true,
    reason: "ok",
    achievement: entry,
    proofId: resolvedProofId,
    badge: Object.freeze({
      id: entry.id,
      title: entry.title,
      proofId: resolvedProofId,
      badgeGlyph: entry.badgeGlyph,
      badgeColor: entry.badgeColor,
      tier: entry.tier,
    }),
  });
}

function finite(v, fallback = 0) {
  return typeof v === "number" && Number.isFinite(v) ? v : fallback;
}

function cleanBadgeText(value, fallback) {
  if (typeof value !== "string") return fallback;
  if (/[\u0000-\u001f\u007f-\u009f\u2028\u2029\p{Bidi_Control}\p{Cs}]/u.test(value)) return fallback;
  if (typeof value.isWellFormed === "function" && !value.isWellFormed()) return fallback;
  const trimmed = value.trim();
  return trimmed || fallback;
}

export function drawAchievementBadge(ctx, avatarState, sx, sy, opts = {}) {
  if (!ctx) return null;
  const ach = avatarState?.activeAchievement;
  if (!ach || typeof ach !== "object" || Array.isArray(ach)) return null;
  const snap = snapshotPoolFields(ach);
  if (isPoolAchievementTainted(snap)) return null;
  const actorId = avatarState.id;
  const mutedIds = opts.mutedIds instanceof Set ? opts.mutedIds : new Set(opts.mutedIds || []);
  const blockedIds = opts.blockedIds instanceof Set ? opts.blockedIds : new Set(opts.blockedIds || []);
  if (mutedIds.has(actorId) || blockedIds.has(actorId)) return null;

  const catalogEntry = Object.hasOwn(ACHIEVEMENT_CATALOG, snap.id) ? ACHIEVEMENT_CATALOG[snap.id] : null;
  const glyph = cleanBadgeText(ach.badgeGlyph, catalogEntry?.badgeGlyph || "🏆");
  const title = cleanBadgeText(snap.title, catalogEntry?.title || cleanBadgeText(snap.id, "Achievement"));
  const rawColor = typeof ach.badgeColor === "string" ? ach.badgeColor.trim() : "";
  const color = /^#(?:[0-9a-f]{3}|[0-9a-f]{4}|[0-9a-f]{6}|[0-9a-f]{8})$/i.test(rawColor)
    ? rawColor
    : catalogEntry?.badgeColor || "#ffcc58";

  const ax = finite(sx, 0);
  const ay = finite(sy, 0);
  const tilePx = Number.isFinite(opts.tilePx) && opts.tilePx > 0 ? opts.tilePx : 32;
  const z = Math.max(0, finite(avatarState.z, 0));
  const scaleFactor = Object.hasOwn(SCALE_FACTORS, avatarState.scaleClass)
    ? SCALE_FACTORS[avatarState.scaleClass]
    : 1.0;

  const reducedMotion = Boolean(
    opts.prefersReducedMotion ??
      opts.reducedMotion ??
      (typeof globalThis.matchMedia === "function" && globalThis.matchMedia("(prefers-reduced-motion: reduce)")?.matches)
  );
  const bob = reducedMotion ? 0 : Math.sin(finite(opts.timeMs, 0) / 360) * 1.5;

  const badgeX = ax + 14 * scaleFactor;
  const badgeY = ay - z * tilePx - 34 * scaleFactor + bob;

  ctx.save();
  try {
    ctx.beginPath();
    if (typeof ctx.ellipse === "function") {
      ctx.ellipse(badgeX, badgeY, 9, 9, 0, 0, Math.PI * 2);
    } else {
      ctx.moveTo(badgeX - 9, badgeY);
      ctx.lineTo(badgeX, badgeY - 9);
      ctx.lineTo(badgeX + 9, badgeY);
      ctx.lineTo(badgeX, badgeY + 9);
      ctx.closePath();
    }
    ctx.fillStyle = "#1c1733";
    ctx.fill();
    ctx.strokeStyle = color;
    ctx.lineWidth = 1.8;
    ctx.stroke();

    ctx.fillStyle = color;
    ctx.font = "bold 10px sans-serif";
    ctx.textAlign = "center";
    ctx.fillText(glyph, badgeX, badgeY + 3.5);

    if (opts.showTitle) {
      const chipW = Math.max(54, Math.min(160, title.length * 6.4 + 14));
      const chipX = ax - chipW * 0.5;
      const chipY = ay - z * tilePx - 64 * scaleFactor + bob;
      ctx.beginPath();
      if (typeof ctx.roundRect === "function") {
        ctx.roundRect(chipX, chipY, chipW, 18, 5);
      } else {
        ctx.moveTo(chipX, chipY);
        ctx.lineTo(chipX + chipW, chipY);
        ctx.lineTo(chipX + chipW, chipY + 18);
        ctx.lineTo(chipX, chipY + 18);
        ctx.closePath();
      }
      ctx.fillStyle = "#221a3d";
      ctx.fill();
      ctx.strokeStyle = color;
      ctx.lineWidth = 1.2;
      ctx.stroke();

      ctx.fillStyle = "#fff9e9";
      ctx.font = "bold 10px sans-serif";
      ctx.fillText(title, ax, chipY + 12.5);
    }
  } finally {
    ctx.restore();
  }

  return { x: badgeX, y: badgeY, glyph, title, color, reducedMotion };
}
