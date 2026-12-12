export type BrowserTicketJoinPreflight = Readonly<{
  nativeJoin: "available";
  nativeTransport: string;
  browserWasmJoin: "unavailable";
  browserTransport: string;
  comparativePerformance: "unmeasured";
  performanceDisclosure: string;
  mayConnect: false;
}>;

/**
 * Current capability boundary for #22017's browser ticket-join path.
 * This is deliberately pure and has no transport handle: callers can show
 * the disclosure before any attempt to connect or choose another authority.
 */
export function browserTicketJoinPreflight(): BrowserTicketJoinPreflight {
  return Object.freeze({
    nativeJoin: "available",
    nativeTransport: "Native ticket join uses Iroh QUIC and verifies the signed release.",
    browserWasmJoin: "unavailable",
    browserTransport:
      "Browser WASM cannot join this ticket directly; the existing browser world client is server-hosted WebSocket, not native Iroh QUIC.",
    comparativePerformance: "unmeasured",
    performanceDisclosure: "Native versus browser ticket-join performance has not been measured.",
    mayConnect: false,
  });
}
