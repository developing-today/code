// Pure git smart-HTTP (protocol v0) helpers for the fleet-git-rehost
// Worker (#8584). No I/O lives here: index.js feeds these functions the
// refs document the publisher wrote to R2 and the request bodies git
// sends, which keeps every protocol decision unit-testable.
//
// The serving model is deliberately narrow (see ../README.md): the
// publisher pre-generates ONE self-contained pack holding every object
// in the repo, so upload-pack never negotiates deltas against client
// haves. The Worker advertises the published refs, validates that each
// want names a published object, answers NAK, and streams the pack.
// A client with haves simply receives objects it already has again —
// correct, just not incremental.

export const FLUSH = "0000";

const encoder = new TextEncoder();

/** One pkt-line: 4-hex-digit byte length (prefix included) + payload. */
export function pktLine(payload) {
  const len = encoder.encode(payload).length + 4;
  if (len > 0xffff) throw new Error("pkt-line too large");
  return len.toString(16).padStart(4, "0") + payload;
}

const SAFE_SEGMENT = /^[A-Za-z0-9][A-Za-z0-9._-]*$/;

/** Validate a single path segment (no traversal, slashes, or encoding). */
export function isSafeSegment(seg) {
  return (
    typeof seg === "string" &&
    seg.length > 0 &&
    seg !== "." &&
    seg !== ".." &&
    !seg.includes("..") &&
    SAFE_SEGMENT.test(seg)
  );
}

/** Validate a generation id used under <owner>/<repo>/generations/<id>/. */
export function isSafeGenerationId(id) {
  return isSafeSegment(id);
}

/**
 * Validate a relative R2 pack key under <owner>/<repo>/.
 * Rejects absolute paths, backslashes, query/hash chars, empty segments,
 * and traversal segments so a corrupt manifest can never escape its repo prefix.
 */
export function isSafePackKey(key) {
  if (typeof key !== "string" || key.length === 0) return false;
  if (key.startsWith("/") || key.endsWith("/")) return false;
  if (/[\s\0\\?#]/.test(key) || key.includes("//")) return false;
  return key.split("/").every((seg) => isSafeSegment(seg));
}

/** Classify a git ref name for IC-1 status/refs responses. */
export function classifyRef(name) {
  if (typeof name !== "string") return "other";
  if (name.startsWith("refs/heads/")) return "head";
  if (name.startsWith("refs/tags/")) return "tag";
  if (name.startsWith("refs/pull/")) return "pull";
  return "other";
}

/** Build a Set of tombstoned (deleted) ref names from doc.tombstones. */
export function buildTombstoneSet(doc) {
  const set = new Set();
  if (!Array.isArray(doc?.tombstones)) return set;
  for (const entry of doc.tombstones) {
    if (entry && typeof entry === "object" && typeof entry.ref === "string" && entry.ref) {
      set.add(entry.ref);
    }
  }
  return set;
}

/**
 * Fork/visibility isolation + tombstone guard for advertised and served refs.
 * - Deleted refs listed in tombstones are never eligible.
 * - Explicit eligible: false is always rejected.
 * - Refs marked untrusted: true or non-public visibility (e.g. "private", "restricted")
 *   are always rejected, even if eligible: true is set.
 * - Refs marked fork/is_fork may be allowed only when explicitly allowlisted
 *   with eligible: true (and public, not untrusted).
 */
export function isEligibleRef(ref, tombstones = null) {
  if (!ref || typeof ref !== "object") return false;
  if (typeof ref.name !== "string" || !ref.name) return false;
  if (typeof ref.oid !== "string" || !ref.oid) return false;
  if (tombstones && tombstones.has(ref.name)) return false;
  if (ref.eligible === false) return false;
  if (ref.untrusted === true) return false;
  if (ref.visibility != null && ref.visibility !== "public") return false;
  if (ref.eligible === true) return true;
  if (ref.fork === true || ref.is_fork === true) return false;
  return true;
}

/** Return only eligible, non-tombstoned refs from a manifest document. */
export function eligibleRefs(doc) {
  const tombstones = buildTombstoneSet(doc);
  const refs = Array.isArray(doc?.refs) ? doc.refs : [];
  return refs.filter((ref) => isEligibleRef(ref, tombstones));
}

/** Compute pack byte size from legacy doc.pack_bytes or multi-pack doc.packs. */
export function computePackBytes(doc) {
  if (
    typeof doc?.pack_bytes === "number" &&
    Number.isFinite(doc.pack_bytes) &&
    doc.pack_bytes >= 0
  ) {
    return doc.pack_bytes;
  }
  if (Array.isArray(doc?.packs)) {
    let total = 0;
    for (const pack of doc.packs) {
      if (
        pack &&
        typeof pack.bytes === "number" &&
        Number.isFinite(pack.bytes) &&
        pack.bytes >= 0
      ) {
        total += pack.bytes;
      }
    }
    return total;
  }
  return 0;
}

/**
 * Select the safest pack to stream for an upload-pack request.
 * Supports both legacy single `doc.pack` and multi-pack `doc.packs`.
 * A delta pack is only selected when:
 *   1. It declares at least one base OID and the client advertised EVERY declared
 *      base OID in its `have` set (conjunctive check — never existential).
 *   2. The delta explicitly lists `covers_oids` covering every requested `want` OID.
 * Otherwise we cleanly fall back to a base/full pack or legacy `doc.pack`.
 */
function hasCoversConstraint(pack) {
  return Array.isArray(pack?.covers_oids) && pack.covers_oids.length > 0;
}

function coversWants(pack, wants) {
  if (!hasCoversConstraint(pack)) return false;
  const covers = new Set(pack.covers_oids.filter((o) => typeof o === "string" && o));
  return wants.every((w) => covers.has(w));
}

function findNewestPack(packs, predicate) {
  for (let i = packs.length - 1; i >= 0; i -= 1) {
    if (predicate(packs[i])) return packs[i];
  }
  return null;
}

export function selectPack(doc, parsed) {
  const packs = Array.isArray(doc?.packs)
    ? doc.packs.filter((p) => p && typeof p === "object" && isSafePackKey(p.key))
    : [];
  const haves = Array.isArray(parsed?.haves) ? parsed.haves : [];
  const wants = Array.isArray(parsed?.wants) ? parsed.wants : [];

  if (haves.length > 0 && wants.length > 0 && packs.length > 0) {
    const haveSet = new Set(haves);
    // Prefer newest covering delta first.
    const delta = findNewestPack(packs, (pack) => {
      if (pack.kind !== "delta") return false;
      const baseOids = new Set();
      if (Array.isArray(pack.base_oids)) {
        for (const oid of pack.base_oids) {
          if (typeof oid === "string" && oid) baseOids.add(oid);
        }
      }
      if (typeof pack.base_oid === "string" && pack.base_oid) baseOids.add(pack.base_oid);
      if (typeof pack.parent_oid === "string" && pack.parent_oid) baseOids.add(pack.parent_oid);
      if (baseOids.size === 0 || ![...baseOids].every((oid) => haveSet.has(oid))) return false;
      return coversWants(pack, wants);
    });
    if (delta) {
      return { key: delta.key, kind: "delta", pack: delta };
    }
  }

  let fallback = null;
  if (wants.length > 0) {
    fallback =
      findNewestPack(packs, (p) => p.kind === "full" && coversWants(p, wants)) ||
      findNewestPack(packs, (p) => p.kind === "base" && coversWants(p, wants)) ||
      findNewestPack(packs, (p) => p.kind === "full" && !hasCoversConstraint(p)) ||
      findNewestPack(packs, (p) => p.kind === "base" && !hasCoversConstraint(p));
  }
  if (!fallback) {
    fallback =
      findNewestPack(packs, (p) => p.kind === "full") ||
      findNewestPack(packs, (p) => p.kind === "base");
  }
  if (fallback) {
    return { key: fallback.key, kind: fallback.kind, pack: fallback };
  }
  if (isSafePackKey(doc?.pack)) {
    return { key: doc.pack, kind: "base", pack: { key: doc.pack, kind: "base" } };
  }
  return null;
}

/**
 * Collect unique client `have` OIDs (preserving client order) that match any
 * declared delta pack base OID in `doc.packs`, for stateless-RPC multi_ack_detailed
 * negotiation. Does NOT weaken selectPack()'s conjunctive base_oids safety check.
 */
export function collectMatchedDeltaBases(doc, haves) {
  if (!Array.isArray(doc?.packs) || !Array.isArray(haves) || haves.length === 0) {
    return [];
  }
  const deltaBases = new Set();
  for (const pack of doc.packs) {
    if (!pack || typeof pack !== "object" || pack.kind !== "delta" || !isSafePackKey(pack.key)) {
      continue;
    }
    if (Array.isArray(pack.base_oids)) {
      for (const oid of pack.base_oids) {
        if (typeof oid === "string" && oid) deltaBases.add(oid);
      }
    }
    if (typeof pack.base_oid === "string" && pack.base_oid) deltaBases.add(pack.base_oid);
    if (typeof pack.parent_oid === "string" && pack.parent_oid) deltaBases.add(pack.parent_oid);
  }
  if (deltaBases.size === 0) return [];
  const matched = [];
  const seen = new Set();
  for (const oid of haves) {
    if (typeof oid === "string" && deltaBases.has(oid) && !seen.has(oid)) {
      seen.add(oid);
      matched.push(oid);
    }
  }
  return matched;
}

/**
 * The info/refs advertisement for one published repo.
 * doc: {head, head_ref, refs: [{name, oid, peeled, ...}], tombstones?: [...]}
 * Advertises ofs-delta (packs use --delta-base-offset), multi_ack_detailed
 * (so stateless-RPC clients accumulate common delta base OIDs across multi-POST
 * negotiation rounds), and the HEAD symref so a clone checks out the default
 * branch. Tombstoned refs (including a tombstoned head_ref) and ineligible
 * fork/untrusted/non-public refs are excluded from the advertisement.
 */
export function buildAdvertisement(doc) {
  const refs = eligibleRefs(doc);
  const eligibleByRef = new Set(refs.map((ref) => ref.name));
  const headEligible = Boolean(doc?.head_ref && eligibleByRef.has(doc.head_ref));
  const caps = !headEligible
    ? "ofs-delta multi_ack_detailed agent=fleet-git-rehost/1.0"
    : `ofs-delta multi_ack_detailed symref=HEAD:${doc.head_ref} agent=fleet-git-rehost/1.0`;
  let out = pktLine("# service=git-upload-pack\n") + FLUSH;
  if (headEligible && typeof doc?.head === "string" && doc.head) {
    out += pktLine(`${doc.head} HEAD\0${caps}\n`);
    for (const ref of refs) {
      out += pktLine(`${ref.oid} ${ref.name}\n`);
      if (ref.peeled) out += pktLine(`${ref.peeled} ${ref.name}^{}\n`);
    }
  } else if (refs.length > 0) {
    refs.forEach((ref, idx) => {
      out += pktLine(idx === 0 ? `${ref.oid} ${ref.name}\0${caps}\n` : `${ref.oid} ${ref.name}\n`);
      if (ref.peeled) out += pktLine(`${ref.peeled} ${ref.name}^{}\n`);
    });
  } else {
    out += pktLine(`${"0".repeat(40)} capabilities^{}\0${caps}\n`);
  }
  return out + FLUSH;
}

/** Split a pkt-line stream into payloads; flush packets become null. */
export function parsePktLines(text) {
  const lines = [];
  let i = 0;
  while (i < text.length) {
    const hex = text.slice(i, i + 4);
    if (!/^[0-9a-fA-F]{4}$/.test(hex)) throw new Error("malformed pkt-line length");
    const len = parseInt(hex, 16);
    if (len === 0) {
      lines.push(null);
      i += 4;
      continue;
    }
    if (len < 4 || i + len > text.length) throw new Error("malformed pkt-line length");
    lines.push(text.slice(i + 4, i + len));
    i += len;
  }
  return lines;
}

/**
 * Parse a protocol-v0 upload-pack request body.
 * Returns {wants, haves, done}. Capabilities ride on the first want
 * line, separated from the oid by a space (git's HTTP transport) or a
 * NUL (the ssh/local form); both are stripped — only the oid token is
 * kept. deepen/shallow lines are ignored by design: the pack always
 * carries full history, so a shallow request still gets a complete
 * (working) clone.
 */
export function parseUploadPackRequest(text) {
  const wants = [];
  const haves = [];
  const capabilities = new Set();
  let done = false;
  let sawFirstWant = false;
  const oidOf = (line, prefix) =>
    line.slice(prefix.length).split("\0")[0].split(" ")[0].trim();
  for (const raw of parsePktLines(text)) {
    if (raw === null) continue;
    const line = raw.replace(/\n$/, "");
    if (line.startsWith("want ")) {
      if (!sawFirstWant) {
        sawFirstWant = true;
        const rest = line.slice("want ".length);
        const sepIdx = rest.search(/[ \0]/);
        if (sepIdx !== -1) {
          const capPart = rest.slice(sepIdx + 1).replace(/\0/g, " ").trim();
          for (const token of capPart.split(/\s+/)) {
            if (token) capabilities.add(token);
          }
        }
      }
      wants.push(oidOf(line, "want "));
    } else if (line.startsWith("have ")) {
      haves.push(oidOf(line, "have "));
    } else if (line === "done") {
      done = true;
    }
  }
  return { wants, haves, done, capabilities };
}

/** Every object id a client may legitimately want from this repo. */
export function knownOids(doc) {
  const refs = eligibleRefs(doc);
  const eligibleByRef = new Set(refs.map((ref) => ref.name));
  const set = new Set();
  if (
    typeof doc?.head === "string" &&
    doc.head &&
    doc?.head_ref &&
    eligibleByRef.has(doc.head_ref)
  ) {
    set.add(doc.head);
  }
  for (const ref of refs) {
    set.add(ref.oid);
    if (ref.peeled) set.add(ref.peeled);
  }
  return set;
}
