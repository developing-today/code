// @vitest-environment happy-dom

import { describe, expect, it } from "vitest";
import { browserTicketJoinPreflight, renderBrowserTicketJoinDisclosure } from "./world-ticket-preflight";
import { decodeBrowserWorldTicket, matchesVerifiedWorldTicketRelease } from "./world-ticket";

function ticketUri(json: string): string {
  const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
  const bytes = new TextEncoder().encode(json);
  let buffer = 0;
  let bits = 0;
  let encoded = "";
  for (const byte of bytes) {
    buffer = (buffer << 8) | byte;
    bits += 8;
    while (bits >= 5) {
      bits -= 5;
      encoded += alphabet[(buffer >>> bits) & 31];
    }
  }
  if (bits > 0) encoded += alphabet[(buffer << (5 - bits)) & 31];
  return `id://ticket/${encoded}`;
}

describe("browser ticket join preflight", () => {
  it("reports the native/browser capability difference without claiming performance", () => {
    // Oracle: the checked-in capability contract in the #22017 design record.
    // A preflight is pure and has no transport handle, so it cannot dial or
    // silently route through a server-side WebSocket.
    expect(browserTicketJoinPreflight()).toEqual({
      nativeJoin: "available",
      nativeTransport: "Native ticket join uses Iroh QUIC and verifies the signed release.",
      browserWasmJoin: "unavailable",
      browserTransport:
        "Browser WASM cannot join this ticket directly; the existing browser world client is server-hosted WebSocket, not native Iroh QUIC.",
      comparativePerformance: "unmeasured",
      performanceDisclosure: "Native versus browser ticket-join performance has not been measured.",
      mayConnect: false,
    });
  });

  it("renders the unavailable join and unmeasured performance without offering a handoff", () => {
    const panel = renderBrowserTicketJoinDisclosure(document);
    expect(panel.tagName).toBe("SECTION");
    expect(panel.getAttribute("aria-label")).toBe("Ticket join compatibility");
    expect(panel.querySelector("h2")?.textContent).toBe("Ticket join compatibility");
    const messages = Array.from(panel.querySelectorAll("p"), (paragraph) => paragraph.textContent);
    const preflight = browserTicketJoinPreflight();
    expect(messages).toEqual([
      preflight.nativeTransport,
      preflight.browserTransport,
      preflight.performanceDisclosure,
    ]);
    const control = panel.querySelector("button");
    expect(control?.type).toBe("button");
    expect(control?.disabled).toBe(true);
    expect(panel.querySelectorAll("a, form, input")).toHaveLength(0);
  });

  it("decodes a native canonical ticket and pins it to the verified release", () => {
    // Golden oracle: the deterministic invitation() fixture in
    // crates/id-cli/src/commands/world/invitation.rs serializes this payload.
    const ticket = decodeBrowserWorldTicket(
      "id://ticket/PMRHMZLSONUW63RCHIYSYITON5SGKIR2EIYTCMJRGEYTCMJRGEYTCMJRGEYTCMJRGEYTCMJRGEYTCMJRGEYTCMJRGEYTCMJRGEYTCMJRGEYTCMJRGEYTCMJRGEYTCMJRGEYTCMJRGEYTCMJREIWCE53POJWGIIR2EJQXEZLOMERCYITDMFYGCYTJNRUXI6JCHIRHIZLTOQWWGYLQMFRGS3DJOR4S23TPOQWWCLLTMVRXEZLUEIWCE3LPMR2WYZK7NBQXG2BCHIRDEMRSGIZDEMRSGIZDEMRSGIZDEMRSGIZDEMRSGIZDEMRSGIZDEMRSGIZDEMRSGIZDEMRSGIZDEMRSGIZDEMRSGIZDEMRSGIZDEMRSGIRCYITSMVWGKYLTMVPWSZDFNZ2GS5DZEI5CEMZTGMZTGMZTGMZTGMZTGMZTGMZTGMZTGMZTGMZTGMZTGMZTGMZTGMZTGMZTGMZTGMZTGMZTGMZTGMZTGMZTGMZTGMZTGMZTGMZSELBCOB2WE3DJONUGK4RCHIRDINBUGQ2DINBUGQ2DINBUGQ2DINBUGQ2DINBUGQ2DINBUGQ2DINBUGQ2DINBUGQ2DINBUGQ2DINBUGQ2DINBUGQRH2",
    );
    expect(ticket).toEqual({
      node: "11".repeat(32),
      world: "arena",
      capability: "test-capability-not-a-secret",
      moduleHash: "22".repeat(32),
      releaseIdentity: "33".repeat(32),
      publisher: "44".repeat(32),
      endpointHints: [],
    });
    expect(
      matchesVerifiedWorldTicketRelease(ticket, {
        moduleHash: ticket.moduleHash,
        releaseIdentity: ticket.releaseIdentity,
        publisher: ticket.publisher,
        messageSet: [],
        tableVersion: 3,
      }),
    ).toBe(true);
    expect(
      matchesVerifiedWorldTicketRelease(ticket, {
        moduleHash: "55".repeat(32),
        releaseIdentity: ticket.releaseIdentity,
        publisher: ticket.publisher,
        messageSet: [],
        tableVersion: 3,
      }),
    ).toBe(false);
  });

  it("rejects unsupported, malformed, and ambiguous browser tickets", () => {
    expect(() => decodeBrowserWorldTicket("id://ticket/not-base32!")).toThrow();
    expect(() => decodeBrowserWorldTicket("idworld:invite:v1:AA")).toThrow();
    const duplicateWorld = ticketUri(
      '{"version":1,"node":"1111111111111111111111111111111111111111111111111111111111111111","world":"arena","world":"other","capability":"secret","module_hash":"2222222222222222222222222222222222222222222222222222222222222222","release_identity":"3333333333333333333333333333333333333333333333333333333333333333","publisher":"4444444444444444444444444444444444444444444444444444444444444444"}',
    );
    expect(() => decodeBrowserWorldTicket(duplicateWorld)).toThrow();
  });
});
