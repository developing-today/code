# Managed relay authority: persistence and migration proposal

**Source-only proposal, #37300.** No live authority, schema migration, token
format, endpoint, relay operation, session creation/switching, or deployment
change is included. Existing authorization paths are unchanged. This extends
the [capability contract](hosted-relay-capability-contract.md), not the pure
decision oracle in `worker/src/relay-grant-contract.ts`.

## Authority inventory

| Existing owner/surface                          | Evidence                                                                                                                                                                                                                                      | Not authority for                                                                                                                        |
| ----------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| PM service owner UI and private client registry | `pm-stack/pm-service/src/mcpx-client-registry.ts`, `McpxClientRegistry.canManage`: owner role plus PM route authorization, exact owner account/binding and verified issuer/subject (including explicit linked Google subject).                | A request-supplied owner, tenant, alias, host or session.                                                                                |
| PM_AUTH_DB lifecycle                            | `pm-stack/pm-service/migrations/0002_mcpx_clients.sql`: owner-account/binding, client revision, expiry, revocation, atomic lifecycle audit; `0005_mcpx_ensure_tables.sql` ensures the client and host-config tables.                          | A target operation grant; there is no such field in the client row.                                                                      |
| PM private managed authority                    | `mcpx-managed-authority.ts`: the bounded short-lived access token is checked against the live client revision and expiry; use requires alias policy and usage audit. Exact single tenant is derived from effective scopes.                    | An authorization to every host, protocol or command a tool can reach; neither a broad namespace nor multiple tenants implies one tenant. |
| PM host configuration                           | `mcpx-host-config.ts`: allow-as-host, expected capabilities and auto-pools.                                                                                                                                                                   | A grant to call a host, a pool entitlement or newly discovered operation.                                                                |
| MCPX OAuth/enrollment and consent               | `worker/src/oauth.ts` (`TokenRecord`, `HostEnrollmentMetadata`) and `consent.ts`: existing enrolled principal, scopes, tool/namespace claims and token family. `authz-adapter.ts` normalizes token or PM authority results.                   | An owner-issued per-operation grant or a verified existing target session.                                                               |
| MCPX Fleet adapter and Fleet hosted worker      | `worker/src/fleet-mcp.ts` (`BoundFleetCaller`), `pkgs/fleet/hosted-worker/src/fleet-parity.ts` (`ParityCallerScope`): caller/repo/capability or agent/binding/repo authorization. Fleet `mcp-audit-store.ts` records typed calls/idempotency. | A grant issuer or a proof of host/session ownership; existing audit is not sufficient grant lifecycle evidence.                          |

The PM private owner authority is the first candidate for new grant issuance.
Reuse it rather than inventing a second owner check. Other existing OAuth
enrollment kinds require their own explicit, reviewed identity/tenant mapping;
no default mapping from the OAuth agent ID, seat, token family, scope, or
repository wildcard. Until that mapping and consent are implemented and
verified, new managed-relay operations are denied to those clients. This does
not revoke or reinterpret their existing authorized endpoints.

## Record proposal v1

A grant is one singular owner-issued authorization, not an array of scopes
that can be combined. Persist opaque grant ID; format version; authority kind;
owner account and binding; authorized client and its revision; verified
principal and exactly one tenant; stable managed host ID; declared protocol,
operation and schema version; existing managed session ID; issuance/expiry;
unique consent decision ID; optional paired revocation time and decision ID.
All IDs are canonical opaque values. Client-visible hostname, tool aliases,
pool, account names and provider labels are display/selection metadata only.
The tenant and existing session identity must come from authoritative records,
not the subject that asks to invoke a command. Browser profile/session identity
must include its separately vetted binding; a browser catalog entry is not a
profile grant.

A unique exact operation declaration and validated provider schema are required.
A registry version or schema change cannot silently expand an old grant.
Only explicit owner approval of the exact new tuple can authorize it. No
wildcard, implicit inheritance, grant composition, inferred session, or
automatic conversion from host registration. Invocation and discovery remain
distinct actions; a discovery result grants nothing. Authorization cannot
start, reassign, switch, or select another session.

The storage shape is exercised in the scratch-only
[fixture](fixtures/relay-grants/proposed-schema.sql) and
[in-memory test](fixtures/relay-grants/test_schema.py). The fixture is not
installed or imported by an application. SQL constraints demonstrate required
fields and representation invariants only, not verified authority, live session
ownership, runtime authorization, or D1 deployment compatibility.

## Implementation and rollout gates

1. **Authority and consent (PM):** implement an explicit owner-only grant
   editor with exact host/protocol/operation/schema/session selections and a
   verifiable tenant/principal choice, bound to the live client owner and current
   policy revision. Store grant and bounded issuance audit atomically; grant
   expiry cannot exceed client authority lifetime. Validate owner/tenant/host
   and session ownership with authoritative services before issuing. Do not
   backfill any effective grants; migrate empty. No automated consent based on
   registrations, aliases, existing access, or ordinary discovery. Revoke
   through the same owner authority, retaining history; deny on auth store or
   ownership lookup failure. Changes to the client revision, owner, binding,
   policy, host/session ownership, or grant invalidation make the grant unusable
   until explicitly reapproved. No scheduled tasks or sessions altered.
2. **MCPX gate:** preserve current outer authorization and parameter validation.
   For each _new_ operation, require the live authoritative grant in addition
   to existing scope/tool policy. Resolve the exact declared operation and
   verified bound target, and check grant status against the current client,
   owner, tenant, expiry and session at decision time. No user-supplied grant
   context or fallback to old broad routes. The existing reference oracle can
   serve as a conformance check after authority lookup, never its substitute.
3. **Fleet/host gate:** independently validate authenticated service context
   against the resolved grant and currently active existing session. Bind the
   decision to the exact declared operation, schema, target and authorized
   request; reject missing, stale, altered, cross-tenant or ambiguous context.
   Establish revocation/expiry guarantees at the host boundary before enabling
   any invocation, including idempotent replays and retries. If authoritative
   state is unreachable, do not invoke; do not switch sessions or protocols.
   Existing admitted endpoints continue their existing policy, without using
   them as a fallback for newly denied operations. No general-purpose raw
   invocation is introduced by this work.
4. **Audit:** record bounded grant/consent/decision IDs, versions, target IDs,
   timestamps, outcome and reason class in appropriate restricted audit stores.
   Separate grant lifecycle from usage; no raw credentials, request bodies,
   browser contents, session data or sensitive arguments in grant records or
   audit. Validate retention and access controls. Do not persist reusable
   authorization decisions in general-purpose caches. Keep denial decisions
   bounded to avoid untrusted string or repeated-write amplification.
5. **Verification before activation (separate reviewed changes):** verify
   actual storage migration with synthetic empty and populated legacy DBs;
   no generated grants and unchanged legacy authorization. Test owner mismatch,
   tenant ambiguity, policy/revision changes, expired/revoked clients and
   grants, distinct discovery and invocation, exact scheme/version/host/session,
   no composition, duplicate/unknown declarations, malformed context, authority
   failure, stale replicas, concurrent revocation, and no session switching.
   Test the same negative matrix at the downstream enforcement point and audit
   redaction/no fallback; prove live revocation in an isolated test tenant
   before enabling any capability for a real client. Use exact-ref remote
   CI and separately reviewed activation. Keep #36467 and #37300 open until
   deployment and real bounded acceptance evidence exist.

Remaining unknowns: authoritative mapping for non-PM enrollment methods,
tenant/canonical managed session ownership and host identity provenance,
host-side revocation coordination, and the actual audit retention and rollout
owner. Repository inspection does not establish these live properties.
