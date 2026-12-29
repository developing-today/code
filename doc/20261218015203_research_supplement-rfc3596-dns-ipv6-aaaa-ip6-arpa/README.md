# Research Supplement: RFC 3596 (STD 88) -- DNS Extensions to Support IP Version 6

- **Track / Cells**: Track E (`E430`-`E432`)
- **Batch**: `21513-b325`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [RFC 3596 (STD 88) -- DNS Extensions to Support IP Version 6 (S. Thomson et al., October 2003)](https://www.rfc-editor.org/info/rfc3596/)

## 1. Standards Lineage and Scope

RFC 3596 (STD 88) consolidates and obsoletes **RFC 1886** (original IPv6 DNS extensions) and **RFC 3152** (delegation of `IP6.ARPA`). Its primary change over RFC 1886 is replacing the legacy `IP6.INT` reverse-lookup domain with **`IP6.ARPA`**, while keeping the DNS protocol extensions backward-compatible with existing DNS implementations.

## 2. `AAAA` Resource Record Definition (Sections 2.1--2.4)

- **Purpose**: Stores a single 128-bit IPv6 address for a host. A host with multiple IPv6 addresses **must** publish multiple `AAAA` records (forming a multi-record `AAAA` RRset).
- **Wire Data Format (Section 2.2)**: Encodes a 128-bit IPv6 address in network byte order (16 octets).
- **Textual Master-File Format (Section 2.4)**: Uses the standard textual IPv6 address representation defined by the IPv6 Addressing Architecture (e.g., `4321:0:1:2:3:4:567:89ab`).
- **Additional Section Processing (Section 3)**: Existing query types that return domain names in RDATA and trigger Additional-section address lookup (such as `NS`, `MX`, etc.) are updated so resolvers/servers can include `AAAA` records alongside `A` records where appropriate.

## 3. Reverse Lookup Domain: `IP6.ARPA` (Section 2.5)

To map an IPv6 address back to a domain name via `PTR` records, RFC 3596 defines the `IP6.ARPA` domain using **nibble-reversed hexadecimal labels**:

- Expand the full 128-bit IPv6 address to all 32 hexadecimal nibbles (including leading zeros in each 16-bit group).
- Reverse the order of all 32 nibbles, placing a `.` between every single hex digit, and append `.IP6.ARPA.`.
- **RFC 3596 Example**: The IPv6 address `4321:0:1:2:3:4:567:89ab` maps to:
  ```text
  b.a.9.8.7.6.5.0.4.0.0.0.3.0.0.0.2.0.0.0.1.0.0.0.0.0.0.0.1.2.3.4.IP6.ARPA.
  ```

## 4. Engineering Takeaways for DNS Implementations

1. **Zero-Padding Nibble Expansion**: Reverse-DNS builders must expand compressed `::` and short hex groups to all 32 nibbles before reversing; dropping leading zeros produces an invalid `IP6.ARPA` owner name.
2. **Do Not Use `IP6.INT`**: Modern resolvers and zone generators must target `IP6.ARPA` exclusively per RFC 3596 / RFC 3152.
3. **Dual-Stack Additional Section Handling**: Authoritative servers answering `NS` or `MX` queries should be capable of populating both `A` and `AAAA` glue/additional records without violating RFC 2181 truncation rules.
