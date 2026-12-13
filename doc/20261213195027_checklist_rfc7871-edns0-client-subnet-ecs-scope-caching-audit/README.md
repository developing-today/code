# RFC 7871 EDNS0 Client Subnet (ECS) Scope Caching Audit Checklist

Checklist for auditing any DNS resolver, authoritative server, or CDN
geo-steering component that sends, receives, or caches responses carrying
the EDNS0 Client Subnet option (RFC 7871), verifying that cache keys
respect the SOURCE / SCOPE PREFIX-LENGTH semantics and that client subnet
data is minimized per RFC 8932. The failure this prevents is a cache
answering one network's tailored response to a different network — a
correctness bug (wrong CDN node, wrong jurisdiction content) and a privacy
bug (leaking that a subnet asked) at the same time.

Filed for developing-today/code#25160 (batch 21513-b122, Track B follow-up;
refs #21513, #18437, #20785). Source supplement:
research-supplement-rfc7871-edns0-client-subnet-ecs-scope-caching-21513-b122-v1.

## 1. The option, exactly (RFC 7871 §6)

An ECS option carries four fields:

- **FAMILY** — 1 (IPv4) or 2 (IPv6), address family of the source address.
- **SOURCE PREFIX-LENGTH** — how many bits of the client address the
  *sender* included. Set by the resolver originating the option. Maximum
  recommended: **24 for IPv4, 56 for IPv6** (RFC 7871 §7.1.1); sending
  more is a privacy violation, sending the full address is never allowed.
- **SCOPE PREFIX-LENGTH** — how many bits of the address the *response*
  is valid for. Set by the authoritative server on replies; **must be 0
  in queries**. This is the cache-key field: the response may be reused
  only for addresses that match the original source address in the first
  SCOPE bits.
- **ADDRESS** — the client address truncated to
  ceil(SOURCE / 8) bytes, remaining bits zeroed.

## 2. Cache-key isolation rules (the audit core)

1. **A cached ECS response may be served only to queries whose client
   address matches the cached entry's address in the first SCOPE
   PREFIX-LENGTH bits.** Serving it to a query matching fewer bits, or to
   a different family, is a cache-poisoning-class bug even when the data
   is public DNS.
2. **SCOPE = 0 means "valid for all addresses"** — the response is not
   subnet-tailored and may enter the shared (non-ECS) cache partition.
   Any SCOPE > 0 entry must live in an ECS-partitioned cache keyed by
   (qname, qtype, family, scope-masked address).
3. **SCOPE greater than SOURCE is an error condition** (RFC 7871 §7.3):
   the server claims authority over bits it was never shown. The resolver
   should treat the response as valid only for the SOURCE bits it sent —
   never widen the cache entry beyond SOURCE.
4. **On a cache lookup, the resolver must find the *longest applicable
   SCOPE*** among stored entries for the name: an entry with SCOPE 24
   beats an entry with SCOPE 16 for a matching query, and a query must
   not be answered from a shorter-scope entry when a longer-scope entry
   that also matches exists and is fresh.
5. **Negative answers and errors cache under the same scope rules.** An
   NXDOMAIN / SERVFAIL tailored by subnet is still tailored; caching it
   globally denies service to every other subnet.
6. **TTL handling is unchanged but per-entry:** each scope-partitioned
   entry expires on its own TTL; refreshing one subnet's entry must not
   extend another's.
7. **Queries with no ECS option never receive an ECS-scoped cached
   answer** unless its SCOPE is 0. "Client sent no subnet" is its own
   partition, not a wildcard.

## 3. Privacy minimization (RFC 8932)

- [ ] Outgoing ECS SOURCE PREFIX-LENGTH is capped at 24 (IPv4) / 56
      (IPv6), and is configurable downward, including 0 (send no ECS).
- [ ] ECS is sent only to authoritative servers known or configured to
      support it — not sprayed to every upstream (RFC 7871 §7.1.1:
      the option should only be sent when the server is known to use it).
- [ ] ECS received from a client stub is not forwarded beyond the first
      recursive resolver unless policy explicitly allows it; the
      originating resolver re-derives the subnet from the connection.
- [ ] Cached ECS data (which embeds client subnets) is treated as
      personal data for log/retention purposes: query logs do not record
      full client addresses, and ECS cache dumps are not shipped to
      telemetry.
- [ ] A "no-ECS" signal from the client (SOURCE 0 in a received option)
      is honoured end-to-end and never overridden by geo-steering policy.

## 4. Geo-steering correctness

- [ ] The steering decision uses the ECS address when present and the
      resolver's own address when absent — never the reverse.
- [ ] Steering maps are keyed at the granularity actually announced in
      SCOPE; if the map only distinguishes /16 regions, SCOPE must not
      claim /24 precision.
- [ ] Tailored answers differing by jurisdiction (licensing, sanctions,
      data-residency) are audited as security controls, not performance
      tuning: a scope bug there is a compliance incident.
- [ ] Anycast + ECS interaction is documented: when the resolver is
      anycast, the ECS subnet — not the egress location — drives steering.

## 5. Audit procedure (bounded, for this repo)

1. Locate DNS-touching code: `grep -rn "7871\|EDNS\|ClientSubnet\|ECS"
   --include="*.rs" --include="*.go" pkgs/ ` plus any resolver/CDN config
   in `nix/` and `doc/`. Record every hit's role (sender / receiver /
   cache / steering).
2. For each cache implementation found, identify the cache key structure
   and check rules 1–7 of §2 against it line by line.
3. For each ECS sender, verify the SOURCE caps and known-server gating
   of §3 in configuration, not just in defaults.
4. Probe behaviour with synthetic queries (dig +subnet=…): two subnets
   inside one announced SCOPE, two across SCOPE boundaries, one
   no-ECS query; confirm answers and cache behaviour match §2.
5. File any violation as its own issue citing the rule number above;
   scope-isolation violations (rules 1–3) are priority/high minimum.

## 6. Review checklist (summary)

- [ ] SCOPE never widened beyond SOURCE; SCOPE > SOURCE handled as error.
- [ ] ECS cache partitioned by (name, type, family, scope-masked address).
- [ ] Longest-applicable-SCOPE wins on lookup; SCOPE 0 = shared partition.
- [ ] Negative answers follow the same scope rules.
- [ ] No-ECS queries never receive scoped answers (SCOPE > 0).
- [ ] SOURCE capped at 24 / 56; ECS only to known-supporting servers.
- [ ] Client subnets absent from logs/telemetry; no-ECS honoured.
