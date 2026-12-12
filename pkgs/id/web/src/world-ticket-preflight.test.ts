import { describe, expect, it } from "vitest";
import { browserTicketJoinPreflight } from "./world-ticket-preflight";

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
});
