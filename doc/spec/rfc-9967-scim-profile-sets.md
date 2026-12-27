# RFC 9967: System for Cross-Domain Identity Management (SCIM) Profile for Security Event Tokens (SETs)

- **RFC:** [RFC 9967](https://www.rfc-editor.org/info/rfc9967/)
- **DOI:** `10.17487/RFC9967`
- **Status:** Proposed Standard (IETF Standards Track)
- **Updates:** RFC 7643, RFC 7644
- **Working Group / Area:** SCIM WG / Security Area (SEC)
- **Published:** May 2026
- **Authors:** P. Hunt (Ed., Independent Identity), N. Cam-Winget (Cisco), M. Kiser (Sailpoint), J. Schreiber (Workday)
- **Tracking:** `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Overview

RFC 9967 defines a Security Event Token (SET, RFC 8417) profile for System for Cross-Domain Identity Management (SCIM). It enables asynchronous identity event propagation across domains for four workflows:

1. **Domain-Based Replication (DBR):** `:full` event variants carrying resource attributes in `data`.
2. **Coordinated Provisioning (CP):** `:notice` event variants carrying changed attribute names in `attributes`, prompting receivers to fetch authoritative state via SCIM `GET`.
3. **Feed Membership Changes:** Adding or removing resources from a replication/provisioning feed (`feed:add`, `feed:remove`).
4. **Asynchronous SCIM Requests:** Decoupled completion notifications (`misc:asyncresp`) for long-running single and Bulk SCIM operations.

## 2. Subject Identification and Common Claims (Sections 2.1-2.2, 2.4)

- **Top-Level `sub_id` (Section 2.1):** SCIM SETs **MUST** identify the subject using the top-level `sub_id` claim (RFC 9493) with:
  - `"format": "scim"` (REQUIRED)
  - `"uri"` (REQUIRED): relative SCIM resource URI (e.g., `"/Users/2819c223-7f76-453a-919d-413861904646"`)
  - Optional disambiguators: `"externalId"`, `"id"`, or unique SCIM attributes such as `userName` or `emails`.
  - Producers **MUST NOT** use the JWT `sub` claim and **MUST NOT** nest `sub_id` inside the `events` object.
- **Transaction Correlation (`txn`):** REQUIRED string claim correlating multiple SETs belonging to the same logical transaction (distinct from per-token unique `jti`).
- **Resource Version (`version`):** Optional ETag corresponding to the SCIM resource `meta.version`.
- **Mutual Exclusivity of `data` and `attributes`:** `:full` events carry `data` and `:notice` events carry `attributes`. Both `data` and `attributes` **MUST NOT** appear in the same event payload.

## 3. Asynchronous SCIM Requests (Sections 2.5.1, 3 -- Updates RFC 7644)

- **Client Request:** Sends HTTP header `Prefer: respond-async` (RFC 7240). Servers SHOULD support the `wait` preference; `Accept` is ignored for the asynchronous acknowledgment response.
- **Server Acceptance:** Returns HTTP `202 Accepted` with:
  - Empty message body
  - `Preference-Applied: respond-async`
  - `Location` header pointing to the status/result resource
  - Permanent HTTP header **`Set-Txn`**, whose value matches the `txn` claim in the eventual completion SET.
- **Bulk Operations (Section 2.5.1.2):** The server **MUST** emit one `misc:asyncresp` SET per bulk operation using `txn = "<base_txn>:<zero_based_index>"` (MUST NOT use `bulkId` for correlation).
- **Error Reporting:** Failed asynchronous operations include a `response` object formatted according to the RFC 7644 Section 3.12 SCIM Error schema.

## 4. ServiceProviderConfig Discovery Schema (Section 4 -- Updates RFC 7643)

RFC 9967 adds the optional complex attribute `securityEvents` to `urn:ietf:params:scim:schemas:core:2.0:ServiceProviderConfig`:

- `asyncRequest`: string enum -- `"none"`, `"long"`, or `"request"`.
- `eventUris`: multivalued list of supported SCIM Event URIs.

## 5. IANA Registrations (Section 7)

- **HTTP Field Name Registry (Permanent):** `Set-Txn`
- **SCIM Schema Registry:** Updates reference for `urn:ietf:params:scim:schemas:core:2.0:ServiceProviderConfig`.
- **`SCIM Event URIs` Registry (Expert Review):** URN template `urn:ietf:params:scim:event:{class}:{name}:{other}` with 12 initial URIs:

| Event URI (`urn:ietf:params:scim:event:...`) | Mode / Semantics                                                           |
| :------------------------------------------- | :------------------------------------------------------------------------- |
| `feed:add`                                   | Resource added to feed                                                     |
| `feed:remove`                                | Resource removed from feed                                                 |
| `prov:create:notice` / `prov:create:full`    | Resource created (`attributes` vs. `data`)                                 |
| `prov:patch:notice` / `prov:patch:full`      | Resource patched (`attributes` vs. `data`)                                 |
| `prov:put:notice` / `prov:put:full`          | Resource replaced (`attributes` vs. `data`)                                |
| `prov:delete`                                | Resource deleted (no payload/qualifiers; MUST NOT also emit `feed:remove`) |
| `prov:activate`                              | Resource activated                                                         |
| `prov:deactivate`                            | Resource deactivated                                                       |
| `misc:asyncresp`                             | Asynchronous SCIM request completion/error                                 |

## 6. Security Considerations (Section 5)

- Transport MUST use TLS conforming to BCP 195.
- JWS signature verification (RFC 7515) is mandatory whenever publisher and receiver do not communicate directly (e.g., via intermediaries or event hubs).
- Receivers SHOULD persist received SETs before acknowledging delivery.
- Asynchronous `Location` result URIs MUST require client authentication and authorization.
- For high-churn or large SCIM `Group` resources, publishers SHOULD prefer `prov:patch:*` or `:notice` events over `prov:put:full` to limit payload amplification and stale overwrites.

## 7. Conformance Checklist

- [ ] Emit top-level `sub_id` (`format: "scim"`, relative `uri`) and reject SCIM SETs using JWT `sub` or nested `sub_id`.
- [ ] Enforce mutual exclusivity of `data` (`:full`) and `attributes` (`:notice`).
- [ ] Emit `prov:delete` without payload qualifiers and suppress companion `feed:remove` events on deletion.
- [ ] Return `202 Accepted` with empty body, `Preference-Applied: respond-async`, `Location`, and `Set-Txn` for accepted async requests.
- [ ] Emit per-operation `misc:asyncresp` SETs with `txn = "<base_txn>:<zero_based_index>"` for Bulk requests.
- [ ] Advertise `securityEvents` (`asyncRequest`, `eventUris`) in `ServiceProviderConfig`.
