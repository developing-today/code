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

/** Build a disclosure for the ticket-entry surface without taking a ticket or transport. */
export function renderBrowserTicketJoinDisclosure(doc: Document): HTMLElement {
  const preflight = browserTicketJoinPreflight();
  const region = doc.createElement("section");
  region.setAttribute("aria-label", "Ticket join compatibility");

  const heading = doc.createElement("h2");
  heading.textContent = "Ticket join compatibility";
  region.append(heading);

  for (const standalone of [
    preflight.nativeTransport,
    preflight.browserTransport,
    preflight.performanceDisclosure,
  ]) {
    const paragraph = doc.createElement("p");
    paragraph.textContent = standalone;
    region.append(paragraph);
  }

  const unavailable = doc.createElement("button");
  unavailable.type = "button";
  unavailable.disabled = !preflight.mayConnect;
  unavailable.textContent = "Browser ticket join unavailable";
  region.append(unavailable);
  return region;
}
