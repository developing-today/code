# Research Supplement: RFC 8482 Minimal-Sized Responses to DNS QTYPE=ANY Queries

- **Batch**: `21513-b388` (Track E, cells `E514-E516`)
- **Primary Source**: J. Abley, O. Gudmundsson, M. Majkowski, E. Hunt, "Providing Minimal-Sized Responses to DNS Queries That Have QTYPE=ANY," RFC 8482, January 2019 (<https://www.rfc-editor.org/info/rfc8482/>)

## 1. Motivation and Standards Impact

DNS meta-queries with `QTYPE=ANY` (type 255, `*` in RFC 1035) historically prompted authoritative servers to return every available RRset at the QNAME. Over UDP, large ANY responses became a prime vector for reflection/amplification DDoS attacks. RFC 8482 updates RFC 1034 and RFC 1035 to allow DNS responders to return minimal-sized answers to `QTYPE=ANY` queries instead of enumerating all RRsets.

## 2. Permitted Responder Strategies (Section 4)

An authoritative or recursive responder may choose among three compliant mechanisms:

1. **Subset of Available RRsets (Section 4.1)**: Return a single RRset or small subset of the RRsets present at the QNAME (deployed in NSD 4.1 in 2016).
2. **Synthesized `HINFO` RRset (Section 4.2)**: When no `CNAME` exists at the QNAME, synthesize a single `HINFO` record whose `CPU` character-string is `"RFC8482"` and whose `OS` character-string is the empty string `""` (deployed in Cloudflare authoritative nameservers in October 2015).
3. **Best Guess (Section 4.3)**: Return the RRset(s) the resolver judges the requester most likely wanted (though this can still yield larger responses).

## 3. Operational and Security Properties

- **Wire Compactness**: A synthesized `HINFO "RFC8482" ""` RDATA encodes in just 9 octets (`07 52 46 43 38 34 38 32 00`), collapsing amplification ratios on UDP queries.
- **DNSSEC Compatibility**: When DNSSEC is enabled, synthesized `HINFO` responses can be signed on the fly or served via subset mode using existing RRSIGs.
- **Initiator Expectations**: Clients that actually need specific record types (such as `A`, `AAAA`, `MX`, or `TXT`) should issue targeted queries rather than relying on `QTYPE=ANY` to enumerate a zone node.

## 4. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the RFC 8482 URL resolves.
