# RFC 9844: Entering IPv6 Zone Identifiers in User Interfaces

- **Document**: [RFC 9844](https://www.rfc-editor.org/info/rfc9844/)
- **Status**: Proposed Standard (August 2025)
- **Stream / Area / WG**: IETF / Internet Area (INT) / IPv6 Maintenance (6MAN)
- **Authors**: B. Carpenter, R. Hinden
- **Relationships**: Obsoletes RFC 6874; Updates RFC 4007, RFC 7622, RFC 8089
- **Issue References**: Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Motivation

RFC 9844 specifies how user interfaces (CLIs, GUIs, configuration forms, and management tools) accept IPv6 Zone Identifiers for non-global addresses (such as link-local unicast `fe80::/10` and scoped multicast addresses) and **obsoletes RFC 6874**.

### 1.1 Reversion of RFC 6874 URI Syntax

- RFC 6874 attempted to extend RFC 3986 URI syntax to embed `%25<zone_id>` inside IPv6 literal hosts (`http://[fe80::1%25eth0]/`).
- Web browser origin models (Same-Origin Policy, CORS, cookies, TLS SNI/certificate matching) proved fundamentally incompatible with local-scope zone identifiers in URIs.
- RFC 9844 **reverts the RFC 6874 update to RFC 3986**. Normative requirements in RFC 9844 explicitly **do NOT apply** to URIs fetched by web browsers.

## 2. User Interface Input Requirements

Any user interface that accepts non-global IPv6 addresses (link-local unicast or scoped multicast) as input:

- **MUST** provide a mechanism for the user to enter a zone identifier as defined in RFC 4007.
- **SHOULD** support the RFC 4007 `%` delimiter syntax (for example, `fe80::1%eth0`).
- **MAY** additionally support:
  - The `-` delimiter syntax (for example, `fe80::1-eth0`) where `%` is awkward or reserved.
  - A separate UI input field, interface dropdown selector, or dedicated CLI flag (for example, `-I eth0`).
- Zone identifiers are purely host-local interface/zone selectors; UIs should surface clear validation errors when an entered zone identifier does not match a local interface or scope.

## 3. Socket API and Parsing Guidance

- Standard `inet_pton(AF_INET6, ...)` **cannot** parse `%<zone_id>` suffixes and returns an error if passed a zone-qualified literal.
- Applications converting user-entered zoned IPv6 addresses to `struct sockaddr_in6` (populating `sin6_scope_id`) SHOULD:
  1. Use `getaddrinfo()` with `AI_NUMERICHOST` (which natively resolves `%<zone_id>` to `sin6_scope_id` on POSIX/Windows stacks), **or**
  2. Split the literal at the delimiter, parse the IPv6 address with `inet_pton()`, and resolve the zone identifier with `if_nametoindex()` (falling back to numeric zone index parsing where supported by the OS).
- Faulty, empty, or nonexistent zone identifiers MUST be reported to the user as explicit errors rather than silently falling back to scope ID `0` (default interface), which can misdirect traffic on multi-homed hosts.

## 4. Updates to Existing RFCs

- **RFC 4007**: Clarifies UI entry conventions and removes reliance on RFC 6874 URI embedding.
- **RFC 7622** (XMPP Address Format) and **RFC 8089** (The `file` URI Scheme): Updated to remove dependencies on RFC 6874's obsolete URI zone-ID syntax.

## 5. Security and IANA Considerations

- **Never Transmit on the Wire**: Zone identifiers have strictly local significance and **MUST NOT** be sent over the network in protocol headers, URIs, HTTP `Host` headers, or application payloads. Leaking interface names or indices discloses host topology and OS details.
- **Input Hardening**:
  - Enforce OS-specific interface name length limits (for example, `IFNAMSIZ`) before passing zone identifiers to system calls to prevent buffer overruns.
  - Reject ASCII `NUL` (`0x00`) characters and unexpected control characters inside zone identifiers.
- **IANA Considerations**: None (RFC 9844 defines no new IANA registries or registrations).
