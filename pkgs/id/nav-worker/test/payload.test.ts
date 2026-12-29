// The mcpx payload contract: validation strictness mirrors the
// adapter's (pkgs/mcpx/worker/src/id-mcp.ts), and the mapping onto
// the wire request is the one the Rust fixture harness also applies.

import { describe, expect, it } from "vitest";
import { payloadToWireRequest } from "../src/payload.ts";

describe("payloadToWireRequest", () => {
  it("maps the fields the executor speaks", () => {
    const mapped = payloadToWireRequest({ op: "neighbors", id: "note", limit: 7 });
    expect(mapped).toEqual({
      ok: true,
      request: { op: "neighbors", target: "note", page_size: 7 },
    });
  });

  it("maps target and max_depth for path", () => {
    const mapped = payloadToWireRequest({
      op: "path",
      id: "fork",
      target: "reply",
      max_depth: 2,
    });
    expect(mapped).toEqual({
      ok: true,
      request: { op: "path", target: "fork", to: "reply", max_depth: 2 },
    });
  });

  it("refuses what the adapter refuses", () => {
    const refusals: [unknown, string][] = [
      [null, "not-an-object"],
      [[], "not-an-object"],
      [{ op: "neighbors", id: "note", reveal: true }, "unknown-keys"],
      [{ op: "likes", id: "note" }, "unknown-op"],
      [{ op: "neighbors" }, "missing-id"],
      [{ op: "neighbors", id: "" }, "missing-id"],
      [{ op: "path", id: "a", target: 4 }, "invalid-target"],
      [{ op: "neighbors", id: "note", limit: 0 }, "invalid-limit"],
      [{ op: "neighbors", id: "note", limit: 51 }, "invalid-limit"],
      [{ op: "neighbors", id: "note", limit: 2.5 }, "invalid-limit"],
      [{ op: "path", id: "a", max_depth: 0 }, "invalid-max-depth"],
      [{ op: "path", id: "a", max_depth: 7 }, "invalid-max-depth"],
    ];
    for (const [body, refusal] of refusals) {
      expect(payloadToWireRequest(body)).toEqual({ ok: false, refusal });
    }
  });
});
