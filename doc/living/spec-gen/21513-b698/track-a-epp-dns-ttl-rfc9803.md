# RFC 9803: EPP Mapping for DNS Time-to-Live (TTL) Values (A925-A927)

- **Primary Source**: [RFC 9803 -- Extensible Provisioning Protocol (EPP) Mapping for DNS Time-to-Live (TTL) Values](https://www.rfc-editor.org/info/rfc9803/) (G. Brown; REGEXT WG; June 2025; Proposed Standard; DOI `https://doi.org/10.17487/RFC9803`)
- **Batch / Track**: `21513-b698` / Track A (`A925-A927`)
- **Related Issues**: Refs #21513, Refs #18437, Refs #20785

## 1. Namespace and Registry Identifiers

RFC 9803 extends the EPP Domain Name Mapping (RFC 5731) and Host Mapping (RFC 5732) so registrars can query and provision per-RRTYPE DNS TTL values at the parent zone cut.

| Artifact      | URI                                      | IANA Status         |
| ------------- | ---------------------------------------- | ------------------- |
| XML Namespace | `urn:ietf:params:xml:ns:epp:ttl-1.0`     | Registered (Active) |
| XML Schema    | `urn:ietf:params:xml:schema:epp:ttl-1.0` | Registered (Active) |

## 2. `<ttl:ttl>` Element Schema and Constraints

Each `<ttl:ttl>` element carries either:

- A non-negative integer in `0..2147483647` (seconds), or
- Empty content (instructing the server to revert the RRTYPE to the server default TTL).

### 2.1 Required `for` Attribute and Custom RRTYPEs

- Allowed `for` values: `"NS"`, `"DS"`, `"DNAME"`, `"A"`, `"AAAA"`, or `"custom"`.
- When `for="custom"`, the `custom` attribute is REQUIRED and MUST match the regex `A|[A-Z][A-Z0-9\-]*[A-Z0-9]`, correspond to a registered IANA DNS RRTYPE, and be valid above a zone cut.
- **Uniqueness**: `@for` (and `@custom` when `for="custom"`) MUST be unique within each `<ttl:create>`, `<ttl:update>`, and `<ttl:infData>` container.

### 2.2 Response-Only Policy Attributes

Response `<ttl:ttl>` elements may carry `min`, `default`, and `max` integer attributes satisfying:

- `min < max`
- `min <= default <= max`
- `min`, `default`, and `max` MUST NOT appear in client `<create>` or `<update>` commands.

## 3. EPP `<info>` Modes and Error Codes

Clients control response verbosity using `<ttl:info policy="false|true"/>` (XML boolean `0`, `1`, `false`, `true`):

| Mode         | Trigger                                  | Server Response Behavior                                                           |
| ------------ | ---------------------------------------- | ---------------------------------------------------------------------------------- |
| Default Mode | `policy="false"` or `<ttl:info>` omitted | Returns only non-default TTLs; omits `min`, `default`, and `max`                   |
| Policy Mode  | `policy="true"`                          | Returns all supported RRTYPEs along with `min`, `default`, and `max` policy bounds |

### Command Validation Error Codes

| EPP Result Code | Meaning                     | Trigger Condition                                                                                                          |
| --------------- | --------------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| `2004`          | Parameter value range error | TTL value in `<create>` or `<update>` falls outside server `min..max` policy bounds                                        |
| `2306`          | Parameter value policy      | Unsupported or inapplicable RRTYPE (including `A` or `AAAA` on a domain object when the server uses the host-object model) |

Out-of-band server-side TTL changes or automatic policy resets MAY be communicated to clients using the EPP Change Poll Extension (RFC 8590).

## 4. Operational and Security Considerations

- **Pre-Change TTL Lowering**: Operators SHOULD lower TTLs at least one current-TTL period before executing DNS delegation or DNSSEC key rollover changes so cached records expire cleanly.
- **Abuse Mitigation**: Registries SHOULD enforce narrower policy bounds than the schema range `0..2147483647` to mitigate fast-flux DNS abuse (ICANN SAC-025) and long-lived cache poisoning following registrar account compromise.

## 5. Verification Checklist (Producer Static Audit)

- Validate unique `@for` / `@custom` keys per `<ttl:create>`, `<ttl:update>`, and `<ttl:infData>`.
- Reject client commands carrying `min`, `default`, or `max` attributes.
- Return `2004` for out-of-range values and `2306` for inapplicable RRTYPEs (such as `A`/`AAAA` on domain objects under host-object registries).
- Confirm Policy Mode (`policy="true"`) returns all supported RRTYPEs with `min < max` and `min <= default <= max`.

## 6. Related Living Specifications

- [`fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) — Surface 7 Cloudflare Worker cron triggers statically audited at `82fc60566434` (17/17 entries matched; `compiled_by_producer: false`).
- [`patch-series-exchange.md`](../../patch-series-exchange.md) — Flat `r3` producer exchange contract.
