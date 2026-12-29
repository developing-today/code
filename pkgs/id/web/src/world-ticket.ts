import type { VerifiedWorldRelease } from "./world-http";

export const WORLD_TICKET_PREFIX = "id://ticket/";
const PREFIX = WORLD_TICKET_PREFIX;
const textEncoder = new TextEncoder();
const utf8Decoder = new TextDecoder("utf-8", { fatal: true });
const MAX_TEXT_BYTES = 16 * 1024;
const MAX_CAPABILITY_BYTES = 8 * 1024;
const BASE32_ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
const TICKET_FIELDS = new Set([
  "version",
  "node",
  "world",
  "capability",
  "module_hash",
  "release_identity",
  "publisher",
  "endpoint_hints",
]);

export type BrowserWorldTicket = Readonly<{
  node: string;
  world: string;
  capability: string;
  moduleHash: string;
  releaseIdentity: string;
  publisher: string;
  /** Opaque, untrusted hints; this parser never dials or interprets them. */
  endpointHints: readonly string[];
}>;

/** Decode the canonical share ticket without logging or using its bearer capability. */
export function decodeBrowserWorldTicket(text: string): BrowserWorldTicket {
  const fail = (): never => {
    throw new Error("Invalid browser world ticket");
  };
  const trimmed = text.trim();
  if (textEncoder.encode(trimmed).byteLength > MAX_TEXT_BYTES || !trimmed.startsWith(PREFIX)) return fail();
  const encoded = trimmed.slice(PREFIX.length);
  let bytes: Uint8Array;
  try {
    bytes = decodeBase32(encoded);
  } catch {
    return fail();
  }
  let json: string;
  try {
    json = utf8Decoder.decode(bytes);
  } catch {
    return fail();
  }
  let payload: unknown;
  try {
    rejectDuplicateObjectKeys(json);
    payload = JSON.parse(json) as unknown;
  } catch {
    return fail();
  }
  if (!isRecord(payload) || Object.keys(payload).some((key) => !TICKET_FIELDS.has(key))) return fail();
  if (payload.version !== 1) return fail();

  const node = normalizedHexId(payload.node);
  const moduleHash = normalizedHexId(payload.module_hash);
  const releaseIdentity = normalizedHexId(payload.release_identity);
  const publisher = normalizedHexId(payload.publisher);
  const world = payload.world;
  const capability = payload.capability;
  const endpointHints = payload.endpoint_hints ?? [];
  if (
    !node ||
    !moduleHash ||
    !releaseIdentity ||
    !publisher ||
    typeof world !== "string" ||
    !/^[a-z0-9_-]{1,64}$/.test(world) ||
    typeof capability !== "string" ||
    capability.length === 0 ||
    textEncoder.encode(capability).byteLength > MAX_CAPABILITY_BYTES ||
    /\p{Cc}/u.test(capability) ||
    !isEndpointHints(endpointHints)
  ) {
    return fail();
  }
  return Object.freeze({
    node,
    world,
    capability,
    moduleHash,
    releaseIdentity,
    publisher,
    endpointHints: Object.freeze(endpointHints.slice()),
  });
}

/** Non-throwing ticket decoder for live form and clipboard validation. */
export function tryDecodeBrowserWorldTicket(text: string): BrowserWorldTicket | null {
  try {
    return decodeBrowserWorldTicket(text);
  } catch {
    return null;
  }
}

/** Return true iff `text` is a valid canonical browser world ticket. */
export function isBrowserWorldTicketText(text: string): boolean {
  return tryDecodeBrowserWorldTicket(text) !== null;
}

/** Compare untrusted ticket release pins only with a successfully verified proof. */
export function matchesVerifiedWorldTicketRelease(ticket: BrowserWorldTicket, release: VerifiedWorldRelease): boolean {
  return (
    ticket.moduleHash === release.moduleHash.toLowerCase() &&
    ticket.releaseIdentity === release.releaseIdentity.toLowerCase() &&
    ticket.publisher === release.publisher.toLowerCase()
  );
}

function decodeBase32(encoded: string): Uint8Array {
  if (encoded.length === 0) throw new Error("empty");
  const bytes: number[] = [];
  let buffer = 0;
  let bits = 0;
  for (const char of encoded) {
    const value = BASE32_ALPHABET.indexOf(char);
    if (value < 0) throw new Error("alphabet");
    buffer = (buffer << 5) | value;
    bits += 5;
    if (bits >= 8) {
      bits -= 8;
      bytes.push((buffer >>> bits) & 0xff);
      buffer &= (1 << bits) - 1;
    }
  }
  if (bits > 0 && buffer !== 0) throw new Error("trailing bits");
  const decoded = Uint8Array.from(bytes);
  if (encodeBase32(decoded) !== encoded) throw new Error("non-canonical");
  return decoded;
}

function encodeBase32(bytes: Uint8Array): string {
  let buffer = 0;
  let bits = 0;
  let encoded = "";
  for (const byte of bytes) {
    buffer = (buffer << 8) | byte;
    bits += 8;
    while (bits >= 5) {
      bits -= 5;
      encoded += BASE32_ALPHABET[(buffer >>> bits) & 31];
      buffer &= (1 << bits) - 1;
    }
  }
  if (bits > 0) encoded += BASE32_ALPHABET[(buffer << (5 - bits)) & 31];
  return encoded;
}

/** Reject duplicate keys before JSON.parse can silently keep only the last value. */
function rejectDuplicateObjectKeys(json: string): void {
  const keySets: Set<string>[] = [];
  for (let index = 0; index < json.length; index += 1) {
    const char = json[index];
    if (char === "{") {
      keySets.push(new Set());
      continue;
    }
    if (char === "}") {
      keySets.pop();
      continue;
    }
    if (char !== '"') continue;

    const start = index;
    index += 1;
    while (index < json.length) {
      if (json[index] === "\\") {
        index += 2;
      } else if (json[index] === '"') {
        break;
      } else {
        index += 1;
      }
    }
    const token = json.slice(start, index + 1);
    let after = index + 1;
    while (/\s/.test(json[after] ?? "")) after += 1;
    if (json[after] === ":") {
      const keys = keySets[keySets.length - 1];
      if (!keys) throw new Error("key outside object");
      const key = JSON.parse(token) as string;
      if (keys.has(key)) throw new Error("duplicate key");
      keys.add(key);
    }
  }
}

function normalizedHexId(value: unknown): string | null {
  return typeof value === "string" && /^[0-9a-fA-F]{64}$/.test(value) ? value.toLowerCase() : null;
}

function isEndpointHints(value: unknown): value is string[] {
  return (
    Array.isArray(value) &&
    value.length <= 16 &&
    value.every((hint) => typeof hint === "string" && hint.length <= 128 && !/\p{Cc}/u.test(hint))
  );
}

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);
