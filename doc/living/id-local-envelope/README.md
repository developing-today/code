# Local identity envelope: keep randomized exports

Decision for the local export portion of
[#27643](https://github.com/developing-today/code/issues/27643).
The [AEAD interface supplement](../../20261217231802_research_supplement-rfc5116-aead-interface/README.md)
and [SIV supplement](../../20261218000603_research_supplement-rfc5297-aes-siv/README.md)
describe different choices for confidentiality and authenticity.

The current version-1 identity envelope (`encrypt` and `decrypt` in
`pkgs/id/crates/id-core/src/key_envelope.rs`) uses a fixed 108-byte wire
layout (`ENVELOPE_LEN = 108`: 60-byte `HEADER_LEN` with `MAGIC = b"IDKEY"`,
`VERSION = 1`, `KDF_ARGON2ID = 1`, `CIPHER_XCHACHA20_POLY1305 = 1`,
12-byte little-endian KDF parameters, fresh 16-byte random salt, and fresh
24-byte random nonce, followed by the 32-byte key and 16-byte Poly1305 tag).
The writer derives a 32-byte wrapping key with Argon2id v0x13 (`v=19`) at
19,456 KiB (19 MiB), `t = 2`, `p = 1`, and authenticates the 60-byte header
as AEAD associated data using XChaCha20-Poly1305 (`MIN_PASSPHRASE_BYTES = 8`
defines the shared floor for caller paths). Before running Argon2id, the
reader checks the exact 108-byte length, magic/version/KDF/cipher tags, and
KDF bounds (`memory_kib` in `19_456..=262_144` with `memory_kib >= lanes * 8`,
`iterations` in `2..=10`, `lanes` in `1..=4`). Keep the randomized export
contract. Two valid exports of the same key under the same passphrase
should not be used as equality identifiers, and there is no current
compatibility requirement for reproducible ciphertext.

Defer proposals for AES-SIV or a KEK wrap variant for this local path. They
would need a separate use case, a versioned compatibility plan and evidence
that every intended reader can restore the old and new formats as promised.
This does not decide the independent blob migration and key-epoch formats.
The synthetic unit tests in `key_envelope.rs`
(`repeated_envelopes_are_distinct_and_both_restore_the_same_key`,
`round_trips_identity_key`, `rejects_wrong_passphrase`,
`rejects_truncated_and_tampered_envelopes`, and
`rejects_kdf_parameters_below_the_floor`) cover repeated export and header
validation semantics, not the quality of a host's entropy source or a real
account's recovery status.

## Automation & Schedule Registry

Scheduled workflows covering this area are indexed in the [Fleet Schedule Registry](../../fleet-schedule-registry.md):

- [`id-check.yml`](../../../.github/workflows/id-check.yml) (`41 8 * * *` daily at 08:41 UTC and `workflow_dispatch`): Runs scheduled `id` package verification and repository checks.
- [`nix-ci.yml`](../../../.github/workflows/nix-ci.yml) (`17 8 * * *` daily at 08:17 UTC and `workflow_dispatch`): Runs scheduled Nix flake builds and cross-package checks.
