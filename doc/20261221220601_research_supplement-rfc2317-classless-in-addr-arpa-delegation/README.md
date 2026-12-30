# Research Supplement: IETF RFC 2317 (BCP 20) -- Classless IN-ADDR.ARPA Delegation

- **Primary source**: H. Eidnes, G. de Groot, and P. Vixie, "Classless IN-ADDR.ARPA delegation", IETF RFC 2317 (Best Current Practice, BCP 20), March 1998.
- **Canonical URL**: `https://www.rfc-editor.org/rfc/rfc2317`
- **Track / Batch**: Track E (`E676-E678`) / `21513-b510`
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Problem: Octet-Boundary Reverse DNS vs. CIDR Sub-/24 Allocations

The `IN-ADDR.ARPA` DNS tree represents IPv4 addresses by reversing the four dotted-decimal octets into four labels (e.g., `192.0.2.10` maps to `10.2.0.192.in-addr.arpa.`). Because DNS delegation occurs strictly on label boundaries, native `NS` delegation only aligns with `/8`, `/16`, and `/24` prefixes. When CIDR (RFC 1519 / RFC 4632) allowed ISPs to allocate `/25` through `/30` subnets to customers, the parent `/24` zone operator could not directly delegate a contiguous slice of host numbers via `NS` records alone.

## 2. The RFC 2317 Mechanism: CNAME Indirection to a Delegated Subzone

RFC 2317 solves sub-/24 delegation without requiring any protocol change to DNS resolvers by combining **per-address `CNAME` records** in the parent `/24` zone with a **delegated subzone** hosted by the customer:

1. **Parent `/24` zone (`2.0.192.in-addr.arpa.`)**:
   - Delegates a synthetic subzone label representing the allocated subnet (commonly `<first>-<last>` or `<first>/<mask>`, e.g., `0-63.2.0.192.in-addr.arpa.` or `0/26.2.0.192.in-addr.arpa.`) using standard `NS` records pointing to the customer's authoritative nameservers.
   - Publishes a `CNAME` record for each host octet in that slice (e.g., `10.2.0.192.in-addr.arpa. IN CNAME 10.0-63.2.0.192.in-addr.arpa.`, often written concisely in BIND zonefiles with `$GENERATE`).
2. **Customer subzone (`0-63.2.0.192.in-addr.arpa.`)**:
   - Holds the `SOA`, `NS`, and actual `PTR` records (`10 IN PTR mail.example.net.`).
3. **Resolver behavior**:
   - A standard recursive resolver querying `PTR 10.2.0.192.in-addr.arpa.` follows the `CNAME` to `10.0-63.2.0.192.in-addr.arpa.` and resolves the `PTR` from the customer's authoritative servers transparently.

## 3. Naming Conventions and Character-Set Considerations

- **Slash (`/`) vs. hyphen (`-`)**: RFC 2317's examples use `/` (e.g., `0/26`), which is legal in arbitrary DNS labels (RFC 2181 Section 11) because `PTR` owner names are not hostnames. However, some older validation tools, provisioning UIs, or zone parsers mistakenly apply RFC 952/1123 hostname character rules and reject `/`; using `0-63` (first-last) or `0-26` avoids tooling friction while preserving identical DNS semantics.
- **Alternative external target**: The `CNAME` target does not strictly have to live beneath `in-addr.arpa.` -- it may point to a forward domain label (e.g., `10.rev.example.net.`), though keeping the subzone under the parent `/24` keeps reverse delegation self-contained.

## 4. Operational Caveats and DNSSEC Interaction

- **Parent zone remains on the critical path**: Because the parent `/24` zone serves the `CNAME` records, an outage or misconfiguration in the parent zone still breaks reverse resolution for the delegated `/26`.
- **Secondarying the parent `/24`**: RFC 2317 recommends that customer nameservers optionally act as secondaries for the parent `/24` zone so local reverse lookups do not fail during upstream connectivity partitions.
- **DNSSEC validation**: Both the parent `/24` zone (signing the `CNAME` and `DS` records) and the customer subzone (signing the `PTR` records) must maintain valid DNSSEC chains for validating resolvers to authenticate the `PTR` response.
- **IPv6 contrast (`ip6.arpa`)**: IPv6 reverse DNS uses nibble (4-bit) labels under `ip6.arpa`, allowing native `NS` delegation at any `/4` boundary (including `/48`, `/56`, `/64`), making RFC 2317 CNAME indirection unnecessary for standard IPv6 allocations.
