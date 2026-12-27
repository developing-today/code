// @vitest-environment happy-dom

import { describe, expect, it } from "vitest";
import { browserTicketJoinPreflight, renderBrowserTicketJoinDisclosure } from "./world-ticket-preflight";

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
});
