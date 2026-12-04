# Fleet KV grant admission: membership source decision

**Parent:** [#19874](https://github.com/developing-today/code/issues/19874)

**Related build:** [#13316](https://github.com/developing-today/code/issues/13316)

**Research snapshot:** 2026-12-04, repository main at the start of queue task #27533.

## Question

Can an existing Fleet identity or group-membership source authorize `fleet kv grant admit`, and what contract must the admission path enforce?

## Source inventory

| Candidate | Authority and principal binding | Freshness and revocation | Decision |
| --- | --- | --- | --- |
| Fleet hosted tenancy directory | The RP JWT is signature/issuer/audience validated; its `(issuer, subject)` resolves to an active account and canonical `bindingId`. The current `TenancyDirectory` exposes only `resolveSubject` and service-token lookup; `SubjectRecord` has only `bindingId` and `active` ([`tenancy.ts:1-49`](../../pkgs/fleet/hosted-worker/src/tenancy.ts#L1-L49), [`auth.ts:254-278`](../../pkgs/fleet/hosted-worker/src/auth.ts#L254-L278)). | Subject activity is checked on each authenticated request through the configured directory. The production tenancy database is explicitly not implemented yet; current sources are fixture-backed ([`tenancy.ts:16-25`](../../pkgs/fleet/hosted-worker/src/tenancy.ts#L16-L25)). No group-membership rows or lookup exist. | Best existing identity seam, but it cannot currently answer group membership. Extend the authoritative tenancy source, keyed by `bindingId`, rather than inventing a second identity mapping. |
| RP JWT roles and agent claims | The token supplies role names and, for agent callers, lane and session. The supported claim type does not define a group claim ([`jwt.ts:42-54`](../../pkgs/fleet/hosted-worker/src/jwt.ts#L42-L54)). | Token signature and lifetime are checked; membership freshness and membership-revocation behavior are not defined. Adding an arbitrary `groups` claim would have no current contract. | Not a membership source. Roles gate operator capability; they do not prove membership in a named KV group. |
| Message bridge registry / enrollment | The registry stores agent names and optional groups for message routing. An owner-minted per-agent bootstrap credential binds groups and credentialed `hello` cannot change them. The shared Fleet token deliberately permits caller-supplied groups ([`bridge.md:13-18`](../../pkgs/fleet/book/reference/bridge.md#L13-L18), [`bridge.md:330-342`](../../pkgs/fleet/book/reference/bridge.md#L330-L342), [`bridge.md:442-456`](../../pkgs/fleet/book/reference/bridge.md#L442-L456)). | Bootstrap credentials can be revoked, and the registry has last-seen state. The documented registry records agents that have said hello; it does not bind bridge agents to hosted RP `bindingId`s or define group-removal propagation into KV grants. | Not sufficient for KV authorization. Owner-bound bridge groups are useful routing metadata, but are not linked to the authenticated tenancy principal; shared-token groups are explicitly caller-asserted. |
| ID group subsystem | The ID CLI documents groups and role operations, but group join/admission is unavailable and records no membership ([`cli-groups-identity.md:168-188`](../../pkgs/id/book/reference/cli-groups-identity.md#L168-L188)). Its member/account identifiers also have no current mapping to Fleet tenancy `bindingId`. | No implemented admission or membership lifecycle to query. | Not available as an authoritative source for this feature. |
| Existing KV grants | `kv_grants` stores group-to-database namespace/operation permissions. The door checks for a grant row and refuses unprovisioned group databases ([`kv-door.ts:499-527`](../../pkgs/fleet/hosted-worker/src/kv-door.ts#L499-L527), [`kv-central.md:73-90`](../../pkgs/fleet/book/operations/kv-central.md#L73-L90)). | Grant rows are added by the admin `grants.upsert` statement and can be revoked; the CLI intentionally exposes only `list` and `revoke` ([`cli.rs:108-112`](../../pkgs/fleet/crates/fleet-kv/src/cli.rs#L108-L112)). | This is the authorization result, not evidence that a principal belongs to the group. It cannot bootstrap its own membership proof. |

The Fleet KV design requires admission to check group membership and namespace ownership, while retaining explicit grants and a fail-closed policy ([design §3, D014](../../doc/2026-11-23T12-45-00Z_design_fleet_kv/2026-11-23T12-45-00Z_design_fleet_kv.md#L55-L62)). That requirement is not an implemented source contract.

## Decision

No existing source is sufficient to authorize `grant admit`. Keep admission unavailable until an authoritative membership source exists. The source should be the Fleet tenancy directory because that is where a validated RP subject is already mapped to the canonical `bindingId`; bridge routing groups, token-supplied labels, and unbound ID group records must not be substituted.

The missing contract is an operator-controlled membership directory keyed by canonical `bindingId` and normalized group ID, with an authoritative lookup and auditable add/remove operations. Admission must bind the authenticated caller to its `bindingId`, require a separate KV administrator role to perform the grant operation, look up current membership and namespace ownership at the point of admission, and fail closed on missing, inactive, stale, or unavailable membership data. Caller-provided group labels and unrecognized JWT claims are never membership proof. Membership changes need a specified revision/freshness rule and an explicit effect on existing group grants before admission ships.

`kv-admin` remains operator authorization for changing grants. Group membership alone must never confer permission to add or revoke a grant. Conversely, an operator's `kv-admin` role does not prove membership in the target group or ownership of the target namespace.

## Follow-up routing

The bounded source and admission work is tracked by [#19892](https://github.com/developing-today/code/issues/19892), enqueued as Fleet task `27544` in `repo-health-code-pilot`. That issue requires a concrete membership schema/source, principal binding, freshness and revocation semantics, audit record, fail-closed lookup, and narrow `grant admit` integration before the CLI becomes available. No live grant, production database, or credential was changed for this research.

## Change log

- 2026-12-04: inspected the current tenancy, hosted auth, RP token, bridge enrollment, ID group, KV grant, and D014 design contracts; selected the tenancy directory as the required source seam and recorded that it does not yet implement group membership.
