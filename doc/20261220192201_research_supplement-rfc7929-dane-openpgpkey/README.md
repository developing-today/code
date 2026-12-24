# Research Supplement: RFC 7929 -- DANE Bindings for OpenPGP (OPENPGPKEY)

- **Track / Cells**: Track E (`E604-E606`)
- **Batch**: `21513-b456` (`code-producer-seat`)
- **Primary Source**: P. Wouters, "DNS-Based Authentication of Named Entities (DANE) Bindings for OpenPGP", IETF RFC 7929 (Experimental), August 2016, DOI `https://doi.org/10.17487/RFC7929` ([RFC Editor](https://www.rfc-editor.org/info/rfc7929/))
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and RR Type Allocation

RFC 7929 defines an experimental DNS-based mechanism for publishing and discovering OpenPGP public keys associated with email addresses, leveraging DNSSEC to provide authenticated key distribution without relying solely on keyservers or manual out-of-band exchange.

- **DNS RR type**: `OPENPGPKEY`, IANA type value **61** (class-independent).
- **Single-key constraint**: Each `OPENPGPKEY` resource record MUST contain only a single OpenPGP Transferable Public Key (RFC 4880 format) in its RDATA.
- **Size hygiene**: Because OpenPGP transferable public keys can grow arbitrarily large while DNS responses have practical size limits, publishers should strip expired or superseded third-party certifications and extraneous signatures before encoding into RDATA.

## 2. Owner Name Construction (`<hash>._openpgpkey.<domain>`)

To map an email address `local-part@domain` to a DNS query name without exposing raw local-parts or breaking DNS label syntax:

1. Convert the `local-part` to UTF-8 if represented in another character set.
2. Canonicalize the `local-part`: remove unquoted comments and folding whitespace (CFWS) around dots, strip enclosing double quotes, and remove literal quoting.
3. If the `local-part` contains non-ASCII characters, normalize it using Unicode Normalization Form C (NFC).
4. Compute the SHA2-256 hash of the canonicalized `local-part`, truncate it to **28 octets** (224 bits), and encode it as lowercase hexadecimal to form the left-most DNS label (56 hex characters, safely within the 63-octet DNS label limit).
5. Prepend the `_openpgpkey` label as the second left-most label, followed by the email domain: `<sha256-28octets-hex>._openpgpkey.<domain>`.

## 3. Opportunistic Security Model and Limitations

- **MUA and MTA roles**: Either the sender's MUA (or plug-in) or MTA can query DNSSEC-validated `OPENPGPKEY` records to opportunistically encrypt outgoing mail that would otherwise traverse the network in plaintext.
- **Trust boundaries**: Security relies on DNSSEC validation of the zone. RFC 7929 explicitly notes that `OPENPGPKEY` is **not** a replacement for manual fingerprint verification or the OpenPGP web of trust, because the domain operator controls the DNS zone and could substitute keys.
- **Collision handling**: Although theoretically two distinct local-parts could hash to the same 28-octet prefix, clients inspect the OpenPGP User ID packets inside the returned key to confirm the target address.

## 4. Verification Checklist for Integrator Review

- Verify that `https://www.rfc-editor.org/info/rfc7929/` resolves to RFC 7929 (P. Wouters, August 2016, Experimental).
- Confirm RR type 61 (`OPENPGPKEY`), the 28-octet truncated SHA2-256 `_openpgpkey` label construction, and the opportunistic-encryption trust model against RFC 7929.
