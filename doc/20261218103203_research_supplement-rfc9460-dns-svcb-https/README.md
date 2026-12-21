# Research Supplement: RFC 9460 -- DNS Service Binding (SVCB and HTTPS Resource Records)

- Track / Cells: Track E (E454-E456)
- Batch: 21513-b343 (`offset-producer-seat`)
- Refs: #21513, #18437, #20785
- Primary Source: [RFC 9460: Service Binding and Parameter Specification via the DNS (SVCB and HTTPS Resource Records)](https://www.rfc-editor.org/info/rfc9460/)

## Motivation

Published in November 2023 (Standards Track) by B. Schwartz, M. Bishop, and E. Nygren, RFC 9460 defines the **SVCB** ("Service Binding") and **HTTPS** DNS resource records. Traditional `A`/`AAAA` lookups return only IP addresses; SVCB and HTTPS records let clients discover protocol support (such as HTTP/3), Encrypted ClientHello (ECH) keys, alternative endpoints/ports, and `http` to `https` upgrades in a single DNS resolution phase before opening a transport connection.

## Priority and Modes (`SvcPriority`)

- **`SvcPriority = 0` (`AliasMode`, Section 2.4.2)**:
  - Aliases a service to a `TargetName` without affecting other RR types (unlike `CNAME`), enabling zone-apex aliasing where `CNAME` is disallowed (RFC 1912 Section 2.4).
  - An RRset should contain at most one `AliasMode` RR (if multiple exist, clients/resolvers pick one at random). If any `AliasMode` RR is present in an RRset, recipients MUST ignore any `ServiceMode` RRs in that set.
  - Recipients MUST ignore any `SvcParams` present in an `AliasMode` record and MUST enforce a non-zero upper limit on the length of SVCB alias chains to prevent loops.
  - `AliasMode` applies only to the specific RR type queried (an `SVCB` record cannot alias to an `HTTPS` record or vice versa).
- **`SvcPriority > 0` (`ServiceMode`, Section 2.4.3)**:
  - Provides ordered endpoint connection parameters (`TargetName`, where `"."` denotes the owner name, plus `SvcParams` such as `alpn`, `port`, `ipv4hint`, `ipv6hint`, and ECH config).
  - Lower numeric `SvcPriority` values indicate higher preference.

## CNAME Interoperability

- An SVCB/HTTPS owner name may be the canonical target of a `CNAME`, and its `TargetName` may own a `CNAME`; clients and recursive resolvers MUST follow `CNAME` records as normal.

## Producer Audit Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Static verification checks: strict ASCII, zero forbidden tokens, clean `git apply --check` against base `62e56de6369d992b701800d5f8236aa4639dd336`.
