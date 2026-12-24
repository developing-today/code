# Research Supplement: RFC 7129 -- Authenticated Denial of Existence in the DNS

- **Track / Cells**: Track E (`E652-E654`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: R. Gieben and W. Mekking, _Authenticated Denial of Existence in the DNS_, RFC 7129 (Informational), February 2014, <https://www.rfc-editor.org/info/rfc7129/> (DOI: `10.17487/RFC7129`)
- **Related Standards**: RFC 4033/4034/4035 (_DNSSEC_), RFC 5155 (_NSEC3_), RFC 4592 (_The Role of Wildcards in the DNS_)

## 1. Why Authenticated Denial of Existence Is Needed

In DNSSEC, signatures (`RRSIG`) cover RRsets, **not** the DNS packet header (including `RCODE=NXDOMAIN` or the `AD` bit). Without cryptographic proof that a queried name or RR type is absent, an on-path attacker could forge `NXDOMAIN` or `NODATA` responses to suppress valid records, or replay a signed wildcard RRset (`*.example.org`) in response to a query for a more specific existing name (`a.example.org`).

## 2. NSEC Proof Mechanics

An `NSEC` record chains each authoritative owner name in canonical DNS order to the next existing owner name and includes a **Type Bit Map** listing all RR types present at the owner name:

- **Name Error (`NXDOMAIN`)**: Requires up to **two** signed `NSEC` records:
  1. An `NSEC` record covering the queried name (proving it falls strictly between two consecutive existing names).
  2. An `NSEC` record covering the relevant wildcard (`*.<closest-encloser>`) proving no wildcard could have synthesized an answer.
- **`NODATA` (Name Exists, Type Absent)**: A single signed `NSEC` record matching the queried owner name whose Type Bit Map omits the queried QTYPE.
- **Positive Wildcard Expansion**: Because the `RRSIG` on a wildcard-synthesized answer is the signature for `*.example.org` (with label count lower than the query name), DNSSEC mandates including a signed `NSEC` record proving the exact queried name does not exist -- preventing replay attacks that mask real records with a wildcard.

## 3. NSEC3 & Closest Encloser Proofs

To mitigate zone enumeration via NSEC walking, NSEC3 (RFC 5155) hashes owner names and chains the sorted hashes. Proving `NXDOMAIN` under NSEC3 requires up to **three** signed `NSEC3` records forming a **closest encloser proof**:

1. **Closest Encloser Match**: An `NSEC3` record matching the hashed closest encloser (`H(closest_encloser)`), proving that ancestor exists.
2. **Next Closer Name Cover**: An `NSEC3` record covering `H(next_closer_name)`, proving the queried subtree does not exist below the closest encloser.
3. **Wildcard Cover**: An `NSEC3` record covering `H(*.closest_encloser)`, proving no wildcard synthesis applies (or covering an Opt-Out span for insecure delegations).
