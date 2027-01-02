// Metric census D (#37353): a subscriber keepalive "ping" must be
// answered by the platform (setWebSocketAutoResponse), not by waking
// the Durable Object in webSocketMessage. Oracle: constructing the
// object registers exactly one auto-response pair, "ping" ->
// {"type":"pong"}, so idle subscribers cost no DO requests/duration.
import { describe, expect, test } from "bun:test";
import { DecisionSetEvents } from "../src/index.ts";

describe("DecisionSetEvents ping auto-response", () => {
  test("registers ping -> pong with the platform on construction", () => {
    const pairs: Array<{ request: string; response: string }> = [];
    class FakePair {
      constructor(
        public request: string,
        public response: string,
      ) {}
    }
    const g = globalThis as Record<string, unknown>;
    const previous = g.WebSocketRequestResponsePair;
    g.WebSocketRequestResponsePair = FakePair;
    try {
      const state = {
        storage: {},
        acceptWebSocket: () => {},
        getWebSockets: () => [],
        setWebSocketAutoResponse: (pair: FakePair) => pairs.push(pair),
      };
      new DecisionSetEvents(state as unknown as DurableObjectState);
    } finally {
      g.WebSocketRequestResponsePair = previous;
    }
    expect(pairs).toHaveLength(1);
    expect(pairs[0].request).toBe("ping");
    expect(JSON.parse(pairs[0].response)).toEqual({ type: "pong" });
  });
});
