# Research Supplement: RFC 7673 -- Using DANE TLSA Records with SRV Records

- **Batch / Seat**: `21513-b453` (`offset-producer-seat`)
- **Cells**: `E601-E603` (Track E -- DNS & DNSSEC Specifications)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: [RFC 7673: Using DNS-Based Authentication of Named Entities (DANE) TLSA Records with SRV Records](https://www.rfc-editor.org/info/rfc7673/) (T. Finch, M. Miller, P. Saint-Andre, October 2015, Standards Track, DOI `10.17487/RFC7673`)

## 1. Bridging Service Discovery (`SRV`) and Certificate Binding (`TLSA`)

Many application protocols (such as IMAP and XMPP) use DNS `SRV` records to map a user-facing **service domain name** (RFC 6125 source domain) to one or more **target server hostnames** and ports. Without DNSSEC, `SRV` indirection cannot securely authorize which target hostname's certificate should be trusted.

RFC 7673 defines the DNSSEC-authenticated lookup chain from `SRV` to `TLSA`:

1. **DNSSEC-Validated `SRV` Query**: Query `_service._proto.<service-domain>` and validate the `SRV` RRset with DNSSEC.
2. **Address & `TLSA` Queries**: Resolve `A`/`AAAA` records for the target server hostname and query `_<port>._<proto>.<target-hostname>` `IN TLSA` using DNSSEC.
3. **Mandatory TLS on Usable Secure `TLSA`**: If the `TLSA` response is DNSSEC `secure` and usable per RFC 6698 Section 4.1, the client MUST use TLS when connecting to the target server and authenticate against the `TLSA` record.

## 2. Operator & Security Considerations

- **Operator Requirements**: To conform to RFC 7673, published `SRV` records and subsequent `A`/`AAAA` records MUST be protected with DNSSEC, accompanied by at least one authenticating `TLSA` record.
- **Mixed Security Status & IDNs**: Multiple `SRV` targets for a single service domain may have mixed `TLSA` coverage; internationalized domain names MUST be converted to A-label form (RFC 5890) prior to DNS queries.

## 3. Engineering Takeaways for `developing-today/code`

- Authenticate **every hop of service indirection** (service name -> target endpoint -> cryptographic identity) rather than authenticating only the final resolved host.
- Normalize internationalized domain names to canonical A-label form before constructing lookup keys or certificate-matching identifiers.
