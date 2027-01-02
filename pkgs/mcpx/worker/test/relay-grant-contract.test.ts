import { describe, expect, it } from "vitest";
import {
  meetsExistingRelayGrantContract,
  type ExistingRelayTarget,
  type VerifiedRelayAuthority,
  type VerifiedRelayGrant,
  type VerifiedRelaySession,
  type DeclaredRelayOperation,
} from "../src/relay-grant-contract.js";

const authority: VerifiedRelayAuthority = { principalId: "fixture-client", tenantId: "fixture-tenant" };
const session: VerifiedRelaySession = {
  ...authority,
  hostId: "fixture-host",
  sessionId: "fixture-session",
};
const declared: DeclaredRelayOperation = {
  protocol: "mcp",
  operation: "fixture.status",
  schemaVersion: "v1",
};
const target: ExistingRelayTarget = { ...session, ...declared };
const grant: VerifiedRelayGrant = { ...target, principalId: authority.principalId, expiresAt: 100, revoked: false };

describe("existing managed relay reference grant contract (no runtime wiring)", () => {
  function evaluate(
    changedTarget = target,
    grants = [grant],
    registry = [declared],
    verifiedAuthority = authority,
    verifiedSession = session,
    now = 99,
  ) {
    return meetsExistingRelayGrantContract(verifiedAuthority, verifiedSession, changedTarget, registry, grants, now);
  }

  it("accepts one exact grant for a uniquely declared operation and bound existing session", () => {
    expect(evaluate()).toBe(true);
  });

  it("requires the exact declared host, protocol, operation, schema and session", () => {
    for (const changed of [
      { ...target, hostId: "other-host" },
      { ...target, protocol: "acp" as const },
      { ...target, operation: "fixture.other" },
      { ...target, schemaVersion: "v2" },
      { ...target, sessionId: "other-session" },
      { ...target, tenantId: "other-tenant" },
    ])
      expect(evaluate(changed)).toBe(false);
    expect(evaluate(target, [grant], [])).toBe(false);
    expect(evaluate(target, [grant], [declared, declared])).toBe(false);
  });

  it("refuses wildcard grants, composed partial grants and unbound principals", () => {
    expect(evaluate(target, [{ ...grant, operation: "*" }])).toBe(false);
    expect(evaluate(target, [{ ...grant, hostId: "*" }])).toBe(false);
    expect(
      evaluate(target, [
        { ...grant, hostId: "other-host" },
        { ...grant, operation: "fixture.other" },
      ]),
    ).toBe(false);
    expect(evaluate(target, [{ ...grant, principalId: "other-client" }])).toBe(false);
    expect(evaluate(target, [grant], [declared], { ...authority, tenantId: "other-tenant" })).toBe(false);
    expect(evaluate(target, [grant], [declared], authority, { ...session, principalId: "other-client" })).toBe(false);
  });

  it("requires canonical identifiers, an active grant and a well-defined evaluation time", () => {
    for (const operation of ["*", "fixture.*", "fixture..status", " fixture.status", "fixture.status "]) {
      const malformed = { ...target, operation };
      expect(evaluate(malformed, [{ ...grant, operation }], [{ ...declared, operation }])).toBe(false);
    }
    expect(evaluate(target, [{ ...grant, revoked: true }])).toBe(false);
    expect(evaluate(target, [{ ...grant, expiresAt: 99 }])).toBe(false);
    expect(evaluate(target, [], [declared])).toBe(false);
    expect(evaluate(target, [grant], [declared], authority, session, NaN)).toBe(false);
  });
});
