import { describe, expect, it } from "vitest";
import {
  decodeBrowserWorldTicket,
  isBrowserWorldTicketText,
  matchesVerifiedWorldTicketRelease,
  tryDecodeBrowserWorldTicket,
  WORLD_TICKET_PREFIX,
} from "./world-ticket";

const BASE32_ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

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

function makeTicketFromJson(json: string): string {
  return `${WORLD_TICKET_PREFIX}${encodeBase32(new TextEncoder().encode(json))}`;
}

const VALID_PAYLOAD = {
  version: 1,
  node: "AA".repeat(32),
  world: "demo_world-1",
  capability: "cap-secret-token",
  module_hash: "BB".repeat(32),
  release_identity: "CC".repeat(32),
  publisher: "DD".repeat(32),
  endpoint_hints: ["relay.example:443"],
};

describe("world-ticket decoding and validation", () => {
  it("decodes a canonical ticket, normalizes hex ids to lowercase, and freezes the result", () => {
    const text = `  ${makeTicketFromJson(JSON.stringify(VALID_PAYLOAD))}  `;
    const ticket = decodeBrowserWorldTicket(text);
    expect(ticket).toEqual({
      node: "aa".repeat(32),
      world: "demo_world-1",
      capability: "cap-secret-token",
      moduleHash: "bb".repeat(32),
      releaseIdentity: "cc".repeat(32),
      publisher: "dd".repeat(32),
      endpointHints: ["relay.example:443"],
    });
    expect(Object.isFrozen(ticket)).toBe(true);
    expect(Object.isFrozen(ticket.endpointHints)).toBe(true);
  });

  it("matches verified world release pins case-insensitively", () => {
    const ticket = decodeBrowserWorldTicket(makeTicketFromJson(JSON.stringify(VALID_PAYLOAD)));
    const verified = {
      moduleHash: "BB".repeat(32),
      releaseIdentity: "CC".repeat(32),
      publisher: "DD".repeat(32),
    } as Parameters<typeof matchesVerifiedWorldTicketRelease>[1];

    expect(matchesVerifiedWorldTicketRelease(ticket, verified)).toBe(true);
    expect(matchesVerifiedWorldTicketRelease(ticket, { ...verified, publisher: "ee".repeat(32) })).toBe(false);
  });

  it("rejects duplicate JSON keys, unknown fields, control characters, and non-canonical base32", () => {
    const dupJson = `{"version":1,"version":1,"node":"${"aa".repeat(32)}","world":"w","capability":"c","module_hash":"${"bb".repeat(32)}","release_identity":"${"cc".repeat(32)}","publisher":"${"dd".repeat(32)}"}`;
    expect(() => decodeBrowserWorldTicket(makeTicketFromJson(dupJson))).toThrow("Invalid browser world ticket");

    const unknownField = makeTicketFromJson(JSON.stringify({ ...VALID_PAYLOAD, extra: true }));
    expect(() => decodeBrowserWorldTicket(unknownField)).toThrow("Invalid browser world ticket");

    const ctrlCap = makeTicketFromJson(JSON.stringify({ ...VALID_PAYLOAD, capability: "bad\ntoken" }));
    expect(() => decodeBrowserWorldTicket(ctrlCap)).toThrow("Invalid browser world ticket");

    const ctrlHint = makeTicketFromJson(JSON.stringify({ ...VALID_PAYLOAD, endpoint_hints: ["ok", "bad\u0007"] }));
    expect(() => decodeBrowserWorldTicket(ctrlHint)).toThrow("Invalid browser world ticket");

    // Trailing 'A' breaks canonical base32 round-trip.
    const nonCanonical = `${makeTicketFromJson(JSON.stringify(VALID_PAYLOAD))}A`;
    expect(() => decodeBrowserWorldTicket(nonCanonical)).toThrow("Invalid browser world ticket");
  });

  it("exposes non-throwing tryDecodeBrowserWorldTicket and isBrowserWorldTicketText helpers", () => {
    const valid = makeTicketFromJson(JSON.stringify(VALID_PAYLOAD));
    expect(isBrowserWorldTicketText(valid)).toBe(true);
    expect(tryDecodeBrowserWorldTicket(valid)?.world).toBe("demo_world-1");

    expect(isBrowserWorldTicketText("https://example.com")).toBe(false);
    expect(tryDecodeBrowserWorldTicket("id://ticket/!!!")).toBeNull();
  });
});
