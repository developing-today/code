import { describe, expect, it } from "vitest";
import { browserTicketJoinPreflight } from "./world-ticket-preflight";

describe("browser ticket join preflight", () => {
  it("reports the native/browser capability difference without claiming performance", () => {
    // Oracle: the checked-in capability contract in the #22017 design record.
    // A preflight is pure and has no transport handle, so it cannot dial or
    // silently route through a server-side WebSocket.
    expect(browserTicketJoinPreflight()).toEqual({
      nativeJoin: "available",
      browserWasmJoin: "unavailable",
      comparativePerformance: "unmeasured",
      mayConnect: false,
    });
  });
});
