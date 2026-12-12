export type BrowserTicketJoinPreflight = {
  nativeJoin: "available" | "unavailable";
  browserWasmJoin: "available" | "unavailable";
  comparativePerformance: "measured" | "unmeasured";
  mayConnect: boolean;
};

/** Temporary baseline, intentionally incorrect until the preflight contract is implemented. */
export function browserTicketJoinPreflight(): BrowserTicketJoinPreflight {
  return {
    nativeJoin: "unavailable",
    browserWasmJoin: "available",
    comparativePerformance: "measured",
    mayConnect: true,
  };
}
