# Hosted MCPX managed-relay capability contract

Status: **evidence and coverage contract v1**, not a declaration of universal
provider support. See #36388 (bridge retirement) and #36467 (host-local MCP).
This document applies to the hosted MCPX boundary, not the local daemon
operation declarations in [parity.md](parity.md).

## Coverage record

For each provider, deployed instance and supported operation, record:

- exact managed host identifier, provider and protocol (native API, MCP, ACP,
  CLI or browser-mediated capability), not a guessed hostname or executable;
- adapter revision, upstream version, transport and command/tool schema version;
- explicitly defined operation name, input/output schemas and required
  scope/capability; host, protocol and operation grant must remain distinct;
- the authority that issued the grant, principal/tenant and existing managed
  session identity where applicable; expiry and revocation semantics;
- support state: declared, tested, deployed-and-verified, unavailable,
  unsupported, or denied-by-policy. Record exact test/ref and time for
  verification; absent evidence is not support.

Listing/discovery does not authorize a call. A documented CLI flag, native API
route, MCP method or ACP operation is not automatically a hosted capability.
Unrecognized names, schemas, unsupported protocol versions and unavailable
hosts must return an explicit refusal or unavailable result, never fall back
to a differently privileged route, host or session. A holder of a discovery
grant cannot invoke actions solely because they are discoverable. Access to
one hosted session cannot create, move, reassign or switch sessions. Session
identity must derive from verified authorization, not a caller override.
Browser capabilities must retain the browser/profile and consent boundary;
unrestricted debugging access is not implied by a browser availability claim.

## Common hosted boundary: evidence today

| Surface                                                          | Current evidence                                                                                                                       | Remaining evidence                                                                                                                                                           |
| ---------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| MCPX hosted tool catalog                                         | Known Fleet scope map, descriptions and consent catalog; existing parity tests compare these to declared upstream tools.               | Version/protocol-specific provider inventory and host-scoped grants are not established by catalog parity.                                                                   |
| host.local_mcp.servers / search                                  | Defined scope hosts:read; synthetic outer authorization regression checks explicit capability, scope, expiration and requested tenant. | Verify live discovery with per-host and per-server grants; distinguish stale/cached inventory from live capabilities.                                                        |
| host.local_mcp.call                                              | Defined scope hosts:exec; same synthetic outer gate and separate invocation grant.                                                     | #36467 tracks narrower host/server grants, bound client sessions, method/schema checks, offline and revocation behavior. Outer gate is not proof of target-side enforcement. |
| Native API, MCP, ACP and CLI operations for individual providers | No cross-provider version-specific certification in this document. Local generated daemon route parity is not provider parity.         | Provider adapters must supply coverage records, reject unknown commands and preserve existing authorized session/tenant binding.                                             |
| Browser operations                                               | No browser remote-debugging coverage established here.                                                                                 | Per-browser/managed-profile capability inventory and safe, bounded operations, separately authorized and tested.                                                             |

The deployed host-local MCP slice (#37003) establishes registration and its
reported Worker release; it does not establish every upstream interface or
per-host/command authorization. Bridge/Commander retirement remains #36388.

## Acceptance

Before a new operation is called through hosted MCPX, require its declared and
versioned schema, purpose-specific grant and server-side validation of the
authorized host/protocol/operation/session. Verify explicit denials for unknown,
malformed, expired, cross-tenant, cross-host, wrong-protocol and differently
scoped requests using isolated fixtures. Verify loss of connectivity does not
select a different host/session. A conformance test for a local adapter must not
be reported as live remote proof. In particular, the outer-gate test
`worker/test/hosted-relay-contract.test.ts` only evaluates synthetic authorization
and catalog registration: it cannot certify downstream host/session enforcement.
