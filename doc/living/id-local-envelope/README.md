# Local identity envelope: keep randomized exports

Decision for the local export portion of
[#27643](https://github.com/developing-today/code/issues/27643).
The [AEAD interface supplement](../../20261217231802_research_supplement-rfc5116-aead-interface/README.md)
and [SIV supplement](../../20261218000603_research_supplement-rfc5297-aes-siv/README.md)
describe different choices for confidentiality and authenticity.

The current version-1 identity envelope uses a fresh random salt and nonce
on each export, derives a wrapping key with Argon2id, and authenticates
the header as associated data using XChaCha20-Poly1305. The reader checks
the envelope size and checks KDF bounds before attempting derivation.
Keep the randomized export contract. Two valid exports of the same key
under the same passphrase should not be used as equality identifiers, and
there is no current compatibility requirement for reproducible ciphertext.

Defer proposals for AES-SIV or a KEK wrap variant for this local path. They
would need a separate use case, a versioned compatibility plan and evidence
that every intended reader can restore the old and new formats as promised.
This does not decide the independent blob migration and key-epoch formats.
The synthetic round-trip test covers repeated export semantics, not the
quality of a host's entropy source or a real account's recovery status.
